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
        let value = serde_json::from_slice(&bytes[split + 4..]).unwrap_or(Value::Null);
        (status, headers.to_ascii_lowercase(), value)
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
