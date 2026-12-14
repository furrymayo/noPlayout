use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::{connect_async, tungstenite::Message};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: build web then renderer bundle first"]
async fn frozen_controls_complete_on_their_own_paint_and_invalid_inputs_preserve_the_draft() {
    let root = std::env::temp_dir().join(format!(
        "np-editor-controls-{}",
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
    let mut doc = document();
    doc.fields.push(noplayout_core::designed::Field::Number {
        id: "elapsed".into(),
        label: "Elapsed".into(),
        required: false,
        default: 0.0,
        min: Some(0.0),
        max: Some(1000.0),
    });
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
        panic!("starting")
    };
    let path = format!("/api/v1/editor/preview/leases/{lease_id}");
    let (status, load) = post(port, &format!("{path}/load"), &json!({"kind":"load", "leaseId":lease_id, "documentRevision":0, "requestId":"load", "editSequence":1, "document":doc})).await;
    assert_eq!(status, 200, "{load}");
    let (mut ws, _) = connect_async(format!("ws://127.0.0.1:{port}{path}/frames"))
        .await
        .unwrap();
    ws.send(Message::Text("next".into())).await.unwrap();
    tokio::time::timeout(Duration::from_secs(15), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let base = json!({"leaseId":lease_id, "documentRevision":0, "requestId":"control", "editSequence":1, "draftHash":load["draftHash"]});
    for (route, kind, extra) in [
        ("seek", "seek", json!({"segmentId":"in", "timeMs":250.0})),
        ("loop", "loop", json!({"enabled":true})),
        ("data", "setData", json!({"data":{"elapsed":125.0}})),
        ("play", "play", json!({"segmentId":"in"})),
        ("pause", "pause", json!({})),
    ] {
        p.renew(lease_id.clone()).await.unwrap();
        let mut body = base.clone();
        body["kind"] = json!(kind);
        body["requestId"] = json!(route);
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let (status, result) = post(port, &format!("{path}/{route}"), &body).await;
        assert_eq!(status, 200, "{route}: {result}");
        assert_eq!(result["state"], "running");
        assert_eq!(result["requestId"], route);
        assert_eq!(result["draftHash"], load["draftHash"]);
        if route == "seek" {
            assert_eq!(result["timeMs"], 250.0);
            assert_eq!(result["paused"], true);
        }
        if route == "loop" {
            assert_eq!(result["loop"], true);
        }
        if route == "pause" {
            assert_eq!(result["paused"], true);
        }
    }
    for (route, body, expected) in [
        (
            "seek",
            json!({"kind":"seek", "segmentId":"missing", "timeMs":0}),
            422,
        ),
        ("data", json!({"kind":"setData", "data":{"unknown":1}}), 422),
        (
            "data",
            json!({"kind":"setData", "data":{"elapsed":"wrong"}}),
            422,
        ),
        (
            "pause",
            json!({"kind":"pause", "draftHash":"0".repeat(64)}),
            409,
        ),
        ("pause", json!({"kind":"pause", "editSequence":0}), 409),
        ("pause", json!({"kind":"play", "segmentId":"in"}), 422),
    ] {
        let mut request = base.clone();
        request
            .as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        assert_eq!(
            post(port, &format!("{path}/{route}"), &request).await.0,
            expected
        );
    }
    let saved = editor.get(doc.id.clone()).await.unwrap();
    assert_eq!(saved.revision, 0);
    assert_eq!(saved.document, doc);
    let state = p.state(lease_id.clone()).await.unwrap();
    assert!(matches!(state, PreviewStatus::Running { paused: true, .. }));
    p.stop(lease_id).await.unwrap();
    p.shutdown().await;
    editor.close().await.unwrap();
    server.abort();
    let _ = std::fs::remove_dir_all(root);
}
