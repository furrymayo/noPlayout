//! Coded capture observes a fresh paint without seeking or changing the original graphic.
use super::*;
use noplayout_core::designed::api::{CaptureResult, PreviewSourceKind};
use tokio_tungstenite::connect_async;

async fn coded_asset(
    State(library): State<noplayout_core::library::Library>,
    Path((hash, key)): Path<(String, String)>,
) -> Response {
    match library.read_asset(&hash, &key) {
        Ok(bytes) => ([("content-type", "text/javascript")], bytes).into_response(),
        Err(_) => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: build web then renderer bundle first"]
async fn coded_capture_current_downloads_own_fresh_png_without_transport_or_library_mutation() {
    let root =
        std::env::temp_dir().join(format!("np-coded-capture-{}", noplayout_core::new_token()));
    let library = noplayout_core::library::Library::open(root.join("library")).unwrap();
    let source = root.join("source");
    std::fs::create_dir_all(&source).unwrap();
    let code = include_bytes!("coded-graphic.mjs");
    std::fs::write(source.join("graphic.mjs"), code).unwrap();
    std::fs::write(source.join("manifest.ograf.json"), serde_json::to_vec(&json!({
        "$schema":noplayout_core::library::MANIFEST_SCHEMA, "id":"coded-capture-cef",
        "name":"Coded", "main":"graphic.mjs", "supportsRealTime":true,
        "supportsNonRealTime":false, "stepCount":3,
        "schema":{"type":"object","properties":{"label":{"type":"string","default":"saved"}},"additionalProperties":false}
    })).unwrap()).unwrap();
    let version = library.import_folder(&source).unwrap();
    let graphic = library
        .graphic_id_of(&version.content_hash)
        .unwrap()
        .unwrap();
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let preview = PreviewHandle::start(
        PreviewConfig::new(
            repo().join("target/debug/noplayout-renderer.app/Contents/MacOS/noplayout-renderer"),
            root.join("cache"),
        )
        .with_port(port),
        Box::new(noplayout_core::editor::preview::SysinfoMeter::default()),
        Arc::new(OsPriority),
        HealthState::new(),
    );
    let state = Arc::new(noplayout_core::http::ApiState {
        preview: Some(preview.clone()),
        library: Some(library.clone()),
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
        .with_state(preview.clone())
        .merge(
            Router::new()
                .route("/library/{hash}/{*key}", get(coded_asset))
                .with_state(library.clone()),
        )
        .merge(routes);
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let raster = document().raster;
    let (status, start) = post(
        port,
        "/api/v1/editor/preview/leases",
        &json!({
            "sourceKind":"coded", "graphicId":graphic, "graphicVersion":version.content_hash,
            "documentRevision":1, "requestId":"start", "editSequence":1, "raster":raster
        }),
    )
    .await;
    assert_eq!(status, 200, "{start}");
    let lease = start["leaseId"].as_str().unwrap().to_owned();
    let renewal = presentation::renew_visible(preview.clone(), lease.clone());
    let path = format!("/api/v1/editor/preview/leases/{lease}");
    let (status, loaded) = post(
        port,
        &format!("{path}/load-coded"),
        &json!({
            "kind":"loadCoded", "leaseId":lease, "documentRevision":1, "requestId":"load",
            "editSequence":1, "graphicId":graphic, "graphicVersion":version.content_hash,
            "metadata":{"name":"Unsaved", "defaults":{"label":"unsaved"}}
        }),
    )
    .await;
    assert_eq!(status, 200, "{loaded}");
    let (mut frames, _) =
        connect_async(format!("ws://{}:{port}{path}/frames", Ipv4Addr::LOCALHOST))
            .await
            .unwrap();
    let loaded = presentation::next_frame(&mut frames, "load").await;
    let (status, playing) = post(
        port,
        &format!("{path}/play-coded"),
        &json!({
            "kind":"playCoded", "leaseId":lease, "documentRevision":1, "requestId":"in",
            "editSequence":1, "draftHash":loaded.draft_hash, "target":{"segment":"in"}
        }),
    )
    .await;
    assert_eq!(status, 200, "{playing}");
    let prior = presentation::next_frame(&mut frames, "in").await;
    let (status, result) = post(port, &format!("{path}/capture-current"), &json!({
        "kind":"captureCurrent", "leaseId":lease, "documentRevision":1,
        "requestId":"capture-coded", "editSequence":1, "draftHash":loaded.draft_hash, "format":"png"
    })).await;
    assert_eq!(status, 200, "{result}");
    let captured: CaptureResult = serde_json::from_value(result).unwrap();
    assert_eq!(captured.source_kind, PreviewSourceKind::Coded);
    assert_eq!(captured.segment_id, "in");
    assert_eq!(captured.request_id, "capture-coded");
    assert_eq!(captured.draft_hash, loaded.draft_hash);
    assert!(captured.frame_seq > prior.frame_seq);
    assert!(captured.time_ms.is_finite() && captured.time_ms >= 0.0);
    assert!(!captured.clean);
    let (status, headers, png) = capture::download(port, &captured.download_url).await;
    assert_eq!(status, 200);
    assert!(headers.contains("content-type: image/png"));
    assert_eq!(noplayout_core::editor::fonts::sha256(&png), captured.hash);
    assert_eq!(
        noplayout_core::editor::package::png_dimensions(&png),
        Some((raster.width, raster.height))
    );
    let state = serde_json::to_value(preview.state(lease.clone()).await.unwrap()).unwrap();
    assert_eq!(state["requestId"], "in");
    assert_eq!(state["draftHash"], captured.draft_hash);
    assert_eq!(state["segmentId"], "in");
    assert_eq!(
        library
            .read_asset(&version.content_hash, "graphic.mjs")
            .unwrap(),
        code
    );
    assert_eq!(library.graphic(graphic).unwrap().unwrap().versions.len(), 1);
    drop(renewal);
    preview.stop(lease).await.unwrap();
    preview.shutdown().await;
    server.abort();
    std::fs::remove_dir_all(root).unwrap();
}
