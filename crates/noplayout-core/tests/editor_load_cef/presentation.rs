use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::{connect_async, tungstenite::Message};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: build web then renderer bundle first"]
async fn presentation_route_checks_loaded_identity_changes_pixels_and_preserves_checkpoint() {
    let root = std::env::temp_dir().join(format!(
        "np-editor-presentation-{}",
        noplayout_core::new_token()
    ));
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let p = PreviewHandle::start(
        PreviewConfig::new(
            repo().join("target/debug/noplayout-renderer.app/Contents/MacOS/noplayout-renderer"),
            root.join("cache"),
        )
        .with_port(port),
        Box::new(NoMeter),
        Arc::new(OsPriority),
        HealthState::new(),
    );
    let editor = noplayout_core::editor::EditorHandle::open(
        root.join("editor"),
        Arc::new(noplayout_core::settings::fs::RealFs),
    )
    .await
    .unwrap();
    let doc = document();
    editor.create(doc.clone()).await.unwrap();
    let state = Arc::new(noplayout_core::http::ApiState {
        preview: Some(p.clone()),
        editor: Some(editor.clone()),
        data: Some(root.clone()),
        ..Default::default()
    });
    let (routes, _) = noplayout_core::http::editor::preview_router(true)
        .with_state(state)
        .split_for_parts();
    let router = Router::new()
        .route("/host/{asset}", get(host))
        .route("/ws/editor/{session}", get(socket))
        .route("/editor/drafts/{lease}/{hash}/{*key}", get(asset))
        .with_state(p.clone())
        .merge(routes);
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    let PreviewStatus::Starting { lease_id, .. } = p
        .start_preview(PreviewStart::Designed {
            document_id: doc.id.clone(),
            document_revision: 0,
            request_id: "start".into(),
            edit_sequence: 1,
            raster: doc.raster.clone(),
        })
        .await
        .unwrap()
    else {
        panic!("starting");
    };
    // A visible editor renews every two seconds (ADR 0145). Native startup/checkpoint
    // work must not accidentally turn this pixel test into an unrenewed-lease test.
    let renewal = renew_visible(p.clone(), lease_id.clone());
    let path = format!("/api/v1/editor/preview/leases/{lease_id}");
    let (status, load) = post(port, &format!("{path}/load"), &json!({"kind":"load", "leaseId":lease_id, "documentRevision":0, "requestId":"load", "editSequence":1, "document":doc})).await;
    assert_eq!(status, 200, "{load}");
    let (mut ws, _) = connect_async(format!("ws://localhost:{port}{path}/frames"))
        .await
        .unwrap();
    next_frame(&mut ws, "load").await;
    // In starts fully transparent and off-screen; use its visible terminal state so
    // hiding the rectangle must change actual pixels, not just the command result.
    assert_eq!(
        post(
            port,
            &format!("{path}/seek"),
            &json!({"kind":"seek", "leaseId":lease_id,
        "documentRevision":0, "requestId":"visible", "editSequence":1,
        "draftHash":load["draftHash"], "segmentId":"in", "timeMs":500.0})
        )
        .await
        .0,
        200
    );
    let before = next_frame(&mut ws, "visible").await;
    let baseline_checkpoint = checkpoint(&p, &lease_id).await;
    let baseline_status = p.state(lease_id.clone()).await.unwrap();
    let base = json!({"kind":"setPresentation", "leaseId":lease_id, "documentRevision":0, "requestId":"hidden", "editSequence":1, "draftHash":load["draftHash"], "hiddenElementIds":["bar"]});
    for (extra, expected) in [
        (json!({"draftHash":"0".repeat(64)}), 409),
        (json!({"editSequence":0}), 409),
        (json!({"documentRevision":1}), 409),
        (json!({"leaseId":"other"}), 422),
        (json!({"kind":"pause"}), 422),
        (json!({"hiddenElementIds":["unknown"]}), 422),
        (json!({"hiddenElementIds":["bar","bar"]}), 422),
    ] {
        let mut request = base.clone();
        request
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert_eq!(
            post(port, &format!("{path}/presentation"), &request)
                .await
                .0,
            expected
        );
        assert_eq!(p.state(lease_id.clone()).await.unwrap(), baseline_status);
    }
    let (status, hidden) = post(port, &format!("{path}/presentation"), &base).await;
    assert_eq!(status, 200, "{hidden}");
    assert_eq!(hidden["state"], "running");
    assert_eq!(hidden["draftHash"], load["draftHash"]);
    let filtered = next_frame(&mut ws, "hidden").await;
    assert!(filtered.frame_seq > before.frame_seq);
    assert!(
        filtered.frame_url != before.frame_url,
        "actual native JPEG changes when the rectangle is hidden"
    );
    assert_eq!(checkpoint(&p, &lease_id).await, baseline_checkpoint);
    let mut shown = base;
    shown["requestId"] = json!("shown");
    shown["hiddenElementIds"] = json!([]);
    let (status, response) = post(port, &format!("{path}/presentation"), &shown).await;
    assert_eq!(
        status,
        200,
        "show response {response}; lease {:?}",
        p.state(lease_id.clone()).await
    );
    let restored = next_frame(&mut ws, "shown").await;
    if restored.frame_url != before.frame_url {
        let later = next_frame(&mut ws, "shown").await;
        std::fs::write(
            root.join("scenes.json"),
            serde_json::to_vec(&[&before, &filtered, &restored, &later]).unwrap(),
        )
        .unwrap();
        eprintln!(
            "presentation scene evidence: {}; times {} / {} / {}",
            root.display(),
            before.time_ms,
            filtered.time_ms,
            restored.time_ms
        );
    }
    assert!(
        restored.frame_url == before.frame_url,
        "the same paused scene is restored"
    );
    assert_eq!(checkpoint(&p, &lease_id).await, baseline_checkpoint);
    assert_eq!(editor.get(doc.id.clone()).await.unwrap().document, doc);
    drop(renewal);
    p.stop(lease_id).await.unwrap();
    p.shutdown().await;
    editor.close().await.unwrap();
    server.abort();
    let _ = std::fs::remove_dir_all(root);
}

async fn checkpoint(p: &PreviewHandle, lease: &str) -> Value {
    let result = p
        .sessions()
        .action(
            lease,
            "editor-1",
            1,
            noplayout_core::hostbus::wire::Method::CustomAction,
            json!({"id":"v_noplayout_checkpoint", "payload":{}}),
        )
        .await
        .unwrap();
    assert!(result.ok(), "{result:?}");
    result.payload.expect("checkpoint payload")
}
pub(super) struct Renewal(tokio::task::JoinHandle<()>);
impl Drop for Renewal {
    fn drop(&mut self) {
        self.0.abort();
    }
}
pub(super) fn renew_visible(p: PreviewHandle, lease: String) -> Renewal {
    Renewal(tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            if p.renew(lease.clone()).await.is_err() {
                break;
            }
        }
    }))
}
pub(super) async fn next_frame(
    ws: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    request: &str,
) -> noplayout_core::designed::api::MonitorFrame {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            ws.send(Message::Text("next".into())).await.unwrap();
            let message = ws.next().await.unwrap().unwrap();
            let frame: noplayout_core::designed::api::MonitorFrame =
                serde_json::from_str(message.to_text().unwrap()).unwrap();
            if frame.request_id == request {
                return frame;
            }
        }
    })
    .await
    .expect("identified presentation paint")
}
