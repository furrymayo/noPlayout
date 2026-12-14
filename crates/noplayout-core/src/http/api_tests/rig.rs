//! The HTTP test rig: the playout rig (real bus actors, fake page answering results, real
//! files) behind the full engine router on a loopback socket, with a real settings store over
//! an in-memory `FaultFs` and no-op resources. `with_library()` serves the Basketball fixture
//! through the real library for the OGraf conformance walk.

use crate::http::{ApiState, ListenerStatus};
use crate::library::Library;
use crate::playout::tests::rig::{FakeGate, Rig, RigOptions, temp_dir};
use crate::playout::{Config, LibraryGraphics, Playout, PlayoutOptions};
use crate::settings::{
    RunningResources, Server, SettingsHandle, SettingsResources, SettingsStore, Step, StepError,
    fs::FaultFs,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;

/// Settings resources that accept every step without touching anything.
#[derive(Default)]
pub struct NoResources(RunningResources);
impl SettingsResources for NoResources {
    type Applied = ();
    fn running(&self) -> RunningResources {
        self.0.clone()
    }
    fn onair_count(&self, _: &str) -> usize {
        0
    }
    async fn apply(&mut self, step: Step) -> Result<(), StepError> {
        match step {
            Step::Listener(s) => self.0.listener = Some(s),
            Step::ChannelAdd(c) | Step::ChannelReconfigure(c) | Step::ChannelRestart(c) => {
                self.0.channels.insert(c.id.clone(), c);
            }
            Step::ChannelRemove(id) => {
                self.0.channels.remove(&id);
            }
            Step::RossTalk(r, _) => self.0.rosstalk = Some(r),
        }
        Ok(())
    }
    async fn undo(&mut self, _: ()) -> Result<(), StepError> {
        Ok(())
    }
    fn commit(&mut self, _: ()) {}
}

pub async fn settings_handle() -> SettingsHandle {
    let fs = FaultFs::default();
    let (h, _) = SettingsStore::open(
        PathBuf::from("profile"),
        Arc::new(fs),
        NoResources::default(),
    )
    .await
    .unwrap();
    h
}

pub struct HttpRig {
    pub rig: Rig,
    pub port: u16,
    pub state: Arc<ApiState>,
    pub settings: SettingsHandle,
    pub listener: tokio::sync::watch::Sender<ListenerStatus>,
    stop: Arc<Notify>,
}

impl HttpRig {
    /// Two channels with fake program pages, graphics from the playout rig's map source.
    pub async fn start() -> Self {
        let rig = Rig::start(RigOptions::default()).await;
        Self::serve(rig, None, None, true).await
    }

    /// Serve a playout rig the caller built (e.g. one without a program page).
    pub async fn serve_rig(rig: Rig) -> Self {
        Self::serve(rig, None, None, true).await
    }

    /// Two channels; the real library with four Basketball graphics imported.
    pub async fn with_library() -> Self {
        Self::with_library_graphics(&[
            "bball-scorebug",
            "bball-lower-third",
            "bball-matchup",
            "bball-ticker",
        ])
        .await
    }

    /// Two channels; import exactly the caller's Basketball fixture graphics.
    pub async fn with_library_graphics(graphics: &[&str]) -> Self {
        Self::with_library_graphics_and_editor(graphics, None).await
    }

    /// `with_library_graphics` plus the engine's editor document actor (the editor routes).
    pub async fn with_library_graphics_and_editor(
        graphics: &[&str],
        editor: Option<crate::editor::EditorHandle>,
    ) -> Self {
        Self::with_library_graphics_editor_and_playout(graphics, editor, true).await
    }

    /// `with_library_graphics_and_editor`; with `attach_playout` false the API has no playout
    /// service yet (the engine before playout is up), so no show is open to the editor routes.
    pub async fn with_library_graphics_editor_and_playout(
        graphics: &[&str],
        editor: Option<crate::editor::EditorHandle>,
        attach_playout: bool,
    ) -> Self {
        let dir = temp_dir("http-lib");
        let library = Library::open(dir.join("library")).unwrap();
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/basketball-ograf-package");
        for g in graphics {
            library.import_folder(&fixtures.join(g)).unwrap();
        }
        let time = crate::time::TimeSource::new();
        let bus = crate::hostbus::HostBus::start_with_library(
            &["1", "2"],
            time.clone(),
            None,
            None,
            Some(library.clone()),
        );
        let mut pages = BTreeMap::new();
        for ch in ["1", "2"] {
            pages.insert(ch.to_owned(), Rig::program_page(&bus, ch).await);
        }
        let gate = Arc::new(FakeGate::for_bus(bus.clone()));
        let health = crate::health::HealthState::new();
        let handle = Playout::start(Config {
            time,
            data: dir.clone(),
            fs: Arc::new(crate::settings::fs::RealFs),
            bus: bus.clone(),
            gate: gate.clone(),
            graphics: Arc::new(LibraryGraphics::new(library.clone())),
            health: health.clone(),
            options: PlayoutOptions::default(),
        })
        .await;
        let rig = Rig {
            dir,
            bus,
            gate,
            health,
            handle,
            pages,
        };
        Self::serve(rig, Some(library), editor, attach_playout).await
    }

    async fn serve(
        rig: Rig,
        library: Option<Library>,
        editor: Option<crate::editor::EditorHandle>,
        attach_playout: bool,
    ) -> Self {
        let settings = settings_handle().await;
        // Like the engine: the editor document actor lives under `<data>/editor`.
        let editor = match editor {
            Some(editor) => Some(editor),
            None => crate::editor::EditorHandle::open(
                rig.dir.join("editor"),
                Arc::new(crate::settings::fs::RealFs),
            )
            .await
            .ok(),
        };
        // Like the engine: Save is mounted whenever the editor and library exist (ADR 0159);
        // without an editor renderer its capture refuses, so Save fails closed here too.
        let saver = match (&editor, &library) {
            (Some(editor), Some(library)) => Some(Arc::new(crate::editor::save::Saver::new(
                editor.clone(),
                library.clone(),
                rig.dir.join("editor").join("staging"),
                crate::editor::runtime::RuntimeArtifact::embedded(),
                Arc::new(crate::editor::save::NoThumbnailer),
                Arc::new(std::sync::OnceLock::new()),
            ))),
            _ => None,
        };
        // Like the engine: the preview lease routes are mounted with the editor (ADR 0145).
        // No lease is started by these tests unless they say so; the renderer path is the
        // rig's own and does not exist, so a Start would end `failed`, never touch a channel.
        let preview = editor.as_ref().map(|_| {
            crate::editor::preview::PreviewHandle::start(
                crate::editor::preview::PreviewConfig::new(
                    rig.dir.join("no-renderer"),
                    rig.dir.join("cef-cache").join("editor"),
                ),
                Box::new(crate::editor::preview::SysinfoMeter::default()),
                Arc::new(crate::editor::preview::OsPriority),
                rig.health.clone(),
            )
        });
        let references = editor.as_ref().map(|_| {
            crate::editor::references::ReferenceStore::open(
                &rig.dir.join("editor"),
                Arc::new(crate::settings::fs::RealFs),
            )
            .unwrap()
        });
        let (listener, listener_rx) = tokio::sync::watch::channel(ListenerStatus::Listening {
            port: 8686,
            scope: crate::settings::Scope::Anyone,
        });
        let state = Arc::new(ApiState {
            health: rig.health.clone(),
            library: library.clone(),
            token: crate::token::LaunchToken::fixed(Some("launch_token_111".into())),
            hostbus: Some(rig.bus.clone()),
            listener: Some(listener_rx),
            data: Some(rig.dir.clone()),
            editor,
            saver,
            preview,
            references,
            ..ApiState::default()
        });
        if attach_playout {
            let _ = state.playout.set(rig.handle.clone());
        }
        let _ = state.settings.set(settings.clone());
        let socket = crate::http::bind(0).await.unwrap();
        let port = socket.local_addr().unwrap().port();
        let stop = Arc::new(Notify::new());
        tokio::spawn(crate::http::serve_router(
            socket,
            crate::http::router_with_settings(state.clone()),
            stop.clone(),
        ));
        Self {
            rig,
            port,
            state,
            settings,
            listener,
            stop,
        }
    }

    pub fn addr(&self) -> SocketAddr {
        (std::net::Ipv4Addr::LOCALHOST, self.port).into()
    }

    pub async fn req(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        request(self.addr(), method, path, &[], body).await
    }

    pub async fn get(&self, path: &str) -> Reply {
        self.req("GET", path, None).await
    }

    pub async fn post(&self, path: &str, body: Option<Value>) -> Reply {
        self.req("POST", path, body).await
    }
}

impl Drop for HttpRig {
    fn drop(&mut self) {
        self.stop.notify_one();
    }
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: String,
    pub body: Value,
    pub raw: String,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<String> {
        self.headers.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
        })
    }
    pub fn is_problem(&self) -> bool {
        self.header("content-type")
            .is_some_and(|c| c.starts_with("application/problem+json"))
    }
    pub fn title(&self) -> &str {
        self.body["title"].as_str().unwrap_or("")
    }
}

/// One HTTP/1.1 request over a fresh connection. Retried once when the connection fails before
/// any reply byte arrived (connect refused, reset, EOF: ~1000 one-shot sockets per test run
/// put the loopback backlog under pressure; review R-E finding 7).
pub async fn request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> Reply {
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let mut extra = String::new();
    for (k, v) in headers {
        extra.push_str(&format!("{k}: {v}\r\n"));
    }
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}\r\n",
        body.len()
    );
    exchange_with_retry(addr, method, path, &head, body.as_bytes()).await
}

async fn exchange_with_retry(
    addr: SocketAddr,
    method: &str,
    path: &str,
    head: &str,
    body: &[u8],
) -> Reply {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        match exchange(addr, head, &[body]).await {
            Ok(reply) => reply,
            Err(first) => {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                exchange(addr, head, &[body]).await.unwrap_or_else(|e| {
                    panic!("{method} {path}: no reply twice: {first}; then {e}")
                })
            }
        }
    })
    .await
    .expect("HTTP request bounded")
}

/// Write `head` then each part of `parts` as its own write (a short pause between parts), read
/// the whole reply. `Err` is a connection-level failure before any reply byte.
pub async fn exchange(addr: SocketAddr, head: &str, parts: &[&[u8]]) -> Result<Reply, String> {
    let mut stream = tokio::net::TcpStream::connect(addr)
        .await
        .map_err(|e| format!("connect: {e}"))?;
    stream
        .write_all(head.as_bytes())
        .await
        .map_err(|e| format!("write head: {e}"))?;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        stream
            .write_all(part)
            .await
            .map_err(|e| format!("write part {i}: {e}"))?;
    }
    let mut bytes = Vec::new();
    if let Err(e) = stream.read_to_end(&mut bytes).await
        && bytes.is_empty()
    {
        return Err(format!("read: {e}"));
    }
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let (head, raw) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| format!("empty reply ({} bytes)", bytes.len()))?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("no status line: {head:?}"))?;
    let raw = if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        dechunk(raw)
    } else {
        raw.to_owned()
    };
    Ok(Reply {
        status,
        headers: head.to_owned(),
        body: serde_json::from_str(&raw).unwrap_or(Value::Null),
        raw,
    })
}

fn dechunk(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some((size, after)) = rest.split_once("\r\n") {
        let Ok(n) = usize::from_str_radix(size.trim(), 16) else {
            break;
        };
        if n == 0 {
            break;
        }
        out.push_str(&after[..n.min(after.len())]);
        rest = after.get(n + 2..).unwrap_or("");
    }
    out
}

/// A raw multipart body with one `file` field.
pub fn multipart(file_name: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "np-boundary-7MA4YWxkTrZu0gW";
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: application/zip\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

/// A request with a raw body and content type (the library import).
pub async fn request_raw(
    addr: SocketAddr,
    method: &str,
    path: &str,
    content_type: &str,
    body: &[u8],
) -> Reply {
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    exchange_with_retry(addr, method, path, &head, body).await
}

/// A JSON request whose body arrives in two writes (the second after a pause), with no retry:
/// what a slow client over Wi-Fi does, and the shape that exposed unread bodies (finding 7).
pub async fn request_split(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: &[u8],
) -> Result<Reply, String> {
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let (a, b) = body.split_at(body.len() / 2);
    tokio::time::timeout(
        std::time::Duration::from_secs(30),
        exchange(addr, &head, &[a, b]),
    )
    .await
    .map_err(|_| "timed out".to_owned())?
}

pub fn ids_of(reply: &Reply, key: &str) -> Vec<String> {
    reply.body[key]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v["id"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

pub fn server(port: u16, scope: crate::settings::Scope, token: Option<&str>) -> Server {
    Server {
        port,
        scope,
        access_token: token.map(str::to_owned),
    }
}
