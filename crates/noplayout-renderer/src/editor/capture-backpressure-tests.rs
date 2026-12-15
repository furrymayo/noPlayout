// Fault-injection unit test of the actual relay/PNG workers, not a native CEF claim.
struct BlockedMonitorWriter {
    entered: std::sync::mpsc::Sender<()>,
    release: std::sync::mpsc::Receiver<()>,
    blocked: bool,
}
impl std::io::Write for BlockedMonitorWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if !self.blocked {
            self.blocked = true;
            self.entered.send(()).unwrap();
            self.release.recv().unwrap();
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn wait_for_capture(
    rx: &std::sync::mpsc::Receiver<Wake>,
    saw_bound_paint: &mut bool,
) -> Option<Event> {
    let until = Instant::now() + super::super::CAPTURE_TIMEOUT;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left).ok()? {
            Wake::Event(event @ Event::EditorCaptured { request: 7, .. }) => return Some(event),
            Wake::Event(Event::EditorFrameBound {
                load_id,
                command_seq,
                ..
            }) => {
                assert_eq!(load_id, "run/42");
                assert_eq!(command_seq, 3);
                *saw_bound_paint = true;
            }
            _ => {}
        }
    }
}
#[test]
fn stop_unblocks_both_empty_worker_queues() {
    let (wake, _events) = std::sync::mpsc::channel();
    let shared = EditorShared::new(wake, std::path::PathBuf::new());
    let (exited, exits) = std::sync::mpsc::channel();
    let mut workers = Vec::new();
    for capture in [false, true] {
        let copy = shared.clone();
        let exited = exited.clone();
        workers.push(std::thread::spawn(move || {
            let stopped = if capture {
                copy.take_capture().is_none()
            } else {
                copy.take().is_none()
            };
            exited.send(stopped).unwrap();
        }));
    }
    shared.stop();
    for _ in 0..2 {
        assert!(exits.recv_timeout(super::super::CAPTURE_TIMEOUT).unwrap());
    }
    for worker in workers {
        worker.join().unwrap();
    }
}

#[test]
fn png_from_matched_paint_completes_while_monitor_writer_is_blocked() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "editor-png-backpressure-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let (wake, events) = std::sync::mpsc::channel();
    let shared = EditorShared::new(wake, dir.clone());
    shared.connected.store(true, Ordering::Relaxed);
    shared.credits.store(2, Ordering::Release);
    let pixels = vec![0, 0, 255, 255, 0, 0, 0, 0];
    shared.offer(&pixels, 2, 1, 1);
    let (entered, is_blocked) = std::sync::mpsc::channel();
    let (release, unblock) = std::sync::mpsc::channel();
    let copy = shared.clone();
    let worker = std::thread::spawn(move || {
        run_relay(
            copy,
            BlockedMonitorWriter {
                entered,
                release: unblock,
                blocked: false,
            },
            MonitorConfig {
                width: 2,
                height: 1,
                quality: 80,
                every_n: 1,
            },
        )
    });
    is_blocked
        .recv_timeout(super::super::CAPTURE_TIMEOUT)
        .unwrap();
    let frame = noplayout_proto::EditorPaint {
        frame_seq: 91,
        document_hash: "a".repeat(64),
        draft_hash: "b".repeat(64),
        segment_id: "in".into(),
        time_ms_bits: 250f64.to_bits(),
        paused: true,
        looping: false,
        width: 2,
        height: 1,
    };
    shared
        .frame_origin
        .lock()
        .unwrap()
        .insert(91, "run/42/3".into());
    shared.capture_pending.store(7, Ordering::Release);
    let began = Instant::now();
    shared.matched(Some((
        frame,
        Slot {
            pixels,
            width: 2,
            height: 1,
            seq: 91,
            observation: None,
            origin: None,
        },
    )));
    let mut saw_bound_paint = false;
    let before_unblock = wait_for_capture(&events, &mut saw_bound_paint);
    let elapsed_us = began.elapsed().as_micros();
    let queued = shared.capture_slot.lock().unwrap().is_some();
    eprintln!(
        "CAPTURE_BACKPRESSURE captured_before_unblock={} own_paint_before_unblock={} queued={} elapsed_us={elapsed_us}",
        before_unblock.is_some(),
        saw_bound_paint,
        queued
    );
    release.send(()).unwrap();
    // Drain only for cleanup on a RED run. A late result NEVER changes the verdict below.
    if before_unblock.is_none() {
        let mut ignored_paint = false;
        let _ = wait_for_capture(&events, &mut ignored_paint);
    }
    shared.stop();
    worker.join().unwrap();
    if let Some(Event::EditorCaptured {
        path,
        sha256,
        width,
        height,
        ..
    }) = &before_unblock
    {
        assert_eq!((*width, *height), (2, 1));
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(&hex(&Sha256::digest(&bytes)), sha256);
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(&pixels[..info.buffer_size()], &[255, 0, 0, 255, 0, 0, 0, 0]);
    }
    std::fs::remove_dir_all(dir).unwrap();
    assert!(
        before_unblock.is_some(),
        "a matched paint sat behind unrelated monitor I/O for the entire unchanged native capture deadline"
    );
    assert!(
        !saw_bound_paint,
        "PNG completion must not acknowledge a monitor paint before its socket write"
    );
}
