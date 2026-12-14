//! Real transient inventory -> isolated editor -> first identified paint. No publication.
#![cfg(target_os = "macos")]
use axum::{
    Router,
    extract::{ConnectInfo, Path, State, WebSocketUpgrade},
    response::{IntoResponse, Response},
    routing::get,
};
use noplayout_core::{
    designed::{
        Document,
        api::{PreviewIdentity, PreviewStart, PreviewStatus},
    },
    editor::{
        drafts::Inventory,
        package::Sources,
        preview::{Meter, OsPriority, PreviewConfig, PreviewHandle, Sample},
        runtime::RuntimeArtifact,
    },
    health::HealthState,
};
use serde_json::{Value, json};
use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn document() -> Document {
    let mut v: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/designed/contract-example/document.json"
    ))
    .unwrap();
    v["elements"].as_array_mut().unwrap().truncate(2);
    v["elements"][1]["bindings"] = json!({});
    for field in ["fields", "fonts", "actions", "updateTransitions"] {
        v[field] = json!([]);
    }
    v["assets"] = json!({});
    v.as_object_mut().unwrap().remove("editor");
    for s in v["segments"].as_array_mut().unwrap() {
        s["tracks"]
            .as_array_mut()
            .unwrap()
            .retain(|t| t["elementId"] == "root" || t["elementId"] == "bar");
    }
    let d: Document = serde_json::from_value(v).unwrap();
    d.validate().unwrap();
    d
}
async fn host(Path(asset): Path<String>) -> Response {
    if !matches!(asset.as_str(), "editor.html" | "editor.js") {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    }
    let media = if asset.ends_with(".js") {
        "text/javascript"
    } else {
        "text/html"
    };
    (
        [("content-type", media)],
        std::fs::read(repo().join("web/dist/host").join(asset)).unwrap(),
    )
        .into_response()
}
async fn socket(
    State(p): State<PreviewHandle>,
    Path(session): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    ws: WebSocketUpgrade,
) -> Response {
    let bus = p.sessions().clone();
    ws.on_upgrade(move |socket| bus.serve_socket(session, peer, socket))
}
async fn asset(
    State(p): State<PreviewHandle>,
    Path((lease, hash, key)): Path<(String, String, String)>,
) -> Response {
    match p.draft_asset(lease, hash, key).await {
        Some(a) => (
            [
                ("content-type", a.content_type),
                ("cache-control", "no-store"),
            ],
            a.bytes,
        )
            .into_response(),
        None => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}
// This test isolates the Load bridge, not memory-budget acceptance (covered by supervisor tests).
struct NoMeter;
impl Meter for NoMeter {
    fn sample(&mut self, _: u32) -> Option<Sample> {
        None
    }
}
async fn running(p: &PreviewHandle, lease: &str, request: &str) -> PreviewStatus {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            p.renew(lease.into()).await.unwrap();
            let state = p.state(lease.into()).await.unwrap();
            if let PreviewStatus::Running { request_id, .. } = &state
                && request_id == request
            {
                return state;
            }
            assert!(
                !matches!(
                    state,
                    PreviewStatus::Failed { .. } | PreviewStatus::Stopped { .. }
                ),
                "{state:?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("transient Load did not reach its first identified paint")
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: build web then renderer bundle first"]
async fn transient_draft_runs_only_after_its_own_first_paint_and_same_hash_reload_is_fenced() {
    let root = std::env::temp_dir().join(format!("np-editor-load-{}", noplayout_core::new_token()));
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
        Box::new(NoMeter),
        Arc::new(OsPriority),
        health.clone(),
    );
    let router = Router::new()
        .route("/host/{asset}", get(host))
        .route("/ws/editor/{session}", get(socket))
        .route("/editor/drafts/{lease}/{hash}/{*key}", get(asset))
        .with_state(p.clone());
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    let doc = document();
    let draft = Inventory::build(&Sources {
        document: &doc,
        revision: 0,
        runtime: &RuntimeArtifact::embedded(),
        thumbnail_png: &[],
        asset: &|_| None,
        font: &|_| None,
        allow_font_fallback: false,
    })
    .unwrap();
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
    let identity = PreviewIdentity {
        lease_id: lease_id.clone(),
        document_revision: 0,
        request_id: "first".into(),
        edit_sequence: 1,
    };
    let queued = p.load_draft(identity.clone(), draft.clone()).await.unwrap();
    assert!(matches!(
        queued,
        PreviewStatus::Starting {
            draft_hash: Some(_),
            ..
        }
    ));
    assert!(
        p.draft_asset(lease_id.clone(), draft.hash().into(), "graphic.mjs".into())
            .await
            .is_some()
    );
    let mut frames = p.frames(&lease_id).unwrap(); // Visible Edit is the only thing enabling paint.
    let first = running(&p, &lease_id, "first").await;
    assert!(matches!(
        first,
        PreviewStatus::Running {
            time_ms: 0.0,
            paused: true,
            ..
        }
    ));
    let first_seq = frames.identity.borrow().as_ref().unwrap().frame_seq;
    let next = PreviewIdentity {
        request_id: "second".into(),
        edit_sequence: 2,
        ..identity.clone()
    };
    assert!(matches!(
        p.load_draft(next, draft.clone()).await.unwrap(),
        PreviewStatus::Starting { .. }
    ));
    assert!(
        frames.identity.borrow().is_none(),
        "cached first-load identity was revoked"
    );
    let next = running(&p, &lease_id, "second").await;
    assert!(
        matches!(next, PreviewStatus::Running { draft_hash, edit_sequence: 2, .. } if draft_hash == draft.hash())
    );
    assert!(frames.identity.borrow().as_ref().unwrap().frame_seq > first_seq);
    assert_eq!(
        p.load_draft(identity, draft.clone()).await,
        Err(noplayout_core::editor::preview::PreviewError::Stale)
    );
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let identity = frames.identity.borrow_and_update().clone(); let latest = frames.latest.borrow_and_update().clone();
            if let (Some(identity), Some(latest)) = (identity, latest)
                && identity.frame_seq == latest.frame.k {
                assert_eq!(identity.request_id, "second"); break;
            }
            tokio::select! { _ = frames.identity.changed() => {}, _ = frames.latest.changed() => {} }
        }
    }).await.unwrap();
    let stopped = p.stop(lease_id.clone()).await.unwrap();
    assert!(
        matches!(stopped, PreviewStatus::Stopped { draft_hash: Some(hash), .. } if hash == draft.hash()),
        "Stop retains identity while revoking the bytes"
    );
    assert!(frames.identity.borrow().is_none());
    assert!(
        p.draft_asset(lease_id, draft.hash().into(), "graphic.mjs".into())
            .await
            .is_none()
    );
    p.shutdown().await;
    server.abort();
    let _ = std::fs::remove_dir_all(root);
}
