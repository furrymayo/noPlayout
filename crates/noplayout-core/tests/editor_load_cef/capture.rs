//! Real capture-backed publication and the frozen public PNG transport.
use super::*;
use noplayout_core::editor::{
    EditorHandle,
    save::{ProductionThumbnailer, Saver},
};
use noplayout_core::settings::fs::RealFs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::connect_async;

struct CaptureMeter(noplayout_core::editor::preview::SysinfoMeter);
impl noplayout_core::editor::preview::Meter for CaptureMeter {
    fn sample(&mut self, pid: u32) -> Option<noplayout_core::editor::preview::Sample> {
        let began = std::time::Instant::now();
        let sample = self.0.sample(pid);
        eprintln!("CAPTURE_METER sample_us={}", began.elapsed().as_micros());
        sample
    }
}

async fn post(port: u16, path: &str, body: &Value) -> (u16, Value) {
    eprintln!("CAPTURE_STEP begin {} {}", body["kind"], body["requestId"]);
    let result = super::post(port, path, body).await;
    eprintln!(
        "CAPTURE_STEP end {} {} status={}",
        body["kind"], body["requestId"], result.0
    );
    result
}

async fn request(
    port: u16,
    method: &str,
    path: &str,
    body: Value,
    revision: Option<u64>,
) -> (u16, Value) {
    eprintln!("CAPTURE_STEP begin Save base={revision:?}");
    let mut s = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let body = serde_json::to_vec(&body).unwrap();
    let extra = revision
        .map(|r| format!("If-Match: \"{r}\"\r\n"))
        .unwrap_or_default();
    s.write_all(format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",body.len()).as_bytes()).await.unwrap();
    s.write_all(&body).await.unwrap();
    let mut bytes = Vec::new();
    s.read_to_end(&mut bytes).await.unwrap();
    let at = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let status = std::str::from_utf8(&bytes[..at])
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    eprintln!("CAPTURE_STEP end Save status={status}");
    (status, serde_json::from_slice(&bytes[at + 4..]).unwrap())
}

pub(super) async fn download(port: u16, path: &str) -> (u16, String, Vec<u8>) {
    let mut stream = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    stream
        .write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let split = bytes
        .windows(4)
        .position(|part| part == b"\r\n\r\n")
        .unwrap();
    let headers = String::from_utf8(bytes[..split].to_vec()).unwrap();
    let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    (
        status,
        headers.to_ascii_lowercase(),
        bytes[split + 4..].to_vec(),
    )
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: web build and renderer bundle first"]
async fn real_save_captures_terminal_default_png_and_public_captures_restore_paused_transport() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            "noplayout_core::editor::preview=warn,noplayout_core::editor::preview::capture=debug",
        )
        .with_ansi(false)
        .with_test_writer()
        .try_init();
    let root = std::env::temp_dir().join(format!(
        "np-editor-public-capture-{}",
        noplayout_core::new_token()
    ));
    let editor = EditorHandle::open(root.join("editor"), Arc::new(RealFs))
        .await
        .unwrap();
    let library = noplayout_core::library::Library::open(root.join("library")).unwrap();
    let mut candidate = serde_json::to_value(document()).unwrap();
    candidate["fields"] = json!([{"kind":"number","id":"elapsed","label":"Width","required":true,"default":1200,"min":0,"max":1920}]);
    candidate["elements"][1]["bindings"] = json!({"width":{"fieldId":"elapsed"}});
    let doc: Document = serde_json::from_value(candidate).unwrap();
    doc.validate().unwrap();
    editor.create(doc.clone()).await.unwrap();
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let health = HealthState::new();
    let p = PreviewHandle::start(
        PreviewConfig::new(
            repo().join("target/debug/noplayout-renderer.app/Contents/MacOS/noplayout-renderer"),
            root.join("cache"),
        )
        .with_port(port),
        Box::new(CaptureMeter(Default::default())),
        Arc::new(OsPriority),
        health.clone(),
    );
    let runtime = RuntimeArtifact::embedded();
    let saver = Arc::new(Saver::new(
        editor.clone(),
        library.clone(),
        root.join("editor/staging"),
        runtime.clone(),
        Arc::new(ProductionThumbnailer::new(
            Some(p.clone()),
            root.join("editor"),
            runtime,
        )),
        Arc::new(std::sync::OnceLock::new()),
    ));
    let state = Arc::new(noplayout_core::http::ApiState {
        preview: Some(p.clone()),
        editor: Some(editor.clone()),
        saver: Some(saver),
        library: Some(library.clone()),
        data: Some(root.clone()),
        ..Default::default()
    });
    let (routes, _) = noplayout_core::http::editor::preview_router(true)
        .merge(noplayout_core::http::editor::save_router(true))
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
    let (status, saved) = request(
        port,
        "PUT",
        &format!("/api/v1/editor/documents/{}", doc.id),
        serde_json::to_value(&doc).unwrap(),
        Some(0),
    )
    .await;
    assert_eq!(
        status,
        200,
        "{saved}; editor health {:?}",
        health.snapshot().editor
    );
    assert_eq!(saved["revision"], 1);
    let publication = editor.publications().await.unwrap().pop().unwrap();
    let thumbnail = library
        .read_asset(&publication.package_hash, "thumbnail.png")
        .unwrap();
    assert_eq!(
        noplayout_core::editor::package::png_dimensions(&thumbnail),
        Some((doc.raster.width, doc.raster.height))
    );
    let raster = doc.raster.clone();
    let (_,start)=post(port,"/api/v1/editor/preview/leases",&json!({"sourceKind":"designed","documentId":doc.id,"documentRevision":1,"requestId":"start","editSequence":1,"raster":raster})).await;
    let lease = start["leaseId"].as_str().unwrap().to_owned();
    let renewal = super::presentation::renew_visible(p.clone(), lease.clone());
    let path = format!("/api/v1/editor/preview/leases/{lease}");
    assert_eq!(post(port,&format!("{path}/load"),&json!({"kind":"load","leaseId":lease,"documentRevision":1,"requestId":"load","editSequence":1,"document":doc})).await.0,200);
    let (mut ws, _) = connect_async(format!("ws://localhost:{port}{path}/frames"))
        .await
        .unwrap();
    let frame = super::presentation::next_frame(&mut ws, "load").await;
    let base = json!({"leaseId":lease,"documentRevision":1,"requestId":"seek","editSequence":1,"draftHash":frame.draft_hash});
    let mut looping = base.clone();
    looping["kind"] = json!("loop");
    looping["requestId"] = json!("loop");
    looping["enabled"] = json!(true);
    assert_eq!(post(port, &format!("{path}/loop"), &looping).await.0, 200);
    let mut seek = base.clone();
    seek["kind"] = json!("seek");
    seek["segmentId"] = json!("in");
    seek["timeMs"] = json!(250.0);
    assert_eq!(post(port, &format!("{path}/seek"), &seek).await.0, 200);
    let prior = super::presentation::next_frame(&mut ws, "seek").await;
    let mut hide = base.clone();
    hide["kind"] = json!("setPresentation");
    hide["requestId"] = json!("hide");
    hide["hiddenElementIds"] = json!(["bar"]);
    assert_eq!(
        post(port, &format!("{path}/presentation"), &hide).await.0,
        200
    );
    let hidden = super::presentation::next_frame(&mut ws, "hide").await;
    let mut capture = base.clone();
    capture["kind"] = json!("capture");
    capture["requestId"] = json!("capture");
    capture["format"] = json!("png");
    capture["clean"] = json!(true);
    capture["segmentId"] = json!("in");
    capture["timeMs"] = json!(doc.segments[0].duration_ms);
    let (status, result) = post(port, &format!("{path}/capture"), &capture).await;
    assert_eq!(status, 200, "{result}");
    let captured: noplayout_core::designed::api::CaptureResult =
        serde_json::from_value(result).unwrap();

    assert_eq!(captured.draft_hash, frame.draft_hash);
    assert_eq!(captured.time_ms, doc.segments[0].duration_ms);
    assert!(captured.clean);
    let bytes = p.capture_asset(captured.capture_id.clone()).await.unwrap();
    assert_eq!(captured.hash, noplayout_core::editor::fonts::sha256(&bytes));
    let (status, headers, downloaded) = download(port, &captured.download_url).await;
    assert_eq!(status, 200);
    assert!(headers.contains("content-type: image/png"));
    assert!(headers.contains("cache-control: private, no-store"));
    assert_eq!(downloaded, bytes.as_ref());
    assert_eq!(
        download(port, "/api/v1/editor/captures/not-a-capture")
            .await
            .0,
        404
    );
    assert_eq!(
        bytes.as_ref(),
        thumbnail.as_slice(),
        "fresh terminal capture and real Save thumbnail agree losslessly"
    );
    let restored = p.state(lease.clone()).await.unwrap();
    assert!(
        matches!(
            restored,
            PreviewStatus::Running {
                time_ms: 250.0,
                paused: true,
                ..
            }
        ),
        "{restored:?}"
    );
    let restored = super::presentation::next_frame(&mut ws, "hide").await;
    assert_eq!(
        restored.frame_url, hidden.frame_url,
        "the private eye filter is restored too"
    );
    let mut current = base.clone();
    current["kind"] = json!("captureCurrent");
    current["requestId"] = json!("current");
    current["format"] = json!("png");
    let (status, result) = post(port, &format!("{path}/capture-current"), &current).await;
    assert_eq!(status, 200, "{result}");
    let current: noplayout_core::designed::api::CaptureResult =
        serde_json::from_value(result).unwrap();
    assert_eq!(current.time_ms, 250.0);
    assert!(!current.clean);
    assert!(current.frame_seq > captured.frame_seq);
    assert!(matches!(
        p.state(lease.clone()).await.unwrap(),
        PreviewStatus::Running {
            time_ms: 250.0,
            paused: true,
            ..
        }
    ));
    assert_eq!(
        super::presentation::next_frame(&mut ws, "hide")
            .await
            .frame_url,
        hidden.frame_url,
        "capture-current does not change the private eye filter"
    );
    let (status, _, current_png) = download(port, &current.download_url).await;
    assert_eq!(status, 200);
    assert_ne!(
        current_png, downloaded,
        "capture-current keeps the private hidden elements, unlike a clean capture"
    );
    hide["requestId"] = json!("show-before-data");
    hide["hiddenElementIds"] = json!([]);
    assert_eq!(
        post(port, &format!("{path}/presentation"), &hide).await.0,
        200
    );
    assert_eq!(
        super::presentation::next_frame(&mut ws, "show-before-data")
            .await
            .frame_url,
        prior.frame_url
    );
    let mut data = base.clone();
    data["kind"] = json!("setData");
    data["requestId"] = json!("data");
    data["data"] = json!({"elapsed":600});
    assert_eq!(post(port, &format!("{path}/data"), &data).await.0, 200);
    let with_data = super::presentation::next_frame(&mut ws, "data").await;
    assert_ne!(
        with_data.frame_url, prior.frame_url,
        "the preview data visibly changes width"
    );
    hide["requestId"] = json!("hide");
    hide["hiddenElementIds"] = json!(["bar"]);
    assert_eq!(
        post(port, &format!("{path}/presentation"), &hide).await.0,
        200
    );
    super::presentation::next_frame(&mut ws, "hide").await;
    // Save with an existing paused preview must restore the original inventory and eye filter,
    // not leave the default-data thumbnail's temporary generation visible.
    let (status, second_save) = request(
        port,
        "PUT",
        &format!("/api/v1/editor/documents/{}", doc.id),
        serde_json::to_value(&doc).unwrap(),
        Some(1),
    )
    .await;
    assert_eq!(status, 200, "{second_save}");
    assert_eq!(second_save["revision"], 2);
    let second_publication = editor.publications().await.unwrap().pop().unwrap();
    assert_eq!(
        library
            .read_asset(&second_publication.package_hash, "thumbnail.png")
            .unwrap(),
        thumbnail,
        "Save uses defaults, not the preview's data override"
    );
    let restored = p.state(lease.clone()).await.unwrap();
    assert!(
        matches!(
            restored,
            PreviewStatus::Running {
                time_ms: 250.0,
                paused: true,
                ..
            }
        ),
        "{restored:?}"
    );
    assert_eq!(
        super::presentation::next_frame(&mut ws, "hide")
            .await
            .frame_url,
        hidden.frame_url
    );
    let mut bad = capture.clone();
    bad["draftHash"] = json!("0".repeat(64));
    assert_eq!(post(port, &format!("{path}/capture"), &bad).await.0, 409);
    hide["requestId"] = json!("show");
    hide["hiddenElementIds"] = json!([]);
    assert_eq!(
        post(port, &format!("{path}/presentation"), &hide).await.0,
        200
    );
    assert_eq!(
        super::presentation::next_frame(&mut ws, "show")
            .await
            .frame_url,
        with_data.frame_url
    );
    seek["requestId"] = json!("zero");
    seek["timeMs"] = json!(0.0);
    assert_eq!(post(port, &format!("{path}/seek"), &seek).await.0, 200);
    capture["requestId"] = json!("capture-zero");
    let (status, result) = post(port, &format!("{path}/capture"), &capture).await;
    assert_eq!(status, 200, "{result}");
    let restored = p.state(lease.clone()).await.unwrap();
    assert!(
        matches!(
            restored,
            PreviewStatus::Running {
                time_ms: 0.0,
                paused: true,
                ..
            }
        ),
        "{restored:?}"
    );
    drop(renewal);
    p.stop(lease).await.unwrap();
    p.shutdown().await;
    // A real prior thumbnail exists, but losing the renderer still refuses publication.
    // This must not turn into stale-thumbnail reuse when an earlier Save succeeded.
    let library_count = library.graphics().unwrap().len();
    let (status, refused) = request(
        port,
        "PUT",
        &format!("/api/v1/editor/documents/{}", doc.id),
        serde_json::to_value(&doc).unwrap(),
        Some(2),
    )
    .await;
    assert_eq!(status, 422, "{refused}");
    assert_eq!(refused["kind"], "rejected");
    assert_eq!(refused["checklist"]["thumbnailRendered"], "fail");
    assert_eq!(editor.get(doc.id).await.unwrap().revision, 2);
    assert_eq!(library.graphics().unwrap().len(), library_count);
    assert_eq!(
        editor
            .publications()
            .await
            .unwrap()
            .pop()
            .unwrap()
            .package_hash,
        second_publication.package_hash
    );
    editor.close().await.unwrap();
    server.abort();
    std::fs::remove_dir_all(root).unwrap();
}
