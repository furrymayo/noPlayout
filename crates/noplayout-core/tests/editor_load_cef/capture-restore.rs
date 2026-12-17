//! Native capture rollback; the exact zero-anchor cases also have deterministic saga tests.
use super::*;
use noplayout_core::designed::api::PreviewCommand;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

type Frames = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
struct Rig {
    p: PreviewHandle,
    root: PathBuf,
    port: u16,
    lease: String,
    path: String,
    base: Value,
    doc: Document,
    _frames: Frames,
    renewal: super::presentation::Renewal,
    server: tokio::task::JoinHandle<()>,
}
impl Rig {
    async fn new() -> Self {
        let _ = tracing_subscriber::fmt()
            .with_env_filter("noplayout_core::editor::preview=warn,noplayout_core::editor::preview::capture=debug")
            .with_ansi(false)
            .with_test_writer()
            .try_init();
        let root =
            std::env::temp_dir().join(format!("np-editor-cr1-{}", noplayout_core::new_token()));
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let p = PreviewHandle::start(
            PreviewConfig::new(
                repo()
                    .join("target/debug/noplayout-renderer.app/Contents/MacOS/noplayout-renderer"),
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
        // A long segment keeps native scheduling from naturally reaching the end while
        // checking a playing rollback. No command/watchdog/client deadline is changed.
        for segment in &mut doc.segments {
            segment.duration_ms = 60_000.0;
        }
        doc.validate().unwrap();
        editor.create(doc.clone()).await.unwrap();
        let state = Arc::new(noplayout_core::http::ApiState {
            preview: Some(p.clone()),
            editor: Some(editor),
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
            .unwrap();
        });
        let PreviewStatus::Starting {
            lease_id: lease, ..
        } = p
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
        let renewal = super::presentation::renew_visible(p.clone(), lease.clone());
        let path = format!("/api/v1/editor/preview/leases/{lease}");
        let (status, loaded) = post(
            port,
            &format!("{path}/load"),
            &json!({
                "kind":"load", "leaseId":lease, "documentRevision":0, "requestId":"load",
                "editSequence":1, "document":doc,
            }),
        )
        .await;
        assert_eq!(status, 200, "{loaded}");
        let (mut frames, _) = connect_async(format!("ws://localhost:{port}{path}/frames"))
            .await
            .unwrap();
        let first = super::presentation::next_frame(&mut frames, "load").await;
        let base = json!({"leaseId":lease,"documentRevision":0,"editSequence":1,"draftHash":first.draft_hash});
        Self {
            p,
            root,
            port,
            lease,
            path,
            base,
            doc,
            _frames: frames,
            renewal,
            server,
        }
    }
    fn command(&self, kind: &str, request: &str, extra: Value) -> Value {
        let mut value = self.base.clone();
        value["kind"] = json!(kind);
        value["requestId"] = json!(request);
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        value
    }
    async fn control(&self, route: &str, kind: &str, request: &str, extra: Value) -> Value {
        let (status, value) = post(
            self.port,
            &format!("{}/{route}", self.path),
            &self.command(kind, request, extra),
        )
        .await;
        assert_eq!(status, 200, "{route}: {value}");
        value
    }
    async fn playing(&self) -> Value {
        self.control("play", "play", "playing", json!({"segmentId":"in"}))
            .await;
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let state =
                    serde_json::to_value(self.p.state(self.lease.clone()).await.unwrap()).unwrap();
                // Above the unchanged 3 s command deadline: an incorrect Play/restart
                // cannot pass the native lower-bound check merely by being slow to paint.
                if state["state"] == "running"
                    && state["paused"] == false
                    && state["timeMs"].as_f64().unwrap() >= 5_000.0
                {
                    return state;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap()
    }
    fn capture(&self, request: &str) -> PreviewCommand {
        serde_json::from_value(self.command(
            "capture",
            request,
            json!({
                "format":"png", "clean":true, "segmentId":"in", "timeMs":0.0,
            }),
        ))
        .unwrap()
    }
    async fn close(self) {
        self.p.shutdown().await;
        drop(self.renewal);
        self.server.abort();
        let _ = std::fs::remove_dir_all(self.root);
    }
}
async fn starting(events: &mut tokio::sync::broadcast::Receiver<PreviewStatus>) {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if matches!(events.recv().await.unwrap(), PreviewStatus::Starting { .. }) {
                break;
            }
        }
    })
    .await
    .unwrap();
}
fn assert_restored(state: &Value, before: &Value) {
    assert_eq!(state["state"], "running");
    assert_eq!(state["paused"], false);
    assert_eq!(state["requestId"], before["requestId"]);
    assert_eq!(state["draftHash"], before["draftHash"]);
    assert!(
        state["timeMs"].as_f64().unwrap() >= before["timeMs"].as_f64().unwrap(),
        "Play/restart must not replace resume: before={before}, after={state}"
    );
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: web build and renderer bundle first"]
async fn capture_and_thumbnail_restore_playing_nonzero_and_current_capture_does_not_pause() {
    let r = Rig::new().await;
    let before = r.playing().await;
    let result = r
        .control(
            "capture",
            "capture",
            "capture-playing",
            json!({
                "format":"png", "clean":true, "segmentId":"in", "timeMs":0.0,
            }),
        )
        .await;
    assert_eq!(result["timeMs"], 0.0);
    let after = serde_json::to_value(r.p.state(r.lease.clone()).await.unwrap()).unwrap();
    assert_restored(&after, &before);
    let (status, _, png) =
        super::capture::download(r.port, result["downloadUrl"].as_str().unwrap()).await;
    assert_eq!(status, 200);
    assert_eq!(
        noplayout_core::editor::package::png_dimensions(&png),
        Some((1920, 1080))
    );
    assert_eq!(result["hash"], noplayout_core::editor::fonts::sha256(&png));
    let current = r
        .control(
            "capture-current",
            "captureCurrent",
            "current-playing",
            json!({"format":"png"}),
        )
        .await;
    assert!(current["timeMs"].as_f64().unwrap() >= after["timeMs"].as_f64().unwrap());
    let current_state = serde_json::to_value(r.p.state(r.lease.clone()).await.unwrap()).unwrap();
    assert_restored(&current_state, &after);

    let mut candidate = r.doc.clone();
    candidate.segments[0].duration_ms = 500.0;
    let draft = Inventory::build(&Sources {
        document: &candidate,
        revision: 0,
        runtime: &RuntimeArtifact::embedded(),
        thumbnail_png: &[],
        asset: &|_| None,
        font: &|_| None,
        allow_font_fallback: false,
    })
    .unwrap();
    let thumbnail = tokio::time::timeout(Duration::from_secs(10), r.p.thumbnail(draft))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        noplayout_core::editor::package::png_dimensions(&thumbnail),
        Some((1920, 1080))
    );
    let restored = serde_json::to_value(r.p.state(r.lease.clone()).await.unwrap()).unwrap();
    assert_restored(&restored, &current_state);
    r.close().await;
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: web build and renderer bundle first"]
async fn capture_from_zero_play_anchor_resumes_and_paused_zero_remains_exact() {
    let r = Rig::new().await;
    // Play's anchor is exactly zero; its native identified paint may already have advanced.
    // The exact-zero saved canonical snapshot is covered separately by the saga unit test.
    let before = r
        .control("play", "play", "zero-anchor", json!({"segmentId":"in"}))
        .await;
    r.control(
        "capture",
        "capture",
        "capture-zero-anchor",
        json!({
            "format":"png", "clean":true, "segmentId":"in", "timeMs":500.0,
        }),
    )
    .await;
    let after = serde_json::to_value(r.p.state(r.lease.clone()).await.unwrap()).unwrap();
    assert_restored(&after, &before);
    r.control(
        "seek",
        "seek",
        "paused-zero",
        json!({"segmentId":"in", "timeMs":0.0}),
    )
    .await;
    r.control(
        "capture",
        "capture",
        "capture-paused-zero",
        json!({
            "format":"png", "clean":true, "segmentId":"in", "timeMs":500.0,
        }),
    )
    .await;
    let paused = serde_json::to_value(r.p.state(r.lease.clone()).await.unwrap()).unwrap();
    assert_eq!(paused["paused"], true);
    assert_eq!(paused["timeMs"], 0.0);
    assert_eq!(paused["requestId"], "paused-zero");
    r.close().await;
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: web build and renderer bundle first"]
async fn cancelled_capture_waiter_finishes_playing_rollback_but_close_cancels_the_transaction() {
    let r = Rig::new().await;
    let before = r.playing().await;
    let mut events = r.p.subscribe();
    let p = r.p.clone();
    let command = r.capture("cancelled-waiter");
    let waiter = tokio::spawn(async move { p.capture(command).await });
    starting(&mut events).await;
    waiter.abort();
    let restored = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let state = serde_json::to_value(r.p.state(r.lease.clone()).await.unwrap()).unwrap();
            if state["state"] == "running"
                && state["requestId"] == "playing"
                && state["paused"] == false
            {
                return state;
            }
            assert_ne!(state["state"], "failed", "{state}");
            let _ = events.recv().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_restored(&restored, &before);

    let mut events = r.p.subscribe();
    let p = r.p.clone();
    let command = r.capture("close-cancellation");
    let capture = tokio::spawn(async move { p.capture(command).await });
    starting(&mut events).await;
    r.p.stop(r.lease.clone()).await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(10), capture)
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
    assert!(matches!(
        r.p.state(r.lease.clone()).await.unwrap(),
        PreviewStatus::Stopped { .. }
    ));
    r.close().await;
}
