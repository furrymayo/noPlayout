//! Saga sequencing tests with an explicit actor-reply barrier, not native paint evidence.
use super::*;
use crate::editor::session::wire::CommandKind;

fn handle() -> (PreviewHandle, mpsc::Receiver<Msg>) {
    let (tx, rx) = mpsc::channel(32);
    let (status, _) = broadcast::channel(64);
    let (identity, _) = watch::channel(None);
    let (viewers, _) = watch::channel(0);
    (
        PreviewHandle {
            tx,
            status,
            sessions: SessionBus::default(),
            hub: crate::monitor::Hub::new(),
            identity,
            viewers,
        },
        rx,
    )
}
fn snapshot(time_ms: f64, paused: bool) -> Snapshot {
    Snapshot {
        identity: PreviewIdentity {
            lease_id: "lease".into(),
            document_revision: 3,
            request_id: "original".into(),
            edit_sequence: 8,
        },
        hash: "b".repeat(64),
        source_kind: PreviewSourceKind::Designed,
        raster: Raster {
            width: 16,
            height: 16,
            frame_rate: crate::designed::FrameRate {
                numerator: 60000,
                denominator: 1001,
            },
        },
        live: Live {
            frame_seq: 91,
            draft_hash: "b".repeat(64),
            segment_id: Some("in".into()),
            time_ms,
            paused,
            looping: false,
        },
        draft: None,
        data: json!({}),
        hidden: vec![],
    }
}
fn completed(original: &Snapshot, paused: bool) -> PreviewStatus {
    PreviewStatus::Running {
        source_kind: original.source_kind,
        lease_id: original.identity.lease_id.clone(),
        document_revision: original.identity.document_revision,
        request_id: original.identity.request_id.clone(),
        edit_sequence: original.identity.edit_sequence,
        draft_hash: original.hash.clone(),
        segment_id: original.live.segment_id.clone(),
        time_ms: original.live.time_ms,
        paused,
        r#loop: original.live.looping,
        health: None,
    }
}
fn restore() -> Restore {
    Restore {
        inventory: false,
        looping: false,
        presentation: false,
    }
}
async fn next_control(
    rx: &mut mpsc::Receiver<Msg>,
) -> (
    control::Request,
    oneshot::Sender<Result<PreviewStatus, PreviewError>>,
) {
    let Msg::Capture(Message::Control(token, request, reply)) = rx.recv().await.unwrap() else {
        panic!("only a private capture control is expected")
    };
    assert_eq!(token, "capture-token");
    (request, reply)
}
async fn check_restore(time_ms: f64, paused: bool) {
    let (p, mut rx) = handle();
    let original = snapshot(time_ms, paused);
    let copy = original.clone();
    let task =
        tokio::spawn(async move { p.restore_capture("capture-token", &copy, restore()).await });
    let (seek, reply) = next_control(&mut rx).await;
    assert!(
        matches!(seek.kind(), CommandKind::Seek { segment_id, time_ms: at } if segment_id == "in" && *at == time_ms)
    );
    assert!(
        !task.is_finished(),
        "seek still needs the actor's own-paint completion"
    );
    assert!(
        rx.try_recv().is_err(),
        "resume cannot overtake seek completion"
    );
    reply.send(Ok(completed(&original, true))).unwrap();
    if !paused {
        let (resume, reply) = next_control(&mut rx).await;
        assert!(matches!(resume.kind(), CommandKind::Resume));
        assert!(!task.is_finished(), "resume needs a separate completion");
        reply.send(Ok(completed(&original, false))).unwrap();
    }
    assert_eq!(task.await.unwrap(), Ok(()));
    assert!(
        rx.try_recv().is_err(),
        "never substitute Play or mutate an unchanged filter"
    );
}
#[tokio::test]
async fn playing_at_nonzero_restores_seek_then_private_resume() {
    check_restore(250.0, false).await;
}
#[tokio::test]
async fn playing_at_zero_still_uses_resume_not_play() {
    check_restore(0.0, false).await;
}
#[tokio::test]
async fn paused_at_nonzero_restores_seek_without_resume() {
    check_restore(250.0, true).await;
}
#[tokio::test]
async fn paused_at_zero_restores_seek_without_resume() {
    check_restore(0.0, true).await;
}
#[tokio::test]
async fn close_cancellation_during_seek_never_dispatches_resume() {
    let (p, mut rx) = handle();
    let original = snapshot(250.0, false);
    let task = tokio::spawn(async move {
        p.restore_capture("capture-token", &original, restore())
            .await
    });
    let (seek, reply) = next_control(&mut rx).await;
    assert!(matches!(seek.kind(), CommandKind::Seek { .. }));
    drop(reply);
    assert_eq!(task.await.unwrap(), Err(PreviewError::Unavailable));
    assert!(rx.try_recv().is_err());
}
#[tokio::test]
async fn close_cancellation_during_resume_fails_without_restart_or_retry() {
    let (p, mut rx) = handle();
    let original = snapshot(250.0, false);
    let copy = original.clone();
    let task =
        tokio::spawn(async move { p.restore_capture("capture-token", &copy, restore()).await });
    let (_, reply) = next_control(&mut rx).await;
    reply.send(Ok(completed(&original, true))).unwrap();
    let (resume, reply) = next_control(&mut rx).await;
    assert!(matches!(resume.kind(), CommandKind::Resume));
    reply.send(Err(PreviewError::LeaseGone)).unwrap();
    assert_eq!(task.await.unwrap(), Err(PreviewError::LeaseGone));
    assert!(rx.try_recv().is_err());
}
