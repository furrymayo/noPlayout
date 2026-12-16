//! Generated UNIT wire frames only. These are never a source for live acceptance.
#[path = "shutdown.rs"]
mod shutdown;
use super::*;
use noplayout_ndi::PixelFormat;
use noplayout_oracle::layout;
const W: u32 = 640;
const H: u32 = 480;
fn facts() -> Facts {
    let group = json!({"name":"NOPLAYOUT M5 unit","sources":["NOPLAYOUT M5 unit FILL","NOPLAYOUT M5 unit KEY"],"layout":"fill-key","fill":"shaped"});
    let mut opts = options(&group).unwrap();
    opts.width = W;
    opts.height = H;
    Facts::new(opts)
}
fn wire(n: u32, key: bool) -> ReceivedFrame {
    let mut data = vec![0; W as usize * H as usize * 4];
    layout::paint(&mut data, W, H, n, u64::from(n) * 16_683, n);
    for pixel in data.as_chunks_mut::<4>().0 {
        if key {
            let a = pixel[3];
            *pixel = [a, a, a, 255];
        } else {
            pixel[3] = 255;
        }
    }
    ReceivedFrame {
        width: W,
        height: H,
        fourcc: PixelFormat::Bgrx.fourcc(),
        rate_num: 60_000,
        rate_den: 1001,
        timecode_100ns: 17_000_000_000_000_000 + i64::from(n) * 166_833,
        metadata: None,
        data,
    }
}
fn push(facts: &mut Facts, n: u32, key: bool) {
    let frame = wire(n, key);
    let decoded = Decoded::frame(
        Layout::FillKey,
        key,
        5_000_000_000 + u64::from(n) * 16_683_333,
        &frame,
    )
    .unwrap();
    facts.observe(decoded, 1000 + u64::from(n) * 16).unwrap();
}
fn healthy_prefix() -> Facts {
    let mut f = facts();
    for n in 1..=720 {
        push(&mut f, n, false);
        push(&mut f, n, true);
    }
    assert!(f.snapshot("UNIT").unwrap().0.report.pass);
    f
}
fn closed(f: &Facts) -> (Value, bool) {
    envelope(
        &json!({"runId":"UNIT-final-tail"}),
        std::slice::from_ref(f),
        "UNIT",
        "after",
        3,
        true,
    )
    .unwrap()
}
#[test]
fn final_tail_unmatched_fill_cannot_close_cleanly_behind_settled_prefix() {
    let mut f = healthy_prefix();
    push(&mut f, 721, false);
    assert!(f.snapshot("UNIT").unwrap().0.report.pass);
    let (value, pass) = closed(&f);
    eprintln!(
        "UNIT final unmatched FILL: {}",
        value["sources"][0]["report"]
    );
    assert!(!pass, "captured FILL721 must enter the FINAL judge");
    let (report, _) = f.final_snapshot("UNIT").unwrap();
    assert_eq!(report.receiver.fill_received, 721);
    assert_eq!(report.receiver.key_received, 720);
    assert_eq!(report.report.unpaired, 1);
}
#[test]
fn final_tail_wrong_rate_fill_cannot_hide_behind_settled_prefix() {
    let mut f = healthy_prefix();
    let mut frame = wire(721, false);
    frame.rate_den = 1;
    f.observe(
        Decoded::frame(
            Layout::FillKey,
            false,
            5_000_000_000 + 721 * 16_683_333,
            &frame,
        )
        .unwrap(),
        12536,
    )
    .unwrap();
    assert!(f.snapshot("UNIT").unwrap().0.report.pass);
    assert!(!closed(&f).1, "wrong-rate captured tail must enter FINAL");
    let (report, _) = f.final_snapshot("UNIT").unwrap();
    assert!(!report.receiver.frame_rate_ok);
    assert_eq!(report.report.unpaired, 1);
    push(&mut f, 721, true);
    assert!(
        !closed(&f).1,
        "exact late KEY cannot repair wrong-rate FILL"
    );
}
#[test]
fn final_tail_unreadable_fill_cannot_hide_behind_settled_prefix() {
    let mut f = healthy_prefix();
    let mut frame = wire(721, false);
    frame.data.fill(0);
    let decoded = Decoded::frame(
        Layout::FillKey,
        false,
        5_000_000_000 + 721 * 16_683_333,
        &frame,
    )
    .unwrap();
    assert!(matches!(&decoded, Decoded::Fill(f) if f.a.is_none()));
    f.observe(decoded, 12536).unwrap();
    assert!(f.snapshot("UNIT").unwrap().0.report.pass);
    assert!(!closed(&f).1, "unreadable captured tail must enter FINAL");
    push(&mut f, 721, true);
    assert!(!closed(&f).1, "late KEY cannot repair unreadable FILL");
}
#[test]
fn final_tail_exact_late_key_completes_pair_but_earlier_unmatched_failure_remains() {
    let mut f = healthy_prefix();
    push(&mut f, 721, false);
    assert!(f.snapshot("UNIT").unwrap().0.report.pass);
    push(&mut f, 721, true);
    assert!(closed(&f).1);
    let (report, _) = f.final_snapshot("UNIT").unwrap();
    assert_eq!(
        (report.receiver.fill_received, report.receiver.key_received),
        (721, 721)
    );
    assert_eq!(report.report.frames, 601);
    push(&mut f, 722, false); // This KEY never arrives.
    push(&mut f, 723, false);
    push(&mut f, 723, true); // Completes only the last pair, not the earlier failure.
    assert!(!f.snapshot("UNIT").unwrap().0.report.pass);
    assert!(!closed(&f).1);
    assert_eq!(f.final_snapshot("UNIT").unwrap().0.report.unpaired, 1);
}
#[test]
fn shutdown_inflight_key_is_delivered_once_and_original_exact_pair_can_close() {
    let mut f = healthy_prefix();
    push(&mut f, 721, false);
    let stop = AtomicBool::new(false);
    let failed = AtomicBool::new(false);
    let (tx, rx) = mpsc::sync_channel(1);
    let mut calls = 0;
    receive_frames(
        || {
            calls += 1;
            // Deterministic UNIT capture boundary: stop is set while a capture
            // is in flight, before that call returns its original KEY pixels.
            stop.store(true, Ordering::Relaxed);
            Ok(Some(wire(721, true)))
        },
        0,
        true,
        Layout::FillKey,
        &stop,
        &failed,
        &tx,
    );
    assert_eq!(calls, 1, "no new capture/drain budget after stop");
    assert!(!failed.load(Ordering::Relaxed));
    let got = rx.try_recv().expect("in-flight KEY must survive shutdown");
    assert!(rx.try_recv().is_err());
    let Decoded::Key(key) = &got.decoded else {
        panic!("original KEY required")
    };
    assert_eq!(key.tc_100ns, f.fills.last().unwrap().tc_100ns);
    // Generated UNIT arrival series ending at the actual helper's arrival;
    // no wall-clock pacing or SDK, and no production arrival field rewritten.
    for (i, fill) in f.fills.iter_mut().enumerate() {
        fill.arrival_ns = key.arrival_ns - (720 - i as u64) * 16_683_333;
    }
    for (i, key_frame) in f.keys.iter_mut().enumerate() {
        key_frame.arrival_ns = key.arrival_ns - (720 - i as u64) * 16_683_333;
    }
    f.observe(got.decoded, 12536).unwrap();
    assert!(closed(&f).1);
    assert_eq!(f.final_snapshot("UNIT").unwrap().0.report.frames, 601);
}
#[test]
fn shutdown_inflight_fill_is_not_discarded_and_queue_or_decode_failure_latches() {
    let mut f = healthy_prefix();
    let stop = AtomicBool::new(false);
    let failed = AtomicBool::new(false);
    let (tx, rx) = mpsc::sync_channel(1);
    receive_frames(
        || {
            stop.store(true, Ordering::Relaxed);
            Ok(Some(wire(721, false)))
        },
        0,
        false,
        Layout::FillKey,
        &stop,
        &failed,
        &tx,
    );
    assert!(!failed.load(Ordering::Relaxed));
    f.observe(rx.try_recv().unwrap().decoded, 12536).unwrap();
    assert!(
        !closed(&f).1,
        "already captured final FILL is never omitted"
    );
    for malformed in [false, true] {
        let stop = AtomicBool::new(false);
        let failed = AtomicBool::new(false);
        let (tx, _rx) = mpsc::sync_channel(0); // A full bounded queue cannot silently drop a fact.
        receive_frames(
            || {
                stop.store(true, Ordering::Relaxed);
                let mut frame = wire(721, true);
                if malformed {
                    frame.data.pop();
                }
                Ok(Some(frame))
            },
            0,
            true,
            Layout::FillKey,
            &stop,
            &failed,
            &tx,
        );
        assert!(failed.load(Ordering::Relaxed));
    }
}
#[test]
fn final_tail_key_facts_are_not_trimmed_and_fill_alpha_uses_its_complete_tail() {
    let mut f = healthy_prefix();
    let mut frame = wire(721, true);
    frame.rate_den = 1;
    f.observe(
        Decoded::frame(
            Layout::FillKey,
            true,
            5_000_000_000 + 721 * 16_683_333,
            &frame,
        )
        .unwrap(),
        12536,
    )
    .unwrap();
    assert!(f.snapshot("UNIT").unwrap().0.report.pass);
    assert!(!closed(&f).1, "all retained KEY facts enter final too");
    assert_eq!(
        f.final_snapshot("UNIT").unwrap().0.receiver.key_received,
        721
    );
    let group = json!({"name":"NOPLAYOUT M5 unit-alpha","sources":["NOPLAYOUT M5 unit-alpha"],"layout":"fill-alpha","fill":"shaped"});
    let mut opts = options(&group).unwrap();
    opts.width = W;
    opts.height = H;
    let mut alpha = Facts::new(opts);
    for n in 1..=721 {
        let mut data = vec![0; W as usize * H as usize * 4];
        layout::paint(&mut data, W, H, n, u64::from(n) * 16_683, n);
        let frame = ReceivedFrame {
            data,
            fourcc: PixelFormat::Bgra.fourcc(),
            ..wire(n, false)
        };
        alpha
            .observe(
                Decoded::frame(
                    Layout::FillAlpha,
                    false,
                    5_000_000_000 + u64::from(n) * 16_683_333,
                    &frame,
                )
                .unwrap(),
                1000 + u64::from(n) * 16,
            )
            .unwrap();
    }
    assert!(closed(&alpha).1);
    assert_eq!(
        alpha
            .final_snapshot("UNIT")
            .unwrap()
            .0
            .receiver
            .fill_received,
        721
    );
}
#[test]
fn settled_snapshot_waits_for_last_key_but_never_omits_an_earlier_unmatched_fill() {
    let mut f = facts();
    for n in 1..=720 {
        push(&mut f, n, false);
        push(&mut f, n, true);
    }
    let (clean, stamp) = f.snapshot("UNIT").unwrap();
    assert!(clean.report.pass, "{clean:?}");
    assert_eq!(clean.report.frames, 600);
    assert_eq!(stamp, 12520);
    push(&mut f, 721, false);
    let (settled, stamp2) = f.snapshot("UNIT").unwrap();
    assert!(settled.report.pass);
    assert_eq!(settled.report.frames, 600);
    assert_eq!(stamp2, stamp);
    push(&mut f, 722, false);
    push(&mut f, 722, true); // Missing KEY721 is now INSIDE the settled prefix.
    let (failed, _) = f.snapshot("UNIT").unwrap();
    assert!(!failed.report.pass);
    assert!(failed.report.unpaired > 0);
    for n in 723..=730 {
        push(&mut f, n, false);
        push(&mut f, n, true);
    }
    let (still_failed, _) = f.snapshot("UNIT").unwrap();
    assert!(!still_failed.report.pass);
    assert!(still_failed.report.unpaired > 0);
}
#[test]
fn empty_unreadable_wrong_rate_and_dead_plane_cannot_become_clean_by_serializing() {
    let mut f = facts();
    assert!(f.snapshot("UNIT").is_err());
    let blank = ReceivedFrame {
        width: W,
        height: H,
        fourcc: PixelFormat::Bgrx.fourcc(),
        rate_num: 60_000,
        rate_den: 1001,
        timecode_100ns: 0,
        metadata: None,
        data: vec![0; W as usize * H as usize * 4],
    };
    f.observe(
        Decoded::frame(Layout::FillKey, false, 0, &blank).unwrap(),
        0,
    )
    .unwrap();
    assert!(f.snapshot("UNIT").is_err());
    for n in 1..=720 {
        push(&mut f, n, false);
        push(&mut f, n, true);
    }
    let stamp = f.snapshot("UNIT").unwrap().1;
    for n in 721..=725 {
        push(&mut f, n, false);
    }
    assert_eq!(
        f.snapshot("UNIT").unwrap().1,
        stamp,
        "new FILLs or file refresh cannot freshen a dead KEY"
    );
    let mut frame = wire(721, true);
    frame.rate_den = 1;
    f.observe(
        Decoded::frame(
            Layout::FillKey,
            true,
            5_000_000_000 + 721 * 16_683_333,
            &frame,
        )
        .unwrap(),
        99999,
    )
    .unwrap();
    let (bad, _) = f.snapshot("UNIT").unwrap();
    assert!(!bad.report.pass);
    assert!(!bad.receiver.frame_rate_ok);
}
#[test]
fn decoded_caps_and_regression_are_explicit_refusals() {
    let mut f = facts();
    push(&mut f, 2, false);
    let frame = wire(1, false);
    let decoded = Decoded::frame(Layout::FillKey, false, 1, &frame).unwrap();
    assert!(f.observe(decoded, 1).is_err());
    let item = f.fills[0].clone();
    f.fills = vec![item; MAX_FACTS];
    let frame = wire(3, false);
    let decoded = Decoded::frame(Layout::FillKey, false, 1, &frame).unwrap();
    assert!(f.observe(decoded, 1).unwrap_err().contains("cap"));
    let mut frame = wire(3, false);
    frame.data.pop();
    assert!(Decoded::frame(Layout::FillKey, false, 1, &frame).is_err());
}

#[test]
fn retained_sdk_arrivals_use_original_per_plane_watchdog_without_refresh_or_reset() {
    use noplayout_oracle::watchdog::{Plane, Stall, Watchdog};
    let root = std::env::temp_dir().join(format!("m5-coload-watchdog-unit-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(root.clone());
    let mut log = fs::File::create(root.join("UNIT-decoded.jsonl")).unwrap();
    let start = Instant::now();
    let mut f = facts();
    f.watchdog = Watchdog::new(start, true, f.opts.lead_in_timeout, f.opts.frame_timeout);
    let mut session = vec![f];
    for key in [false, true] {
        let decoded = Decoded::frame(Layout::FillKey, key, 1, &wire(1, key)).unwrap();
        retain(
            Got {
                group: 0,
                wall: 1,
                arrival: start + Duration::from_secs(1),
                decoded,
            },
            &mut session,
            &mut log,
        )
        .unwrap();
    }
    assert!(
        session[0]
            .watchdog
            .check(start + Duration::from_secs(11))
            .is_none()
    );
    let decoded = Decoded::frame(Layout::FillKey, false, 2, &wire(2, false)).unwrap();
    retain(
        Got {
            group: 0,
            wall: 2,
            arrival: start + Duration::from_secs(12),
            decoded,
        },
        &mut session,
        &mut log,
    )
    .unwrap();
    assert_eq!(
        session[0].watchdog.check(start + Duration::from_secs(12)),
        Some(Stall::Frame {
            planes: vec![Plane::Key]
        })
    );
    let mut never = facts();
    never.watchdog = Watchdog::new(
        start,
        true,
        never.opts.lead_in_timeout,
        never.opts.frame_timeout,
    );
    assert_eq!(
        never.watchdog.check(start + Duration::from_secs(61)),
        Some(Stall::LeadIn {
            missing: vec![Plane::Fill, Plane::Key]
        })
    );
}
