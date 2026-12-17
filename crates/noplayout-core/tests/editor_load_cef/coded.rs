use super::presentation::next_frame;
use super::*;
use tokio_tungstenite::connect_async;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: build web then renderer bundle first"]
async fn coded_routes_load_unsaved_defaults_play_steps_and_out_with_identified_pixels() {
    let root =
        std::env::temp_dir().join(format!("np-editor-coded-{}", noplayout_core::new_token()));
    let lib = noplayout_core::library::Library::open(root.join("library")).unwrap();
    let source = root.join("source");
    std::fs::create_dir_all(&source).unwrap();
    let code = include_bytes!("coded-graphic.mjs");
    std::fs::write(source.join("graphic.mjs"), code).unwrap();
    std::fs::write(source.join("manifest.ograf.json"), serde_json::to_vec(&json!({"$schema":noplayout_core::library::MANIFEST_SCHEMA,"id":"coded-preview-cef","name":"Coded","main":"graphic.mjs","supportsRealTime":true,"supportsNonRealTime":false,"stepCount":3,"schema":{"type":"object","properties":{"label":{"type":"string","default":"saved"}},"additionalProperties":false}})).unwrap()).unwrap();
    let version = lib.import_folder(&source).unwrap();
    let graphic = lib
        .graphic_id_of(&version.content_hash)
        .unwrap()
        .unwrap()
        .to_string();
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
    let state = Arc::new(noplayout_core::http::ApiState {
        preview: Some(p.clone()),
        library: Some(lib.clone()),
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
        .merge(
            Router::new()
                .route("/library/{hash}/{*key}", get(library_asset))
                .with_state(lib.clone()),
        )
        .merge(routes);
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    let raster = document().raster;
    let (status, start) = post(port, "/api/v1/editor/preview/leases", &json!({"sourceKind":"coded", "graphicId":graphic,"graphicVersion":version.content_hash,"documentRevision":1,"requestId":"start","editSequence":1,"raster":raster})).await;
    assert_eq!(status, 200, "{start}");
    let lease = start["leaseId"].as_str().unwrap().to_owned();
    let renewal = super::presentation::renew_visible(p.clone(), lease.clone());
    let path = format!("/api/v1/editor/preview/leases/{lease}");
    let base = json!({"kind":"loadCoded","leaseId":lease,"documentRevision":1,"requestId":"load","editSequence":1,"graphicId":graphic,"graphicVersion":version.content_hash,"metadata":{"name":"Unsaved","defaults":{"label":"unsaved"}}});
    assert_eq!(
        post(port, &format!("{path}/load-coded"), &base).await.0,
        200
    );
    let (mut ws, _) = connect_async(format!("ws://localhost:{port}{path}/frames"))
        .await
        .unwrap();
    let loaded = next_frame(&mut ws, "load").await;
    assert_eq!(
        loaded.source_kind,
        noplayout_core::designed::api::PreviewSourceKind::Coded
    );
    assert_eq!(loaded.segment_id, "loaded");
    let observed = p
        .sessions()
        .action(
            &lease,
            "editor-coded-1",
            1,
            noplayout_core::hostbus::wire::Method::CustomAction,
            json!({"id":"probe"}),
        )
        .await
        .unwrap();
    assert_eq!(observed.payload.unwrap()["label"], "unsaved");
    let command = json!({"kind":"playCoded","leaseId":lease,"documentRevision":1,"requestId":"in","editSequence":1,"draftHash":loaded.draft_hash,"target":{"segment":"in"}});
    let state_before = p.state(lease.clone()).await.unwrap();
    for (change, expected) in [
        (json!({"draftHash":"0".repeat(64)}), 409),
        (json!({"documentRevision":2}), 409),
        (json!({"editSequence":0}), 409),
        (json!({"leaseId":"other"}), 422),
        (json!({"target":{"segment":"step","step":3}}), 422),
        (json!({"kind":"pause"}), 422),
    ] {
        let mut bad = command.clone();
        bad.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        assert_eq!(
            post(port, &format!("{path}/play-coded"), &bad).await.0,
            expected
        );
        // Host-control elapsed time keeps moving; identity and command sequence do not.
        let state = serde_json::to_value(p.state(lease.clone()).await.unwrap()).unwrap();
        let before = serde_json::to_value(&state_before).unwrap();
        assert_eq!(state["requestId"], before["requestId"]);
        assert_eq!(state["draftHash"], before["draftHash"]);
    }
    let mut previous = loaded.frame_url;
    for (target, request, label) in [
        (json!({"segment":"in"}), "in", "in"),
        (json!({"segment":"step","step":2}), "step", "step:2"),
        (json!({"segment":"out"}), "out", "out"),
    ] {
        p.renew(lease.clone()).await.unwrap();
        let mut action = command.clone();
        action["target"] = target;
        action["requestId"] = json!(request);
        let (status, response) = post(port, &format!("{path}/play-coded"), &action).await;
        assert_eq!(status, 200, "{response}");
        assert_eq!(response["state"], "running");
        let frame = next_frame(&mut ws, request).await;
        assert_eq!(frame.segment_id, label);
        assert!(frame.time_ms.is_finite() && frame.time_ms >= 0.0);
        assert_ne!(frame.frame_url, previous);
        previous = frame.frame_url;
    }
    for kind in ["pause", "loop", "seek", "play", "data", "presentation"] {
        let body = match kind {
            "loop" => json!({"enabled":true}),
            "seek" => json!({"segmentId":"in","timeMs":0.0}),
            "play" => json!({"segmentId":"in"}),
            "data" => json!({"data":{}}),
            "presentation" => json!({"hiddenElementIds":[]}),
            _ => json!({}),
        };
        let mut bad = command.clone();
        bad.as_object_mut().unwrap().remove("target");
        bad["kind"] = json!(match kind {
            "data" => "setData",
            "presentation" => "setPresentation",
            _ => kind,
        });
        bad.as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        assert_eq!(post(port, &format!("{path}/{kind}"), &bad).await.0, 422);
    }
    assert_eq!(
        lib.read_asset(&version.content_hash, "graphic.mjs")
            .unwrap(),
        code
    );
    assert_eq!(
        lib.graphic(uuid::Uuid::parse_str(&graphic).unwrap())
            .unwrap()
            .unwrap()
            .versions
            .len(),
        1
    );
    let mut bad = base.clone();
    bad["editSequence"] = json!(2);
    bad["metadata"]["defaults"]["label"] = json!(123);
    assert_eq!(post(port, &format!("{path}/load-coded"), &bad).await.0, 422);
    drop(renewal);
    p.stop(lease).await.unwrap();
    p.shutdown().await;
    server.abort();
    std::fs::remove_dir_all(root).unwrap();
}
async fn library_asset(
    State(lib): State<noplayout_core::library::Library>,
    Path((hash, key)): Path<(String, String)>,
) -> Response {
    match lib.read_asset(&hash, &key) {
        Ok(bytes) => ([("content-type", "text/javascript")], bytes).into_response(),
        Err(_) => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}
