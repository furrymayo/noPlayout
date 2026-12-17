#[test]
fn renderer_failure_clears_capture_as_unavailable_not_as_a_different_capture() {
    assert_eq!(check_capture_token(Some("current"), "current"), Ok(()));
    assert_eq!(
        check_capture_token(Some("replacement"), "old"),
        Err(PreviewError::Stale)
    );
    assert_eq!(
        check_capture_token(None, "old"),
        Err(PreviewError::Unavailable)
    );
}

fn expected_capture() -> Pending {
    let (reply, _) = oneshot::channel();
    Pending {
        request: 7,
        reply,
        origin: "run/42/3".into(),
        hash: "b".repeat(64),
        document_hash: "a".repeat(64),
        live: Live {
            frame_seq: 90,
            draft_hash: "b".repeat(64),
            segment_id: Some("in".into()),
            time_ms: 250.0,
            paused: true,
            looping: false,
        },
        raster: Raster {
            width: 1920,
            height: 1080,
            frame_rate: crate::designed::FrameRate {
                numerator: 60000,
                denominator: 1001,
            },
        },
        source_kind: PreviewSourceKind::Designed,
        deadline: Instant::now() + crate::editor::session::COMMAND_TIMEOUT,
    }
}
#[test]
fn playing_current_requires_its_own_paint_and_non_looping_time_never_goes_backwards() {
    let mut pending = expected_capture();
    pending.live.paused = false;
    let mut frame = captured_frame();
    frame.paused = false;
    frame.time_ms_bits = 275f64.to_bits();
    assert_eq!(validate_proof(&pending, "run/42/3", &frame), Ok(()));
    frame.time_ms_bits = 249f64.to_bits();
    assert_eq!(validate_proof(&pending, "run/42/3", &frame), Err(PreviewError::Stale));
    pending.live.looping = true;
    frame.looping = true;
    frame.time_ms_bits = 0f64.to_bits();
    assert_eq!(validate_proof(&pending, "run/42/3", &frame), Ok(()));
    assert_eq!(validate_proof(&pending, "run/42/2", &frame), Err(PreviewError::Stale));
    frame.frame_seq = pending.live.frame_seq;
    assert_eq!(validate_proof(&pending, "run/42/3", &frame), Err(PreviewError::Stale));
}
fn captured_frame() -> noplayout_proto::EditorPaint {
    noplayout_proto::EditorPaint {
        frame_seq: 91,
        document_hash: "a".repeat(64),
        draft_hash: "b".repeat(64),
        segment_id: "in".into(),
        time_ms_bits: 250f64.to_bits(),
        paused: true,
        looping: false,
        width: 1920,
        height: 1080,
    }
}
#[test]
fn proof_requires_own_load_command_draft_raster_position_and_new_paint() {
    let pending = expected_capture();
    let frame = captured_frame();
    assert_eq!(validate_proof(&pending, "run/42/3", &frame), Ok(()));
    for origin in ["run/41/3", "run/42/2", "other/42/3", ""] {
        assert_eq!(
            validate_proof(&pending, origin, &frame),
            Err(PreviewError::Stale)
        );
    }
    for changed in [
        "sequence", "document", "draft", "raster", "segment", "time", "paused", "loop",
    ] {
        let mut bad = frame.clone();
        match changed {
            "sequence" => bad.frame_seq = 90,
            "document" => bad.document_hash = "c".repeat(64),
            "draft" => bad.draft_hash = "c".repeat(64),
            "raster" => bad.width = 960,
            "segment" => bad.segment_id = "out".into(),
            "time" => bad.time_ms_bits = 251f64.to_bits(),
            "paused" => bad.paused = false,
            "loop" => bad.looping = true,
            _ => unreachable!(),
        }
        assert_eq!(
            validate_proof(&pending, "run/42/3", &bad),
            Err(PreviewError::Stale),
            "{changed}"
        );
    }
}
#[test]
fn coded_proof_uses_its_fresh_observed_control_time_not_a_seek_or_latest_stamp() {
    let mut pending = expected_capture();
    pending.source_kind = PreviewSourceKind::Coded;
    pending.live.paused = false;
    let mut frame = captured_frame();
    frame.paused = false;
    frame.time_ms_bits = 451.25f64.to_bits();
    assert_eq!(validate_proof(&pending, "run/42/3", &frame), Ok(()));
    frame.time_ms_bits = f64::NAN.to_bits();
    assert_eq!(
        validate_proof(&pending, "run/42/3", &frame),
        Err(PreviewError::Stale)
    );
    frame.time_ms_bits = 451.25f64.to_bits();
    frame.looping = true;
    assert_eq!(
        validate_proof(&pending, "run/42/3", &frame),
        Err(PreviewError::Stale)
    );
}

#[test]
fn artifact_reader_is_bounded_and_does_not_follow_symlinks() {
    let root = crate::editor::testing::temp_dir("capture-reader");
    let path = root.join("sample");
    assert_eq!(read_bounded(&path, 8), Err(PreviewError::Unavailable));
    std::fs::write(&path, b"fixture").unwrap();
    assert_eq!(read_bounded(&path, 8).unwrap(), b"fixture");
    assert_eq!(read_bounded(&path, 6), Err(PreviewError::Invalid));
    #[cfg(unix)]
    {
        let link = root.join("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert_eq!(read_bounded(&link, 8), Err(PreviewError::Invalid));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn artifact_spool_cleanup_preserves_unrelated_cache_files_and_link_targets() {
    let root = crate::editor::testing::temp_dir("capture-spool");
    let cache = root.join("cache");
    cleanup_spool(&cache).unwrap();
    let captures = cache.join("captures");
    std::fs::create_dir_all(&captures).unwrap();
    let retained = cache.join("unrelated");
    std::fs::write(&retained, b"retain").unwrap();
    std::fs::write(captures.join("capture-7.png"), b"fixture").unwrap();
    std::fs::write(captures.join("capture-7.png.proof"), b"fixture").unwrap();
    cleanup_spool(&cache).unwrap();
    assert!(!captures.exists());
    assert_eq!(std::fs::read(&retained).unwrap(), b"retain");
    #[cfg(unix)]
    {
        let target = root.join("retained-directory");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("fixture"), b"retain").unwrap();
        std::os::unix::fs::symlink(&target, &captures).unwrap();
        cleanup_spool(&cache).unwrap();
        assert_eq!(std::fs::read(target.join("fixture")).unwrap(), b"retain");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn late_native_results_are_retired_without_deleting_the_current_verifiers_files() {
    let cache = crate::editor::testing::temp_dir("capture-late-result");
    std::fs::create_dir_all(cache.join("captures")).unwrap();
    let prior = capture_path(&cache, 1);
    let current = capture_path(&cache, 2);
    std::fs::write(&prior, b"prior").unwrap();
    std::fs::write(prior.with_extension("png.proof"), b"prior").unwrap();
    std::fs::write(&current, b"current").unwrap();
    assert!(late_capture_path(&cache, 0, 2).is_none());
    assert!(late_capture_path(&cache, 1, 2).is_none(), "a duplicate current receipt must not race its verifier");
    assert!(late_capture_path(&cache, 2, 2).is_none(), "never-issued requests have no owned path");
    retire_prior_capture(&cache, 1);
    assert!(prior.is_file(), "starting request 1 must not retire itself");
    retire_prior_capture(&cache, 2);
    assert!(!prior.exists());
    assert!(!prior.with_extension("png.proof").exists());
    assert_eq!(std::fs::read(&current).unwrap(), b"current");
    // A cancelled encoder may finish AFTER the next request's initial cleanup.
    std::fs::write(&prior, b"late").unwrap();
    std::fs::write(prior.with_extension("png.proof"), b"late").unwrap();
    let late = late_capture_path(&cache, 1, 3).expect("completed old request is retired");
    remove_capture(&late);
    assert!(!prior.exists());
    assert!(!prior.with_extension("png.proof").exists());
    assert_eq!(std::fs::read(&current).unwrap(), b"current");
    assert!(late_capture_path(&cache, 2, 3).is_none());
    std::fs::remove_dir_all(cache).unwrap();
}
