#[test]
fn capture_takes_only_a_physically_matched_slot_and_writes_its_own_provenance() {
    let dir = std::env::temp_dir().join(format!("editor-bound-png-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let shared = EditorShared::new(tx, dir.clone());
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
    shared.capture_pending.store(19, Ordering::Release);
    shared.matched(None);
    assert!(
        shared.capture_slot.lock().unwrap().is_none(),
        "unmatched callback cannot complete a capture"
    );
    shared.matched(Some((
        frame.clone(),
        Slot {
            pixels: vec![0, 0, 255, 255, 0, 0, 0, 0],
            width: 2,
            height: 1,
            seq: 999,
            observation: None,
            origin: None,
        },
    )));
    let (request, slot) = shared
        .capture_slot
        .lock()
        .unwrap()
        .take()
        .expect("matched paint must reach capture work");
    assert_eq!(slot.observation.as_ref(), Some(&frame));
    assert_eq!(slot.origin.as_deref(), Some("run/42/3"));
    shared.finish_capture(request, slot);
    let Wake::Event(Event::EditorCaptured { path, sha256, .. }) = rx.recv().unwrap() else {
        panic!("capture event")
    };
    let proof: (noplayout_proto::EditorPaint, String) =
        proto::read_frame(&mut std::fs::File::open(format!("{path}.proof")).unwrap()).unwrap();
    assert_eq!(proof.0, frame);
    assert_eq!(proof.1, "run/42/3");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(format!("{path}.proof"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    assert_eq!(sha256, hex(&Sha256::digest(std::fs::read(path).unwrap())));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn capture_never_overwrites_an_existing_artifact_or_follows_its_symlink() {
    let dir = std::env::temp_dir().join(format!(
        "editor-capture-no-overwrite-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let shared = EditorShared::new(tx, dir.clone());
    let path = dir.join("capture-7.png");
    let retained = b"existing bytes must not be overwritten";
    std::fs::write(&path, retained).unwrap();
    let slot = || Slot {
        pixels: vec![0, 0, 255, 255],
        width: 1,
        height: 1,
        seq: 1,
        observation: None,
        origin: None,
    };
    shared.finish_capture(7, slot());
    assert!(matches!(
        rx.recv().unwrap(),
        Wake::Event(Event::EditorCaptureFailed { request: 7, .. })
    ));
    assert_eq!(std::fs::read(&path).unwrap(), retained);
    #[cfg(unix)]
    {
        std::fs::remove_file(&path).unwrap();
        let target = dir.join("retained.png");
        std::fs::write(&target, retained).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        shared.finish_capture(7, slot());
        assert!(matches!(
            rx.recv().unwrap(),
            Wake::Event(Event::EditorCaptureFailed { request: 7, .. })
        ));
        assert_eq!(std::fs::read(&target).unwrap(), retained);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
