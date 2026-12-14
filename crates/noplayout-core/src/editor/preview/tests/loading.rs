use super::*;
#[tokio::test(flavor = "multi_thread")]
async fn failed_preview_closes_its_frame_watchers_without_waiting_for_the_client() {
    let _fork = crate::FORK_GUARD.read().await;
    let fx = Fx::new();
    let handle = fx.handle(meter(&Arc::new(AtomicU64::new(100)), 1000), priority(true));
    let lease = lease_id(&handle.start_preview(designed_start()).await.unwrap());
    let frames = handle.frames(&lease).unwrap();
    wait_for(&handle, &lease, |s| {
        matches!(s, PreviewStatus::Failed { .. })
    })
    .await;
    assert!(
        frames.latest.has_changed().is_err(),
        "failure must close the frame cell even when the client does not close its socket"
    );
    assert!(handle.frames(&lease).is_none());
    drop(frames);
    assert_eq!(*handle.viewers.borrow(), 0);
    handle.shutdown().await;
}
#[test]
fn frame_viewers_are_bounded_and_released_on_drop() {
    let (tx, _rx) = mpsc::channel(1);
    let (status, _) = broadcast::channel(1);
    let (identity, _) = watch::channel(None);
    let (viewers, _rx) = watch::channel(0);
    let hub = crate::monitor::Hub::new();
    hub.add_channel("lease");
    let p = PreviewHandle {
        tx,
        status,
        identity,
        viewers,
        hub,
        sessions: SessionBus::default(),
    };
    let mut held: Vec<_> = (0..4).map(|_| p.frames("lease").unwrap()).collect();
    assert!(
        p.frames("lease").is_none(),
        "slow readers cannot grow inline encoding memory without a bound"
    );
    held.pop();
    assert!(p.frames("lease").is_some());
    assert!(p.frames("other").is_none());
    drop(held);
    assert_eq!(*p.viewers.borrow(), 0);
}
#[test]
fn load_identity_rejects_other_incarnations_drafts_rasters_times_and_old_sequences() {
    let draft = super::drafts::inventory("Load");
    let mut loaded = load::Loaded::new(
        crate::designed::api::PreviewIdentity {
            lease_id: "lease".into(),
            document_revision: 3,
            request_id: "load".into(),
            edit_sequence: 8,
        },
        draft.clone(),
        1,
    );
    loaded.load_id = Some("run/1".into());
    let mut frame = noplayout_proto::EditorPaint {
        frame_seq: 1,
        document_hash: draft.document_hash().into(),
        draft_hash: draft.hash().into(),
        segment_id: "in".into(),
        time_ms_bits: 0.0_f64.to_bits(),
        paused: true,
        looping: false,
        width: 1920,
        height: 1080,
    };
    assert!(
        loaded.accept(&frame, "run/2", 1).is_none(),
        "same draft, different Load must not match"
    );
    for mutate in [
        |f: &mut noplayout_proto::EditorPaint| f.draft_hash = "0".repeat(64),
        |f: &mut noplayout_proto::EditorPaint| f.document_hash = "0".repeat(64),
        |f: &mut noplayout_proto::EditorPaint| f.width = 960,
        |f: &mut noplayout_proto::EditorPaint| f.segment_id = "missing".into(),
        |f: &mut noplayout_proto::EditorPaint| f.time_ms_bits = f64::NAN.to_bits(),
        |f: &mut noplayout_proto::EditorPaint| f.time_ms_bits = 501.0_f64.to_bits(),
    ] {
        let mut bad = frame.clone();
        mutate(&mut bad);
        assert!(loaded.accept(&bad, "run/1", 1).is_none());
    }
    assert!(
        loaded.accept(&frame, "run/1", 0).is_none(),
        "pre-command paint must not match"
    );
    assert!(
        loaded.accept(&frame, "run/1", 2).is_none(),
        "future command must not be guessed"
    );
    let live = loaded.accept(&frame, "run/1", 1).unwrap();
    assert_eq!(live.frame_seq, 1);
    assert_eq!(live.time_ms, 0.0);
    assert!(loaded.accept(&frame, "run/1", 1).is_none());
    frame.frame_seq = 2;
    assert!(loaded.accept(&frame, "run/1", 1).is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn load_checks_identity_before_install_and_never_runs_on_hello_or_page_load() {
    let _fork = crate::FORK_GUARD.read().await;
    let fx = Fx::new();
    let handle = fx.handle(meter(&Arc::new(AtomicU64::new(100)), 1000), priority(false));
    let draft = super::drafts::inventory("Load");
    let mut start = designed_start();
    if let PreviewStart::Designed { document_id, .. } = &mut start {
        *document_id = draft.document().id.clone();
    }
    let lease = lease_id(&handle.start_preview(start).await.unwrap());
    let identity = crate::designed::api::PreviewIdentity {
        lease_id: lease.clone(),
        document_revision: 3,
        request_id: "load".into(),
        edit_sequence: 8,
    };
    assert_eq!(
        handle
            .load_draft(
                crate::designed::api::PreviewIdentity {
                    edit_sequence: u64::MAX,
                    ..identity.clone()
                },
                draft.clone()
            )
            .await,
        Err(PreviewError::Invalid)
    );
    assert_eq!(
        handle
            .load_draft(
                crate::designed::api::PreviewIdentity {
                    document_revision: 2,
                    ..identity.clone()
                },
                draft.clone()
            )
            .await,
        Err(PreviewError::Stale)
    );
    assert_eq!(
        handle
            .load_draft(
                crate::designed::api::PreviewIdentity {
                    lease_id: "unknown".into(),
                    ..identity.clone()
                },
                draft.clone()
            )
            .await,
        Err(PreviewError::LeaseGone)
    );
    assert_eq!(
        handle
            .load_draft(
                crate::designed::api::PreviewIdentity {
                    request_id: String::new(),
                    ..identity.clone()
                },
                draft.clone()
            )
            .await,
        Err(PreviewError::Invalid)
    );
    assert!(
        handle
            .draft_asset(lease.clone(), draft.hash().into(), "graphic.mjs".into())
            .await
            .is_none()
    );
    let queued = handle
        .load_draft(identity.clone(), draft.clone())
        .await
        .unwrap();
    assert!(
        matches!(queued, PreviewStatus::Starting { draft_hash: Some(hash), .. } if hash == draft.hash())
    );
    let frames = handle.frames(&lease).unwrap();
    let after_hello = wait_for(&handle, &lease, |_| !fx.editor_health()["pid"].is_null()).await;
    assert!(matches!(after_hello, PreviewStatus::Starting { .. }));
    assert!(
        frames.identity.borrow().is_none(),
        "Hello and EditorLoaded are not a paint"
    );
    assert_eq!(
        handle.load_draft(identity, draft.clone()).await,
        Err(PreviewError::Stale)
    );
    let stopped = handle.stop(lease.clone()).await.unwrap();
    assert!(
        matches!(stopped, PreviewStatus::Stopped { draft_hash: Some(hash), .. } if hash == draft.hash())
    );
    assert!(
        handle
            .draft_asset(lease, draft.hash().into(), "graphic.mjs".into())
            .await
            .is_none()
    );
    handle.shutdown().await;
}
