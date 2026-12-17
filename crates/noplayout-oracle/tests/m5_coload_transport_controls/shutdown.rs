//! UNIT fake SDK scheduling only. No NDI runtime or physical qualification.
use super::*;
use std::sync::atomic::AtomicUsize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Healthy,
    Missing,
    EarlierMissing,
    WrongRate,
    Unreadable,
    DecodeError,
    SdkError,
    Forced,
    Alpha,
}

fn alpha_wire(n: u32) -> ReceivedFrame {
    let mut frame = wire(n, false);
    layout::paint(&mut frame.data, W, H, n, u64::from(n) * 16_683, n);
    frame.fourcc = PixelFormat::Bgra.fourcc();
    frame
}
fn prefix(case: Case) -> Facts {
    if case != Case::Alpha {
        return healthy_prefix();
    }
    let mut opts = facts().opts;
    opts.layout = Layout::FillAlpha;
    let mut f = Facts::new(opts);
    for n in 1..=720 {
        f.observe(
            Decoded::frame(
                Layout::FillAlpha,
                false,
                5_000_000_000 + u64::from(n) * 16_683_333,
                &alpha_wire(n),
            )
            .unwrap(),
            1000 + u64::from(n) * 16,
        )
        .unwrap();
    }
    assert!(f.snapshot("UNIT").unwrap().0.report.pass);
    f
}
fn await_stop(stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        thread::yield_now();
    }
}
fn exercise(case: Case) -> (bool, ReceiverReport, usize) {
    let mut f = prefix(case);
    let now = Instant::now();
    use noplayout_oracle::watchdog::Plane;
    f.watchdog.observe(Plane::Fill, now, true);
    f.watchdog.observe(
        Plane::Key,
        if case == Case::Missing {
            now.checked_sub(f.opts.frame_timeout + Duration::from_secs(1))
                .unwrap()
        } else {
            now
        },
        true,
    );
    // Prefix pixels and cadence are generated UNIT inputs. Only the tails below
    // traverse the concurrent SDK seam; neither tail plane is manually balanced.
    let root = std::env::temp_dir().join(format!("m5-close-{case:?}-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(root.clone());
    let mut log = fs::File::create(root.join("UNIT-decoded.jsonl")).unwrap();
    let (tx, rx) = mpsc::sync_channel(1024);
    let failed = Arc::new(AtomicBool::new(false));
    let fill_stop = Arc::new(AtomicBool::new(false));
    let (entered_tx, entered_rx) = mpsc::sync_channel(1);
    let (done_tx, done_rx) = mpsc::sync_channel(1);
    let layout = f.opts.layout;
    let final_n = if case == Case::EarlierMissing {
        722
    } else {
        721
    };
    let fill = {
        let stop = fill_stop.clone();
        let failed = failed.clone();
        let tx = tx.clone();
        thread::spawn(move || {
            let mut n = 721;
            receive_frames(
                || {
                    let current = n;
                    n += 1;
                    if current == final_n {
                        entered_tx.send(()).unwrap();
                        // An actual in-flight final FILL returns after shutdown
                        // requests quiescence, and must survive the FILL join.
                        await_stop(&stop);
                    }
                    let mut frame = if case == Case::Alpha {
                        alpha_wire(current)
                    } else {
                        wire(current, false)
                    };
                    if case == Case::WrongRate {
                        frame.rate_den = 1;
                    }
                    if case == Case::Unreadable {
                        frame.data.fill(0);
                    }
                    Ok(Some(frame))
                },
                0,
                false,
                layout,
                &stop,
                &failed,
                &tx,
            );
            done_tx.send(()).unwrap();
        })
    };
    // This barrier proves the last FILL capture was entered before close.
    entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let mut workers = vec![OwnedReceiver {
        group: 0,
        key: false,
        stop: fill_stop,
        thread: fill,
    }];
    let key_calls = Arc::new(AtomicUsize::new(0));
    if case != Case::Alpha {
        let stop = Arc::new(AtomicBool::new(false));
        let key_stop = stop.clone();
        let calls = key_calls.clone();
        let failed = failed.clone();
        let tx = tx.clone();
        let key = thread::spawn(move || {
            // Crucial scheduling shape: no KEY capture is in flight at close.
            // Its next SDK call can start only AFTER the FILL worker exits.
            done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            receive_frames(
                || {
                    let call = calls.fetch_add(1, Ordering::Relaxed);
                    if case == Case::Missing || call > 0 {
                        await_stop(&key_stop);
                        return Ok(None);
                    }
                    if case == Case::SdkError {
                        return Err("UNIT SDK failure".into());
                    }
                    if case == Case::Forced {
                        let out = PathBuf::from(
                            std::env::var_os("NOPLAYOUT_M5_UNIT_CLOSE_PROOF")
                                .expect("explicit UNIT child directory"),
                        );
                        fs::write(
                            out.join("sdk-blocked.ready"),
                            b"UNIT-only fake SDK call entered",
                        )
                        .unwrap();
                        // Simulate an SDK call that never returns, even on stop.
                        // The real Python owner MUST force-close this exact PID.
                        loop {
                            thread::park();
                        }
                    }
                    let mut frame = wire(final_n, true);
                    if case == Case::DecodeError {
                        frame.data.pop();
                    }
                    Ok(Some(frame))
                },
                0,
                true,
                layout,
                &key_stop,
                &failed,
                &tx,
            );
        });
        workers.push(OwnedReceiver {
            group: 0,
            key: true,
            stop,
            thread: key,
        });
    }
    drop(tx);
    let shutdown = shutdown_receivers(
        workers,
        &rx,
        std::slice::from_mut(&mut f),
        &mut log,
        &failed,
        true,
    );
    // Align ONLY generated prefix arrival series to the real tail arrivals. This
    // removes host scheduling from the prefix's cadence without rewriting any
    // captured tail fact, timecode or pixel. It is not a live timing assertion.
    let fill_tail = f.fills.last().unwrap().arrival_ns;
    for frame in &mut f.fills[..720] {
        let n = frame.a.unwrap().0;
        frame.arrival_ns = fill_tail - u64::from(final_n - n) * 16_683_333;
    }
    if f.keys.len() > 720 {
        let key_tail = f.keys.last().unwrap().arrival_ns;
        for frame in &mut f.keys[..720] {
            let n = frame.alpha_n.unwrap();
            frame.arrival_ns = key_tail - u64::from(final_n - n) * 16_683_333;
        }
    }
    let report = f.final_snapshot("UNIT").unwrap().0;
    let calls = key_calls.load(Ordering::Relaxed);
    let shutdown_ok = shutdown.is_ok();
    eprintln!(
        "UNIT coordinated {case:?}: {}",
        json!({"qualification":false,"shutdownOk":shutdown.is_ok(),"reason":shutdown.err(),"keyCaptureCalls":calls,"fillReceived":report.receiver.fill_received,"keyReceived":report.receiver.key_received,"unpaired":report.report.unpaired,"frameRateOk":report.receiver.frame_rate_ok,"pass":report.report.pass})
    );
    (
        shutdown_ok && report.report.pass && !failed.load(Ordering::Relaxed),
        report,
        calls,
    )
}
#[test]
fn coordinated_shutdown_captures_healthy_next_key_after_fill_quiescence() {
    let (pass, report, calls) = exercise(Case::Healthy);
    assert!(
        pass,
        "a healthy KEY one capture behind must be drained, not cancelled"
    );
    assert!(
        calls > 0,
        "KEY had to start a NEW capture after stop was requested"
    );
    assert_eq!(
        (report.receiver.fill_received, report.receiver.key_received),
        (721, 721)
    );
    assert_eq!(report.report.frames, 601);
}
#[test]
fn coordinated_shutdown_missing_key_and_original_watchdog_fail_without_new_budget() {
    let (pass, report, _) = exercise(Case::Missing);
    assert!(!pass);
    assert_eq!(report.report.unpaired, 1);
}
#[test]
fn coordinated_shutdown_later_complete_pair_never_erases_earlier_missing_key() {
    let (pass, report, _) = exercise(Case::EarlierMissing);
    assert!(!pass);
    assert_eq!(
        (report.receiver.fill_received, report.receiver.key_received),
        (722, 721)
    );
    assert_eq!(report.report.unpaired, 1);
}
#[test]
fn coordinated_shutdown_bad_tails_and_sdk_failures_never_close_cleanly() {
    for case in [
        Case::WrongRate,
        Case::Unreadable,
        Case::DecodeError,
        Case::SdkError,
    ] {
        let (pass, _, _) = exercise(case);
        assert!(!pass, "{case:?} cannot qualify closure");
    }
}
#[test]
fn coordinated_shutdown_fill_alpha_needs_no_key_worker_or_extra_capture() {
    let (pass, report, calls) = exercise(Case::Alpha);
    assert!(pass);
    assert_eq!(calls, 0);
    assert_eq!(
        (report.receiver.fill_received, report.receiver.key_received),
        (721, 0)
    );
}
#[test]
#[ignore = "UNIT-only hung SDK child; explicit owned outer-close proof, not transport"]
fn coordinated_shutdown_hung_sdk_unit_child() {
    exercise(Case::Forced);
    panic!("hung UNIT SDK cannot produce a clean closed session");
}
