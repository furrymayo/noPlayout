//! Exercise the editor route factory over a real TCP server. It is deliberately not yet
//! mounted by engine startup; that requires the single shared editor handle integration.
use noplayout_core::{designed::api::DocumentResource, editor::EditorHandle, settings::fs::RealFs};
use serde_json::{Value, json};
use std::{net::Ipv4Addr, path::PathBuf, sync::Arc};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
struct Rig {
    root: PathBuf,
    handle: EditorHandle,
    port: u16,
    stop: tokio::sync::oneshot::Sender<()>,
}
impl Rig {
    async fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("noplayout-editor-http-{}", uuid::Uuid::now_v7()));
        let handle = EditorHandle::open(root.clone(), Arc::new(RealFs))
            .await
            .unwrap();
        let (router, doc) = noplayout_core::http::editor::router(handle.clone()).split_for_parts();
        let doc = serde_json::to_value(doc).unwrap();
        let router = router.route(
            "/api/openapi.json",
            axum::routing::get(move || async { axum::Json(doc) }),
        );
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let (stop, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await
                .unwrap();
        });
        Self {
            root,
            handle,
            port,
            stop,
        }
    }
    async fn request(
        &self,
        method: &str,
        path: &str,
        headers: &str,
        body: &[u8],
    ) -> (u16, String, Value) {
        let (status, headers, bytes) = self.request_raw(method, path, headers, body).await;
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, headers, value)
    }
    async fn request_raw(
        &self,
        method: &str,
        path: &str,
        headers: &str,
        body: &[u8],
    ) -> (u16, String, Vec<u8>) {
        let mut stream = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, self.port))
            .await
            .unwrap();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n",
            body.len()
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        stream.write_all(body).await.unwrap();
        let mut bytes = Vec::new();
        tokio::time::timeout(
            std::time::Duration::from_secs(10),
            stream.read_to_end(&mut bytes),
        )
        .await
        .unwrap()
        .unwrap();
        let split = bytes.windows(4).position(|s| s == b"\r\n\r\n").unwrap();
        let headers = String::from_utf8(bytes[..split].to_vec()).unwrap();
        let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
        (
            status,
            headers.to_ascii_lowercase(),
            bytes[split + 4..].to_vec(),
        )
    }
    async fn create(&self) -> DocumentResource {
        let doc: Value = serde_json::from_slice(include_bytes!(
            "../../../fixtures/designed/contract-example/document.json"
        ))
        .unwrap();
        let (code, headers, body) = self
            .request(
                "POST",
                "/api/v1/editor/documents",
                "content-type: application/json\r\n",
                &serde_json::to_vec(&json!({"document": doc})).unwrap(),
            )
            .await;
        assert_eq!(code, 201, "{body}");
        assert!(headers.contains("etag: \"0\""));
        serde_json::from_value(body).unwrap()
    }
    async fn finish(self) {
        let _ = self.stop.send(());
        self.handle.close().await.unwrap();
        std::fs::remove_dir_all(self.root).unwrap();
    }
}
#[tokio::test]
async fn create_get_duplicate_delete_and_preconditions_use_frozen_routes() {
    let rig = Rig::new().await;
    let source = rig.create().await;
    let path = format!("/api/v1/editor/documents/{}", source.id);
    let (status, headers, value) = rig.request("GET", &path, "", b"").await;
    assert_eq!(status, 200);
    assert!(headers.contains("etag: \"0\""));
    assert_eq!(
        serde_json::from_value::<DocumentResource>(value).unwrap(),
        source
    );
    let duplicate = format!("{path}/duplicate");
    let body = br#"{"name":"Copy"}"#;
    for (header, expected) in [
        ("", 428),
        ("if-match: \"1\"\r\n", 409),
        ("if-match: W/\"0\"\r\n", 422),
        ("if-match: *\r\n", 422),
    ] {
        let (status, headers, value) = rig.request("POST", &duplicate, header, body).await;
        assert_eq!(status, expected, "{value}");
        assert!(headers.contains("application/problem+json"));
        if status == 409 {
            assert_eq!(value["currentRevision"], 0);
        }
    }
    let (status, _, value) = rig
        .request("POST", &duplicate, "if-match: \"0\"\r\n", body)
        .await;
    assert_eq!(status, 201);
    assert_ne!(value["id"], source.id);
    assert_eq!(
        rig.request("DELETE", &path, "if-match: \"0\"\r\n", b"")
            .await
            .0,
        200
    );
    assert_eq!(rig.request("GET", &path, "", b"").await.0, 404);
    rig.finish().await;
}
#[tokio::test]
async fn invalid_unknown_and_oversized_bodies_never_create_documents() {
    let rig = Rig::new().await;
    for bytes in [
        b"{broken".to_vec(),
        br#"{"document":{},"extra":true}"#.to_vec(),
    ] {
        let (status, _, value) = rig
            .request("POST", "/api/v1/editor/documents", "", &bytes)
            .await;
        assert_eq!(status, 422, "{value}");
    }
    let oversized = vec![b' '; noplayout_core::http::editor::BODY_LIMIT + 1];
    assert_eq!(
        rig.request("POST", "/api/v1/editor/documents", "", &oversized)
            .await
            .0,
        413
    );
    assert_eq!(
        rig.request("GET", "/api/v1/editor/documents", "", b"")
            .await
            .2,
        json!([])
    );
    rig.finish().await;
}
#[tokio::test]
async fn openapi_advertises_only_implemented_operations_not_save_or_preview() {
    let rig = Rig::new().await;
    let paths = rig.request("GET", "/api/openapi.json", "", b"").await.2["paths"].clone();
    assert!(paths["/api/v1/editor/documents"]["post"].is_object());
    assert!(paths["/api/v1/editor/documents/{id}"]["get"].is_object());
    assert!(paths["/api/v1/editor/documents/{id}"]["delete"].is_object());
    assert!(paths["/api/v1/editor/documents/{id}"]["put"].is_null());
    assert!(paths["/api/v1/editor/preview/leases"].is_null());
    rig.finish().await;
}

/// The Save route on the frozen `documentSave` entry (ADR 0146 §3, ADR 0159), mounted with a
/// Saver whose capture is the production default without an editor renderer: preconditions
/// and conflicts first, then a plain fail-closed refusal with the checklist and Issues, and
/// nothing committed. The publishing path itself is covered by `editor::save::tests`.
#[tokio::test]
async fn save_route_checks_preconditions_then_refuses_plainly_without_a_renderer() {
    use noplayout_core::editor::runtime::RuntimeArtifact;
    use noplayout_core::editor::save::{NoThumbnailer, Saver};
    use noplayout_core::http::ApiState;
    let root = std::env::temp_dir().join(format!("noplayout-editor-save-{}", uuid::Uuid::now_v7()));
    let handle = EditorHandle::open(root.join("editor"), Arc::new(RealFs))
        .await
        .unwrap();
    let library = noplayout_core::library::Library::open(root.join("library")).unwrap();
    let playout = Arc::new(std::sync::OnceLock::new());
    let saver = Saver::new(
        handle.clone(),
        library.clone(),
        root.join("staging"),
        RuntimeArtifact::from_code(
            "function createDesignedRuntime(doc, injection) { return {}; }\nexport { createDesignedRuntime };\n",
        ),
        Arc::new(NoThumbnailer),
        playout.clone(),
    );
    let state = Arc::new(ApiState {
        library: Some(library.clone()),
        playout,
        editor: Some(handle.clone()),
        saver: Some(Arc::new(saver)),
        ..ApiState::default()
    });
    let (router, doc) = noplayout_core::http::editor::router(handle.clone())
        .merge(noplayout_core::http::editor::save_router(true).with_state(state))
        .split_for_parts();
    let doc = serde_json::to_value(doc).unwrap();
    let router = router.route(
        "/api/openapi.json",
        axum::routing::get(move || async { axum::Json(doc) }),
    );
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let (stop, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await
            .unwrap();
    });
    let rig = Rig {
        root: root.clone(),
        handle,
        port,
        stop,
    };
    let source = rig.create().await;
    let path = format!("/api/v1/editor/documents/{}", source.id);
    let body = serde_json::to_vec(&source.document).unwrap();
    let paths = rig.request("GET", "/api/openapi.json", "", b"").await.2["paths"].clone();
    assert!(paths["/api/v1/editor/documents/{id}"]["put"].is_object());
    for (header, expected) in [("", 428), ("if-match: \"1\"\r\n", 409)] {
        let (status, headers, value) = rig
            .request(
                "PUT",
                &path,
                &format!("content-type: application/json\r\n{header}"),
                &body,
            )
            .await;
        assert_eq!(status, expected, "{value}");
        assert!(headers.contains("application/problem+json"));
    }
    let (status, headers, value) = rig
        .request(
            "PUT",
            &path,
            "content-type: application/json\r\nif-match: \"0\"\r\n",
            &body,
        )
        .await;
    assert_eq!(status, 422, "{value}");
    assert!(headers.contains("application/problem+json"));
    assert_eq!(value["kind"], "rejected");
    assert_eq!(value["checklist"]["thumbnailRendered"], "fail");
    assert_eq!(value["issues"][0]["reasonCode"], "thumbnailUnavailable");
    assert_eq!(value["issues"][0]["where"], "Package");
    // Nothing moved: still the private revision-0 draft, no library version.
    let (status, headers, _) = rig.request("GET", &path, "", b"").await;
    assert_eq!(status, 200);
    assert!(headers.contains("etag: \"0\""));
    assert!(library.graphics().unwrap().is_empty());
    // A candidate whose id is not the path's is invalid, not a conflict.
    let mut other = source.document.clone();
    other.id = "someone-else".into();
    let (status, _, value) = rig
        .request(
            "PUT",
            &path,
            "content-type: application/json\r\nif-match: \"0\"\r\n",
            &serde_json::to_vec(&other).unwrap(),
        )
        .await;
    assert_eq!(status, 422, "{value}");
    assert_eq!(value["kind"], "invalid");
    rig.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn production_save_missing_renderer_returns_422_without_publication() {
    use noplayout_core::editor::{
        preview::{OsPriority, PreviewConfig, PreviewHandle, SysinfoMeter},
        runtime::RuntimeArtifact,
        save::{ProductionThumbnailer, Saver},
    };
    let root =
        std::env::temp_dir().join(format!("np-save-renderer-missing-{}", uuid::Uuid::now_v7()));
    let handle = EditorHandle::open(root.join("editor"), Arc::new(RealFs))
        .await
        .unwrap();
    let library = noplayout_core::library::Library::open(root.join("library")).unwrap();
    let preview = PreviewHandle::start(
        PreviewConfig::new(root.join("missing-renderer"), root.join("cache")),
        Box::new(SysinfoMeter::default()),
        Arc::new(OsPriority),
        noplayout_core::health::HealthState::new(),
    );
    let runtime = RuntimeArtifact::from_code(
        "function createDesignedRuntime(doc, injection) { return {}; }\nexport { createDesignedRuntime };\n",
    );
    let saver = Saver::new(
        handle.clone(),
        library.clone(),
        root.join("staging"),
        runtime.clone(),
        Arc::new(ProductionThumbnailer::new(
            Some(preview.clone()),
            root.join("editor"),
            runtime,
        )),
        Arc::new(std::sync::OnceLock::new()),
    );
    let state = Arc::new(noplayout_core::http::ApiState {
        library: Some(library.clone()),
        editor: Some(handle.clone()),
        preview: Some(preview.clone()),
        saver: Some(Arc::new(saver)),
        ..Default::default()
    });
    let (router, _) = noplayout_core::http::editor::router(handle.clone())
        .merge(noplayout_core::http::editor::save_router(true).with_state(state))
        .split_for_parts();
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let (stop, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await
            .unwrap();
    });
    let rig = Rig {
        root: root.clone(),
        handle,
        port,
        stop,
    };
    // An asset-free shape document reaches renderer launch, not a missing-asset refusal.
    let mut candidate: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/designed/contract-example/document.json"
    ))
    .unwrap();
    candidate["elements"].as_array_mut().unwrap().truncate(2);
    candidate["elements"][1]["bindings"] = json!({});
    for field in ["fields", "fonts", "actions", "updateTransitions"] {
        candidate[field] = json!([]);
    }
    candidate["assets"] = json!({});
    candidate.as_object_mut().unwrap().remove("editor");
    for segment in candidate["segments"].as_array_mut().unwrap() {
        segment["tracks"]
            .as_array_mut()
            .unwrap()
            .retain(|track| track["elementId"] == "root" || track["elementId"] == "bar");
    }
    let candidate: noplayout_core::designed::Document = serde_json::from_value(candidate).unwrap();
    candidate.validate().unwrap();
    rig.handle.create(candidate.clone()).await.unwrap();
    let path = format!("/api/v1/editor/documents/{}", candidate.id);
    let (status, headers, problem) = rig
        .request(
            "PUT",
            &path,
            "content-type: application/json\r\nif-match: \"0\"\r\n",
            &serde_json::to_vec(&candidate).unwrap(),
        )
        .await;
    assert_eq!(status, 422, "{problem}");
    assert!(headers.contains("application/problem+json"));
    assert_eq!(problem["kind"], "rejected");
    assert_eq!(problem["checklist"]["thumbnailRendered"], "fail");
    assert_eq!(problem["issues"][0]["reasonCode"], "thumbnailUnavailable");
    assert_eq!(
        problem["issues"][0]["technical"],
        "editor renderer could not complete a clean capture"
    );
    assert_eq!(rig.handle.get(candidate.id).await.unwrap().revision, 0);
    assert!(rig.handle.publications().await.unwrap().is_empty());
    assert!(library.graphics().unwrap().is_empty());
    preview.shutdown().await;
    rig.finish().await;
}

/// The preview lease routes on the frozen `previewStart`/`previewState`/`previewRenew`/
/// `previewStop` entries (ADR 0145 §2, §12). The "renderer" here never says hello (a sleeping
/// script), so a lease starts, is held (a second Start is a 409), then ends `failed` with the
/// plain wording when the hello bound passes; a stale body cannot drive another lease; an
/// unknown lease is a 404.
#[cfg(unix)]
#[tokio::test]
async fn preview_lease_routes_start_conflict_fail_plainly_and_stop() {
    use noplayout_core::editor::preview::{OsPriority, PreviewConfig, PreviewHandle, SysinfoMeter};
    use noplayout_core::health::HealthState;
    use noplayout_core::http::ApiState;
    use std::os::unix::fs::PermissionsExt;
    let root =
        std::env::temp_dir().join(format!("noplayout-editor-preview-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&root).unwrap();
    let renderer = root.join("renderer");
    std::fs::write(&renderer, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&renderer, std::fs::Permissions::from_mode(0o700)).unwrap();
    let handle = EditorHandle::open(root.join("editor"), Arc::new(RealFs))
        .await
        .unwrap();
    let health = HealthState::new();
    let mut config = PreviewConfig::new(renderer, root.join("cef-cache"));
    config.hello_timeout = std::time::Duration::from_secs(1);
    let preview = PreviewHandle::start(
        config,
        Box::new(SysinfoMeter::default()),
        Arc::new(OsPriority),
        health.clone(),
    );
    let state = Arc::new(ApiState {
        health: health.clone(),
        editor: Some(handle.clone()),
        preview: Some(preview.clone()),
        ..ApiState::default()
    });
    let (router, doc) = noplayout_core::http::editor::router(handle.clone())
        .merge(noplayout_core::http::editor::preview_router(true).with_state(state))
        .split_for_parts();
    let doc = serde_json::to_value(doc).unwrap();
    let router = router.route(
        "/api/openapi.json",
        axum::routing::get(move || async { axum::Json(doc) }),
    );
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let (stop, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await
            .unwrap();
    });
    let rig = Rig {
        root: root.clone(),
        handle,
        port,
        stop,
    };
    let paths = rig.request("GET", "/api/openapi.json", "", b"").await.2["paths"].clone();
    assert!(paths["/api/v1/editor/preview/leases"]["post"].is_object());
    assert!(paths["/api/v1/editor/preview/leases/{leaseId}"]["get"].is_object());
    assert!(paths["/api/v1/editor/preview/leases/{leaseId}/renew"]["post"].is_object());
    assert!(paths["/api/v1/editor/preview/leases/{leaseId}/stop"]["post"].is_object());
    // The editor role now implements transient Load and exact credit-driven frame transport.
    assert!(paths["/api/v1/editor/preview/leases/{leaseId}/load"]["post"].is_object());
    assert!(paths["/api/v1/editor/preview/leases/{leaseId}/frames"]["get"].is_object());
    assert_eq!(health.snapshot().editor.unwrap()["state"], "idle");

    let start = json!({"sourceKind":"designed","documentId":"doc","documentRevision":0,
        "requestId":"r1","editSequence":1,
        "raster":{"width":1920,"height":1080,"frameRate":{"numerator":60000,"denominator":1001}}});
    let json_ct = "content-type: application/json\r\n";
    let (status, _, first) = rig
        .request(
            "POST",
            "/api/v1/editor/preview/leases",
            json_ct,
            &serde_json::to_vec(&start).unwrap(),
        )
        .await;
    assert_eq!(status, 200, "{first}");
    assert_eq!(first["state"], "starting");
    assert_eq!(first["sourceKind"], "designed");
    let lease = first["leaseId"].as_str().unwrap().to_owned();
    // The lease is held: a second view gets a plain conflict, and may still edit and save.
    let (status, headers, value) = rig
        .request(
            "POST",
            "/api/v1/editor/preview/leases",
            json_ct,
            &serde_json::to_vec(&start).unwrap(),
        )
        .await;
    assert_eq!(status, 409, "{value}");
    assert!(headers.contains("application/problem+json"));
    assert_eq!(value["kind"], "leaseHeld");
    assert_eq!(
        value["title"],
        "Another view is already previewing. Close it to preview here."
    );
    // The tree never says hello: failed, with the UI's wording.
    let path = format!("/api/v1/editor/preview/leases/{lease}");
    let failed = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let (status, _, value) = rig.request("GET", &path, "", b"").await;
            assert_eq!(status, 200, "{value}");
            if value["state"] == "failed" {
                return value;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(failed["leaseId"], lease);
    assert_eq!(failed["issues"][0]["reasonCode"], "rendererStart");
    assert_eq!(
        failed["issues"][0]["reason"],
        "Preview renderer didn't start."
    );
    assert_eq!(failed["issues"][0]["where"], "Preview");
    assert_eq!(
        failed["health"]["lastFailure"]["reasonCode"],
        "rendererStart"
    );
    assert_eq!(health.snapshot().editor.unwrap()["state"], "failed");
    // Renew on a failed lease: gone (404), never a restart.
    let renew = json!({"kind":"renew","leaseId":lease,"documentRevision":0,"requestId":"r2","editSequence":2});
    let (status, headers, value) = rig
        .request(
            "POST",
            &format!("{path}/renew"),
            json_ct,
            &serde_json::to_vec(&renew).unwrap(),
        )
        .await;
    assert_eq!(status, 404, "{value}");
    assert!(headers.contains("application/problem+json"));
    assert_eq!(value["kind"], "leaseGone");
    // A body naming another lease is invalid, whatever the path says.
    let other = json!({"kind":"stop","leaseId":"someone-else","documentRevision":0,"requestId":"r3","editSequence":3});
    let (status, _, value) = rig
        .request(
            "POST",
            &format!("{path}/stop"),
            json_ct,
            &serde_json::to_vec(&other).unwrap(),
        )
        .await;
    assert_eq!(status, 422, "{value}");
    assert_eq!(value["kind"], "invalid");
    // Stop on the (failed) lease answers stopped; an unknown lease is 404.
    let stop = json!({"kind":"stop","leaseId":lease,"documentRevision":0,"requestId":"r4","editSequence":4});
    let (status, _, value) = rig
        .request(
            "POST",
            &format!("{path}/stop"),
            json_ct,
            &serde_json::to_vec(&stop).unwrap(),
        )
        .await;
    assert_eq!(status, 200, "{value}");
    assert_eq!(value["state"], "stopped");
    let (status, _, value) = rig
        .request("GET", "/api/v1/editor/preview/leases/nope", "", b"")
        .await;
    assert_eq!(status, 404, "{value}");
    preview.shutdown().await;
    rig.finish().await;
}

fn multipart(boundary: &str, name: &str, filename: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    v.extend_from_slice(&13u32.to_be_bytes());
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&width.to_be_bytes());
    v.extend_from_slice(&height.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    v.extend_from_slice(&0u32.to_be_bytes());
    v.extend_from_slice(b"IEND");
    v.extend_from_slice(&[0xAE, 0x42, 0x60, 0x82]);
    v
}

/// The reference routes on the frozen `referenceUpload` / `referenceDownload` entries (ADR
/// 0162 §D4, D4.3): a PNG goes in once by content hash and comes back byte for byte as
/// `image/png`; a non-PNG, a missing `file` part and an unknown or malformed hash are refused
/// plainly; the store is beside the document records and holds nothing else.
#[tokio::test]
async fn reference_routes_store_one_png_by_hash_and_refuse_the_rest() {
    use noplayout_core::editor::references::ReferenceStore;
    use noplayout_core::http::ApiState;
    use noplayout_core::settings::fs::RealFs as Fs;
    let root = std::env::temp_dir().join(format!(
        "noplayout-editor-references-{}",
        uuid::Uuid::now_v7()
    ));
    let handle = EditorHandle::open(root.join("editor"), Arc::new(RealFs))
        .await
        .unwrap();
    let store = ReferenceStore::open(&root.join("editor"), Arc::new(Fs)).unwrap();
    let state = Arc::new(ApiState {
        editor: Some(handle.clone()),
        references: Some(store.clone()),
        ..ApiState::default()
    });
    let (router, doc) = noplayout_core::http::editor::router(handle.clone())
        .merge(noplayout_core::http::editor::reference_router(true).with_state(state))
        .split_for_parts();
    let doc = serde_json::to_value(doc).unwrap();
    let router = router.route(
        "/api/openapi.json",
        axum::routing::get(move || async { axum::Json(doc) }),
    );
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let (stop, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await
            .unwrap();
    });
    let rig = Rig {
        root: root.clone(),
        handle,
        port,
        stop,
    };
    let paths = rig.request("GET", "/api/openapi.json", "", b"").await.2["paths"].clone();
    assert!(paths["/api/v1/editor/references"]["post"].is_object());
    assert!(paths["/api/v1/editor/references/{hash}"]["get"].is_object());

    let boundary = "np-reference-boundary";
    let ct = format!("content-type: multipart/form-data; boundary={boundary}\r\n");
    let image = png(1920, 1080);
    let (status, _, first) = rig
        .request(
            "POST",
            "/api/v1/editor/references",
            &ct,
            &multipart(boundary, "file", "ref.png", &image),
        )
        .await;
    assert_eq!(status, 200, "{first}");
    assert_eq!(
        first["asset"],
        json!({"mediaType": "image/png", "extension": "png"})
    );
    let hash = first["hash"].as_str().unwrap().to_owned();
    assert_eq!(hash.len(), 64);
    assert!(
        hash.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    // Same bytes again: same answer, still one file.
    let (status, _, second) = rig
        .request(
            "POST",
            "/api/v1/editor/references",
            &ct,
            &multipart(boundary, "file", "again.png", &image),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(second, first);
    let mut files: Vec<_> = std::fs::read_dir(store.root())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    // One PNG and its last-used stamp (eviction order), nothing else.
    assert_eq!(files, vec![format!("{hash}.png"), format!("{hash}.used")]);
    assert_eq!(store.root(), root.join("editor").join("references"));
    // Download: the bytes, as PNG, immutable.
    let (status, headers, bytes) = rig
        .request_raw("GET", &format!("/api/v1/editor/references/{hash}"), "", b"")
        .await;
    assert_eq!(status, 200);
    assert!(headers.contains("content-type: image/png"), "{headers}");
    assert!(headers.contains("immutable"), "{headers}");
    assert!(headers.contains(&format!("etag: \"{hash}\"")), "{headers}");
    assert_eq!(bytes, image);
    // Refusals, each plain and problem+json.
    let (status, headers, value) = rig
        .request(
            "POST",
            "/api/v1/editor/references",
            &ct,
            &multipart(
                boundary,
                "file",
                "ref.svg",
                b"<svg xmlns='http://www.w3.org/2000/svg'/>",
            ),
        )
        .await;
    assert_eq!(status, 422, "{value}");
    assert!(headers.contains("application/problem+json"));
    assert_eq!(value["kind"], "notPng");
    assert_eq!(
        value["title"],
        "This reference image couldn't be used. Try another image or video still."
    );
    let (status, _, value) = rig
        .request(
            "POST",
            "/api/v1/editor/references",
            &ct,
            &multipart(boundary, "picture", "ref.png", &image),
        )
        .await;
    assert_eq!(status, 422, "{value}");
    assert_eq!(value["kind"], "invalid");
    let (status, _, value) = rig
        .request(
            "POST",
            "/api/v1/editor/references",
            &ct,
            &multipart(boundary, "file", "wide.png", &png(8193, 8)),
        )
        .await;
    assert_eq!(status, 422, "{value}");
    assert_eq!(value["kind"], "notPng");
    for bad in [
        "0".repeat(64),
        "..%2F..%2Fetc%2Fpasswd".to_string(),
        hash.to_ascii_uppercase(),
        hash[..63].to_string(),
    ] {
        let (status, _, value) = rig
            .request("GET", &format!("/api/v1/editor/references/{bad}"), "", b"")
            .await;
        assert_eq!(status, 404, "{bad}: {value}");
        assert_eq!(value["kind"], "notFound");
        assert_eq!(
            value["title"],
            "This reference image is no longer stored. noPlayout clears older references to make room. Choose it again."
        );
    }
    // Nothing of this touched the document store or the library.
    assert_eq!(rig.handle.list().await.unwrap().len(), 0);
    assert!(!root.join("library").exists());
    rig.finish().await;
}
