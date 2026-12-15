//! Real isolated editor browser, not a program-channel surrogate (ADR 0145/0156).
//! Build web and `cargo xtask bundle` first; run explicitly with `--ignored --test-threads=1`.
//! Development-host functional evidence only; M2 co-load and NDI acceptance are separate.
#![cfg(target_os = "macos")]
use axum::{
    Router,
    extract::{ConnectInfo, Path as RoutePath, State, WebSocketUpgrade},
    response::IntoResponse,
    routing::get,
};
use noplayout_core::{
    children::{self, Kind, Launch},
    editor::{
        preview::{OsPriority, Priority},
        runtime::{RuntimeArtifact, hex_sha256},
        session::{
            SessionBus,
            wire::{CommandKind, EditorCommand},
        },
    },
    health::ChildHealth,
    hostbus::wire::Method,
    monitor::Hub,
};
use noplayout_proto::{Down, EditorConfig, Event, MonitorConfig, MonitorSource};
use serde_json::{Value, json};
#[path = "editor_cef/capture-phases.rs"]
mod capture_phases;
#[path = "editor_cef/memory.rs"]
mod memory;
#[path = "editor_cef/shutdown.rs"]
mod shutdown;
use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{Arc, RwLock},
    time::Duration,
};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[derive(Clone)]
struct Pages {
    bus: SessionBus,
    module: Arc<String>,
    manifest: Value,
}
async fn socket(
    State(p): State<Pages>,
    RoutePath(session): RoutePath<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| p.bus.serve_socket(session, peer, socket))
}
async fn host(RoutePath(asset): RoutePath<String>) -> impl IntoResponse {
    // Test-only static file inventory, not a production path API.
    let media = if asset.ends_with(".js") {
        "text/javascript"
    } else {
        "text/html"
    };
    if !matches!(asset.as_str(), "editor.html" | "editor.js") {
        return (
            axum::http::StatusCode::NOT_FOUND,
            [("content-type", media)],
            Vec::new(),
        );
    }
    let bytes = std::fs::read(repo().join("web/dist/host").join(asset)).expect("build web first");
    (axum::http::StatusCode::OK, [("content-type", media)], bytes)
}

struct Rig {
    root: PathBuf,
    bus: SessionBus,
    tree: children::ChildHandle,
    events: tokio::sync::mpsc::UnboundedReceiver<Event>,
    frames: tokio::sync::watch::Receiver<Option<Arc<noplayout_core::monitor::Latest>>>,
    server: tokio::task::JoinHandle<()>,
    hub: Hub,
}
impl Rig {
    async fn new() -> Self {
        Self::with_playback_duration(500.0).await
    }
    async fn with_playback_duration(duration_ms: f64) -> Self {
        let root =
            std::env::temp_dir().join(format!("np-editor-cef-{}", noplayout_core::new_token()));
        std::fs::create_dir_all(&root).unwrap();
        let runtime = RuntimeArtifact::embedded();
        assert!(
            runtime.is_playable(),
            "build web before compiling this test"
        );
        // A derivative of the frozen document: just its Group + Rectangle and tracks, no
        // media/system font dependency. The frozen fixture itself is never rewritten.
        let mut doc: Value = serde_json::from_slice(include_bytes!(
            "../../../fixtures/designed/contract-example/document.json"
        ))
        .unwrap();
        doc["elements"].as_array_mut().unwrap().truncate(2);
        doc["elements"][1]["bindings"] = json!({});
        doc["fields"] = json!([]);
        doc["assets"] = json!({});
        doc["fonts"] = json!([]);
        doc["actions"] = json!([]);
        doc["updateTransitions"] = json!([]);
        doc.as_object_mut().unwrap().remove("editor");
        doc["segments"][1]["tracks"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        doc["segments"][1]["durationMs"] = json!(duration_ms);
        doc["segments"][1]["tracks"][0]["keyframes"][1]["timeMs"] = json!(duration_ms);
        let document: noplayout_core::designed::Document = serde_json::from_value(doc).unwrap();
        document.validate().unwrap();
        let bytes = serde_json::to_string(&document.for_runtime()).unwrap();
        let hash = hex_sha256(bytes.as_bytes());
        let bus = SessionBus::default();
        bus.open("fixture-lease", 1, "fixture-page-token".into());
        let p = Pages {
            bus: bus.clone(),
            module: Arc::new(runtime.graphic_module(&bytes, &hash)),
            manifest: noplayout_core::editor::package::manifest(&document, 1, &hash),
        };
        let router = Router::new()
            .route("/host/{asset}", get(host))
            .route("/ws/editor/{session}", get(socket))
            .route(
                "/fixture/manifest.ograf.json",
                get(|State(p): State<Pages>| async move { axum::Json(p.manifest) }),
            )
            .route(
                "/fixture/graphic.mjs",
                get(|State(p): State<Pages>| async move {
                    ([("content-type", "text/javascript")], p.module.to_string())
                }),
            )
            .with_state(p);
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });
        let hub = Hub::new();
        let tap = hub.listen("fixture-lease").unwrap();
        let frames = hub
            .subscribe("fixture-lease", MonitorSource::Preview)
            .unwrap();
        let renderer = std::env::var_os(children::ENV_RENDERER)
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                repo().join("target/debug/noplayout-renderer.app/Contents/MacOS/noplayout-renderer")
            });
        assert!(renderer.is_file(), "cargo xtask bundle first");
        let tree = children::launch_within(
            Launch {
                kind: Kind::Renderer,
                exe: renderer,
                args: vec![
                    "--role".into(),
                    "editor".into(),
                    "--cache-dir".into(),
                    root.join("cache").into_os_string(),
                ],
                output_format: None,
                env_remove: vec![],
                monitor: Some(tap),
            },
            Arc::new(RwLock::new(ChildHealth::starting())),
            Duration::from_secs(20),
        )
        .await
        .unwrap();
        OsPriority.lower(tree.pid.unwrap()).unwrap();
        let noplayout_proto::Hello::Renderer(hello) = &tree.hello else {
            panic!("renderer hello")
        };
        hub.set_preview_source("fixture-lease", Some(hello.token.clone()));
        let events = tree.take_events().unwrap();
        tree.send(Down::OpenEditor(EditorConfig {
            url: format!("http://127.0.0.1:{port}/host/editor.html?session=fixture-lease"),
            width: 1920,
            height: 1080,
            page_inc: 1,
            page_token: "fixture-page-token".into(),
            cap_fps: 10,
            monitor: MonitorConfig {
                width: 960,
                height: 540,
                quality: 80,
                every_n: 1,
            },
        }))
        .await
        .unwrap();
        let mut rig = Self {
            root,
            bus,
            tree,
            events,
            frames,
            server,
            hub,
        };
        rig.event(|e| matches!(e, Event::EditorLoaded { http_status: 200 }))
            .await;
        tokio::time::timeout(Duration::from_secs(10), async {
            while !rig.bus.info("fixture-lease").unwrap().page_connected {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("real editor registration");
        let load = rig.bus.action("fixture-lease", "graphic", 1, Method::Load, json!({"graphicUrl":format!("http://127.0.0.1:{port}/fixture/manifest.ograf.json"),"data":{},"layer":1,"renderCharacteristics":{"resolution":{"width":1920,"height":1080},"frameRate":60000.0 / 1001.0}})).await.unwrap_or_else(|e| panic!("load {e:?}; session {:?}", rig.bus.info("fixture-lease")));
        if !load.ok() {
            while let Ok(event) = rig.events.try_recv() {
                eprintln!("fixture load diagnostic: {event:?}");
            }
        }
        assert!(load.ok(), "{load:?}");
        rig
    }
    async fn event(&mut self, predicate: impl Fn(&Event) -> bool) -> Event {
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let e = self.events.recv().await.expect("renderer events ended");
                if matches!(
                    &e,
                    Event::EditorFrame { .. } | Event::EditorFramesDropped { .. }
                ) {
                    eprintln!("editor frame diagnostic: {e:?}");
                }
                match &e {
                    Event::EditorFailed { why } | Event::EditorCaptureFailed { why, .. } => {
                        panic!("editor failed: {why}")
                    }
                    Event::EditorTerminated { status } => panic!("editor terminated: {status}"),
                    _ => {}
                }
                if predicate(&e) {
                    return e;
                }
            }
        })
        .await
        .expect("editor event deadline")
    }
    async fn command(
        &mut self,
        kind: CommandKind,
    ) -> noplayout_core::editor::session::wire::EditorCommandResult {
        let r = self
            .bus
            .command(
                "fixture-lease",
                EditorCommand {
                    instance_id: "graphic".into(),
                    generation: 1,
                    request_id: noplayout_core::new_token(),
                    kind,
                },
            )
            .await
            .unwrap_or_else(|error| {
                while let Ok(event) = self.events.try_recv() {
                    eprintln!("editor command diagnostic: {event:?}");
                }
                panic!("editor command failed: {error:?}");
            });
        assert_eq!(r.status_code, 200, "{r:?}");
        assert!(r.painted);
        r
    }
    async fn capture(&mut self, request: u64) -> Vec<u8> {
        self.tree
            .send(Down::CaptureEditor { request })
            .await
            .unwrap();
        // Poll the original event/deadline concurrently: observing RSS must not extend it.
        let pid = self.tree.pid.expect("editor process PID");
        let ((event, received), memory) = tokio::join!(
            async {
                let event = self
                    .event(|e| matches!(e, Event::EditorCaptured { .. }))
                    .await;
                (event, std::time::Instant::now())
            },
            memory::sample(pid),
        );
        match memory {
            Some((root_bytes, tree_bytes, observed)) => {
                let before_receipt = observed <= received;
                eprintln!(
                    "EDITOR_CAPTURE_RSS root_bytes={root_bytes} tree_bytes={tree_bytes} before_receipt={before_receipt}"
                );
            }
            None => eprintln!("EDITOR_CAPTURE_RSS unavailable"),
        }
        let Event::EditorCaptured {
            request: got,
            width,
            height,
            path,
            sha256,
        } = event
        else {
            unreachable!()
        };
        assert_eq!((got, width, height), (request, 1920, 1080));
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(hex_sha256(&bytes), sha256);
        assert_eq!(
            noplayout_core::editor::package::png_dimensions(&bytes),
            Some((1920, 1080))
        );
        std::fs::remove_file(path).unwrap();
        bytes
    }
    async fn finish(mut self) {
        self.tree.send(Down::CloseEditor).await.unwrap();
        self.event(|e| matches!(e, Event::EditorClosed)).await;
        let diagnostic = shutdown::diagnose(&self.tree, &mut self.events);
        let (status, ()) = tokio::join!(self.tree.shutdown(), diagnostic);
        let status = status.unwrap();
        assert!(status.success(), "editor must close cleanly: {status}");
        self.bus.close("fixture-lease");
        self.hub.remove_channel("fixture-lease");
        self.server.abort();
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.server.abort();
        self.hub.remove_channel("fixture-lease");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: build web and renderer bundle first"]
async fn editor_cef_private_time_sync_and_beat_diagnostics_advance() {
    let mut rig = Rig::with_playback_duration(30_000.0).await;
    rig.command(CommandKind::Play {
        segment_id: "step-1".into(),
    })
    .await;
    let first = tokio::time::timeout(Duration::from_secs(13), async {
        loop {
            let d = rig.bus.diagnostics("fixture-lease").unwrap();
            if d.sync_sent >= 1 && d.last_beat.is_some() {
                break d;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("first native editor beat and private TimeSync");
    let second = tokio::time::timeout(Duration::from_secs(13), async {
        loop {
            let d = rig.bus.diagnostics("fixture-lease").unwrap();
            if d.sync_sent > first.sync_sent
                && d.last_beat
                    .as_ref()
                    .is_some_and(|b| b.n > first.last_beat.as_ref().unwrap().n)
            {
                break d;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("periodic native editor sync and beat progress");
    let last = second.last_beat.unwrap();
    assert!(last.lag_ms.is_finite());
    assert!(last.raf_count > first.last_beat.unwrap().raf_count);
    let (a, b) = (first.last_sync.unwrap(), second.last_sync.unwrap());
    assert_eq!(a.mono.run, b.mono.run);
    assert!(b.mono.us > a.mono.us && b.utc_us > a.utc_us);
    assert_eq!(last.received_at.mono.run, b.mono.run);
    rig.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: build web and renderer bundle first"]
async fn editor_cef_begin_frame_identity_tracks_playback_and_first_seek_paint() {
    // A sustained, non-looping segment: sampling five frames must not depend on draining a
    // 500 ms fixture on a host concurrently building other worktrees. No deadline changes.
    let mut rig = Rig::with_playback_duration(10_000.0).await;
    rig.command(CommandKind::Seek {
        segment_id: "in".into(),
        time_ms: 250.0,
    })
    .await;
    let Event::EditorFrame { frame: first } =
        rig.event(|e| matches!(e, Event::EditorFrame { .. })).await
    else {
        unreachable!()
    };
    assert_eq!(first.segment_id, "in");
    assert_eq!(
        f64::from_bits(first.time_ms_bits),
        250.0,
        "first identified paint is the seek target"
    );
    rig.tree.send(Down::EditorCap { fps: 30 }).await.unwrap();
    rig.command(CommandKind::Play {
        segment_id: "step-1".into(),
    })
    .await;
    let mut sequence = first.frame_seq;
    let mut prior = None;
    for _ in 0..5 {
        let Event::EditorFrame { frame } = rig.event(|e| matches!(e, Event::EditorFrame { frame } if frame.segment_id == "step-1" && !frame.paused)).await else { unreachable!() };
        assert!(
            frame.frame_seq > sequence,
            "monotonic matched frame sequence"
        );
        sequence = frame.frame_seq;
        let time = f64::from_bits(frame.time_ms_bits);
        assert!(time.is_finite() && time >= 0.0);
        if let Some(prior) = prior {
            assert!(
                time > prior,
                "sampled playback time must strictly increase: {prior} -> {time}"
            );
        }
        prior = Some(time);
        assert_eq!((frame.width, frame.height), (1920, 1080));
    }
    rig.finish().await;
}

#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: build web and renderer bundle first"]
async fn editor_cef_transparent_first_seek_has_its_own_identified_paint() {
    let mut rig = Rig::new().await;
    rig.command(CommandKind::Seek {
        segment_id: "in".into(),
        time_ms: 0.0,
    })
    .await;
    let Event::EditorFrame { frame } = rig.event(|e| matches!(e, Event::EditorFrame { .. })).await
    else {
        unreachable!()
    };
    assert_eq!(frame.segment_id, "in");
    assert_eq!(
        f64::from_bits(frame.time_ms_bits),
        0.0,
        "transparent In start must not borrow a previous paint"
    );
    rig.finish().await;
}

#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: build web and renderer bundle first"]
async fn editor_cef_load_seek_play_pause_loop_capture_and_close() {
    let mut rig = Rig::new().await;
    let at = rig
        .command(CommandKind::Seek {
            segment_id: "in".into(),
            time_ms: 500.0,
        })
        .await;
    assert_eq!(at.observation.unwrap().time_ms, 500.0);
    let shown = rig.capture(1).await;
    rig.command(CommandKind::SetPresentation {
        lease_id: "fixture-lease".into(),
        document_revision: 0,
        edit_sequence: 1,
        draft_hash: "a".repeat(64),
        hidden_element_ids: vec!["bar".into()],
    })
    .await;
    let hidden = rig.capture(2).await;
    assert_ne!(
        hex_sha256(&shown),
        hex_sha256(&hidden),
        "presentation must change the actual lossless paint"
    );
    rig.command(CommandKind::SetPresentation {
        lease_id: "fixture-lease".into(),
        document_revision: 0,
        edit_sequence: 1,
        draft_hash: "a".repeat(64),
        hidden_element_ids: vec![],
    })
    .await;
    assert_eq!(
        shown,
        rig.capture(3).await,
        "same deterministic seek, same full paint"
    );
    rig.command(CommandKind::Loop { enabled: true }).await;
    rig.tree.send(Down::EditorCap { fps: 30 }).await.unwrap();
    let r = rig
        .command(CommandKind::Play {
            segment_id: "step-1".into(),
        })
        .await;
    assert!(!r.observation.unwrap().paused);
    let r = rig.command(CommandKind::Pause).await;
    let observation = r.observation.unwrap();
    assert!(observation.paused);
    assert!(observation.looping);
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(f) = rig.frames.borrow_and_update().clone() {
                assert_eq!((f.frame.width, f.frame.height), (960, 540));
                assert!(f.frame.jpeg.starts_with(&[0xff, 0xd8]));
                break;
            }
            rig.frames.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert!(
        rig.bus
            .info("fixture-lease")
            .unwrap()
            .page_errors
            .is_empty()
    );
    rig.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: build web and renderer bundle first"]
async fn editor_cef_hidden_cap_stops_frames_and_capture_resumes_when_visible() {
    let mut rig = Rig::new().await;
    rig.command(CommandKind::Seek {
        segment_id: "in".into(),
        time_ms: 500.0,
    })
    .await;
    rig.capture(1).await;
    rig.tree.send(Down::EditorCap { fps: 0 }).await.unwrap();
    rig.tree
        .send(Down::CaptureEditor { request: 2 })
        .await
        .unwrap();
    let failed = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let event = rig.events.recv().await.unwrap();
            if let Event::EditorCaptureFailed { request: 2, why } = event {
                break why;
            }
        }
    })
    .await
    .unwrap();
    assert!(failed.contains("painted nothing"), "{failed}");
    rig.frames.borrow_and_update();
    assert!(
        tokio::time::timeout(Duration::from_millis(300), rig.frames.changed())
            .await
            .is_err(),
        "hidden editor kept relaying"
    );
    rig.tree.send(Down::EditorCap { fps: 10 }).await.unwrap();
    rig.capture(3).await;
    rig.finish().await;
}
