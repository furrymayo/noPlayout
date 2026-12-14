//! E's actual editor process and SessionBus, with read-only diagnostics. No surrogate page.
use super::cef_designed::{self, check};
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
        session::{
            SessionBus, SessionDiagnostics,
            wire::{CommandKind, EditorCommand},
        },
    },
    health::ChildHealth,
    hostbus::wire::Method,
};
use noplayout_proto::{Down, EditorConfig, Event, MonitorConfig};
use serde_json::{Value, json};
use std::{
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

const SESSION: &str = "protocol-test-session";
#[derive(Clone)]
struct Pages {
    bus: SessionBus,
    host: PathBuf,
    package: PathBuf,
}
async fn socket(
    State(p): State<Pages>,
    RoutePath(session): RoutePath<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| p.bus.serve_socket(session, peer, socket))
}
async fn asset(
    State(p): State<Pages>,
    RoutePath((kind, asset)): RoutePath<(String, String)>,
) -> impl IntoResponse {
    let allowed = match kind.as_str() {
        "host" => ["editor.html", "editor.js"].contains(&asset.as_str()),
        "fixture" => [cef_designed::PROBE_URL_SUFFIX, "graphic.mjs"].contains(&asset.as_str()),
        _ => false,
    };
    if !allowed {
        return (
            axum::http::StatusCode::NOT_FOUND,
            [("content-type", "text/plain")],
            Vec::new(),
        );
    }
    let mime = if asset.ends_with(".html") {
        "text/html"
    } else if asset.ends_with(".json") {
        "application/json"
    } else {
        "text/javascript"
    };
    let dir = if kind == "host" { p.host } else { p.package };
    (
        axum::http::StatusCode::OK,
        [("content-type", mime)],
        std::fs::read(dir.join(asset)).expect("test asset"),
    )
}
struct Server(tokio::task::JoinHandle<()>);
struct Monitor(noplayout_core::monitor::Hub);
impl Drop for Monitor {
    fn drop(&mut self) {
        self.0.remove_channel(SESSION);
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn event(
    events: &mut tokio::sync::mpsc::UnboundedReceiver<Event>,
    predicate: impl Fn(&Event) -> bool,
) -> Result<Event, String> {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let e = events.recv().await.ok_or("editor event stream ended")?;
            match &e {
                Event::EditorFailed { why } | Event::EditorCaptureFailed { why, .. } => {
                    return Err(format!("real editor failed: {why}"));
                }
                Event::EditorTerminated { status } => {
                    return Err(format!("editor terminated: {status}"));
                }
                _ => {}
            }
            if predicate(&e) {
                return Ok(e);
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
async fn command(bus: &SessionBus, kind: CommandKind) -> Result<(), String> {
    let result = bus
        .command(
            SESSION,
            EditorCommand {
                instance_id: "graphic".into(),
                generation: 1,
                request_id: noplayout_core::new_token(),
                kind,
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    check(
        result.status_code == 200 && result.painted,
        format!("editor command: {result:?}"),
    )
}
async fn action(bus: &SessionBus, id: &str) -> Result<Value, String> {
    let result = bus
        .action(
            SESSION,
            "graphic",
            1,
            Method::CustomAction,
            json!({"id":id,"payload":{}}),
        )
        .await
        .map_err(|e| e.to_string())?;
    check(
        result.status_code == 200,
        format!("editor {id}: {result:?}"),
    )?;
    result
        .payload
        .ok_or_else(|| format!("editor {id}: no payload"))
}
async fn capture(
    tree: &children::ChildHandle,
    events: &mut tokio::sync::mpsc::UnboundedReceiver<Event>,
    request: u64,
) -> Result<Vec<u8>, String> {
    tree.send(Down::CaptureEditor { request })
        .await
        .map_err(|e| e.to_string())?;
    let Event::EditorCaptured {
        request: got,
        width,
        height,
        path,
        sha256,
    } = event(
        events,
        |e| matches!(e, Event::EditorCaptured { request:r, .. } if *r == request),
    )
    .await?
    else {
        unreachable!()
    };
    check(
        (got, width, height) == (request, 1920, 1080),
        "editor lossless capture identity",
    )?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    check(
        noplayout_core::editor::runtime::hex_sha256(&bytes) == sha256,
        "editor capture hash",
    )?;
    std::fs::remove_file(path).map_err(|e| e.to_string())?;
    Ok(bytes)
}
fn pixels(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .map_err(|e| e.to_string())?;
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("PNG output size unavailable")?
    ];
    let info = reader.next_frame(&mut pixels).map_err(|e| e.to_string())?;
    check(
        (info.width, info.height) == (1920, 1080),
        "decoded editor raster differs",
    )?;
    pixels.truncate(info.buffer_size());
    Ok(pixels)
}
async fn diagnostics(
    bus: &SessionBus,
    previous: Option<&SessionDiagnostics>,
) -> Result<SessionDiagnostics, String> {
    tokio::time::timeout(Duration::from_secs(13), async {
        loop {
            let d = bus
                .diagnostics(SESSION)
                .ok_or("private diagnostics missing")?;
            if d.sync_sent >= 1
                && d.last_beat.is_some()
                && previous.is_none_or(|p| {
                    d.sync_sent > p.sync_sent
                        && d.last_beat.as_ref().unwrap().n > p.last_beat.as_ref().unwrap().n
                })
            {
                return Ok(d);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

pub async fn exercise(root: &Path, host: &Path) -> Result<Value, String> {
    let package = root.join("editor-probe-package");
    cef_designed::write_probe_package(&package)?;
    let bus = SessionBus::default();
    bus.open(SESSION, 1, "protocol-page-test-only".into());
    let router = Router::new()
        .route("/ws/editor/{session}", get(socket))
        .route("/{kind}/{asset}", get(asset))
        .with_state(Pages {
            bus: bus.clone(),
            host: host.into(),
            package,
        });
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let _server = Server(tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    }));
    let bin = std::env::var_os("NOPLAYOUT_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| cef_designed::repo().join("target/debug"));
    let renderer = std::env::var_os(children::ENV_RENDERER)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                bin.join("noplayout-renderer.app/Contents/MacOS/noplayout-renderer")
            } else {
                bin.join(format!(
                    "noplayout-renderer{}",
                    std::env::consts::EXE_SUFFIX
                ))
            }
        });
    // Use the actual private monitor path, as the preview supervisor does. Its relay
    // worker also completes lossless PNG captures; monitor=None cannot exercise that.
    let monitor = Monitor(noplayout_core::monitor::Hub::new());
    let tap = monitor.0.listen(SESSION).map_err(|e| e.to_string())?;
    let tree = children::launch_within(
        Launch {
            kind: Kind::Renderer,
            exe: renderer,
            args: vec![
                "--role".into(),
                "editor".into(),
                "--cache-dir".into(),
                root.join("editor-cache").into_os_string(),
            ],
            output_format: None,
            env_remove: vec![],
            monitor: Some(tap),
        },
        Arc::new(RwLock::new(ChildHealth::starting())),
        Duration::from_secs(20),
    )
    .await
    .map_err(|e| e.to_string())?;
    let noplayout_proto::Hello::Renderer(hello) = &tree.hello else {
        return Err("private renderer hello missing".into());
    };
    monitor
        .0
        .set_preview_source(SESSION, Some(hello.token.clone()));
    OsPriority
        .lower(tree.pid.ok_or("editor pid missing")?)
        .map_err(|e| e.to_string())?;
    let mut events = tree.take_events().ok_or("editor event receiver missing")?;
    tree.send(Down::OpenEditor(EditorConfig {
        url: format!("http://{address}/host/editor.html?session={SESSION}"),
        width: 1920,
        height: 1080,
        page_inc: 1,
        page_token: "protocol-page-test-only".into(),
        cap_fps: 10,
        monitor: MonitorConfig {
            width: 960,
            height: 540,
            quality: 80,
            every_n: 1,
        },
    }))
    .await
    .map_err(|e| e.to_string())?;
    event(&mut events, |e| {
        matches!(e, Event::EditorLoaded { http_status: 200 })
    })
    .await?;
    tokio::time::timeout(Duration::from_secs(10), async {
        while !bus.info(SESSION).is_some_and(|s| s.page_connected) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    let loaded = bus.action(SESSION,"graphic",1,Method::Load,json!({"graphicUrl":format!("http://{address}/fixture/{}",cef_designed::PROBE_URL_SUFFIX),"data":{"a":200},"layer":1,"renderCharacteristics":{"resolution":{"width":1920,"height":1080},"frameRate":60000.0/1001.0}})).await.map_err(|e| e.to_string())?;
    check(
        loaded.status_code == 200,
        format!("private editor load: {loaded:?}"),
    )?;
    command(
        &bus,
        CommandKind::Seek {
            segment_id: "in".into(),
            time_ms: 0.0,
        },
    )
    .await?;
    let before_state = action(&bus, "v_noplayout_checkpoint").await?;
    let shown = capture(&tree, &mut events, 1).await?;
    command(
        &bus,
        CommandKind::SetPresentation {
            lease_id: SESSION.into(),
            document_revision: 0,
            edit_sequence: 1,
            draft_hash: "a".repeat(64),
            hidden_element_ids: vec!["bar-a".into()],
        },
    )
    .await?;
    let hidden = capture(&tree, &mut events, 2).await?;
    check(
        pixels(&shown)? != pixels(&hidden)?,
        "private eye toggle must change real decoded lossless pixels",
    )?;
    check(
        action(&bus, "v_noplayout_checkpoint").await? == before_state,
        "presentation must not change checkpoint state",
    )?;
    let first = diagnostics(&bus, None).await?;
    let blocked = bus
        .action(
            SESSION,
            "graphic",
            1,
            Method::CustomAction,
            json!({"id":"probe_block","payload":{}}),
        )
        .await
        .map_err(|e| e.to_string())?;
    check(blocked.status_code == 200, "private page throttle failed")?;
    let second = diagnostics(&bus, Some(&first)).await?;
    let beat = second.last_beat.as_ref().ok_or("private Beat missing")?;
    check(
        beat.raf_count > first.last_beat.as_ref().unwrap().raf_count,
        "private RAF did not advance across periodic sync",
    )?;
    check(
        beat.lag_ms.is_finite()
            && beat.lag_ms >= 0.0
            && second.peak_lag_ms >= beat.lag_ms
            && second.peak_lag_ms > 0.0,
        "private lag diagnostics invalid",
    )?;
    let a = first
        .last_sync
        .as_ref()
        .ok_or("first private sync missing")?;
    let b = second
        .last_sync
        .as_ref()
        .ok_or("second private sync missing")?;
    check(
        a.mono.run == b.mono.run && b.mono.us > a.mono.us && b.utc_us > a.utc_us,
        "private periodic sync did not advance",
    )?;
    let mut observed = action(&bus, "probe_observe_protocol").await?;
    check(
        observed["up"].as_array().is_some_and(|up| {
            up.iter().any(|v| {
                v["type"] == "Beat"
                    && v["n"].as_u64() == Some(beat.n)
                    && v["rafCount"].as_u64() == Some(beat.raf_count)
                    && v["lagMs"].as_f64() == Some(beat.lag_ms)
                    && v["lastAppliedSeq"].as_u64() == Some(beat.last_applied_seq)
            })
        }),
        "SessionBus diagnostics differ from the actual native Beat",
    )?;
    observed["diagnostics"] = json!({"syncSent":second.sync_sent,"lastSync":second.last_sync,"peakLagMs":second.peak_lag_ms,"lastBeat":{"n":beat.n,"rafCount":beat.raf_count,"lagMs":beat.lag_ms,"lastAppliedSeq":beat.last_applied_seq,"receivedAt":beat.received_at},"shownSha256":noplayout_core::editor::runtime::hex_sha256(&shown),"hiddenSha256":noplayout_core::editor::runtime::hex_sha256(&hidden)});
    check(
        bus.info(SESSION).is_some_and(|s| s.page_errors.is_empty()),
        "private editor page errors",
    )?;
    tree.send(Down::CloseEditor)
        .await
        .map_err(|e| e.to_string())?;
    event(&mut events, |e| matches!(e, Event::EditorClosed)).await?;
    check(
        tree.shutdown().await.map_err(|e| e.to_string())?.success(),
        "private editor clean shutdown",
    )?;
    bus.close(SESSION);
    Ok(observed)
}
