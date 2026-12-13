//! Transactional listener acquisition (PLAN §2.11). The engine installs the merged router
//! after opening settings; already-bound sockets wait for it, breaking the startup cycle.
use crate::settings::{Problem, Scope, Server, StepError};
use axum::{
    Router,
    extract::{ConnectInfo, Request, State},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{Arc, RwLock},
};
use tokio::{sync::watch, task::JoinHandle};

#[derive(Clone)]
pub struct RouterPublisher(watch::Sender<Option<Router>>);
impl RouterPublisher {
    /// Install exactly once, including all user routes and the original internal router.
    pub fn set_router(&self, router: Router) {
        assert!(
            self.0.send_replace(Some(router)).is_none(),
            "router already installed"
        );
    }
}
pub struct RebindableServer {
    current: Option<Bound>,
    router: watch::Receiver<Option<Router>>,
    /// The launch token (ADR 0136 §2, persistent and rotatable); from a loopback peer it
    /// satisfies the user access-token gate (ADR 0115). Never granted to LAN peers here.
    token: Arc<crate::token::LaunchToken>,
    /// What Health reports under `listener` (ADR 0125 §8).
    status: watch::Sender<ListenerStatus>,
    /// Health's remote-control counters (GAP-H5), fed by every gate this server binds.
    remote: Option<Arc<crate::health::RemoteStats>>,
    /// Opt-in rig ownership of a successful suggestion until the repaired apply.
    #[cfg(test)]
    reserved_suggestion: Option<std::sync::Mutex<Vec<tokio::net::TcpListener>>>,
}

/// The public listener as Health reports it (`listener`, ADR 0125 §8). `Failed` is the
/// startup outcome when the configured port is held by another program: the engine keeps
/// running without a public listener and the app reaches it through the private loopback
/// origin, so the operator can pick `suggestedPort` in Settings → Remote control (UI.md §4).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ListenerStatus {
    /// No public listener has been asked for yet.
    Starting,
    Listening {
        port: u16,
        #[schema(value_type = String)]
        scope: Scope,
    },
    Failed {
        port: u16,
        #[schema(value_type = String)]
        scope: Scope,
        /// UI.md §4 words ("Port 8686 is already used by another program.").
        reason: String,
        /// The next free port above the configured one, probed and released, not bound.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schema(rename = "suggestedPort")]
        suggested_port: Option<u16>,
    },
}

/// How many ports above the configured one `suggest_port` probes.
const SUGGEST_PROBE_SPAN: u16 = 200;

/// The next free port above `config.port` for the same scope: probed by binding and released
/// at once, never kept. `None` when nothing within the span binds. "This computer only" probes
/// both loopback sides, as the real bind does (`localhost_set`; R-E finding 11).
pub async fn suggest_port(config: &Server) -> Option<u16> {
    suggested_listeners(config).await.map(|(port, _)| port)
}

/// Keep ownership until the caller has observed the successful probe. Production
/// drops it immediately; the test rig can transfer it without an unreserved gap.
async fn suggested_listeners(config: &Server) -> Option<(u16, Vec<tokio::net::TcpListener>)> {
    let mut port = config.port;
    for _ in 0..SUGGEST_PROBE_SPAN {
        port = port.checked_add(1)?;
        let listeners = if local(config.scope) {
            let v4 = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await;
            let v6 = tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await;
            localhost_set(v4, v6)
        } else {
            tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
                .await
                .map(|listener| vec![listener])
        };
        if let Ok(listeners) = listeners {
            return Some((port, listeners));
        }
    }
    None
}
struct Bound {
    config: Server,
    policy: Arc<RwLock<Server>>,
    tasks: Vec<JoinHandle<()>>,
}
impl Drop for Bound {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}
impl Bound {
    async fn stop(mut self) {
        for task in &self.tasks {
            task.abort();
        }
        for task in self.tasks.drain(..) {
            let _ = task.await;
        }
    }
    fn policy(&mut self, config: Server) {
        *self.policy.write().expect("listener policy") = config.clone();
        self.config = config;
    }
}
pub struct ListenerApplied {
    previous: Previous,
}
enum Previous {
    Policy(Server),
    Socket {
        held: Option<Bound>,
        restore: Option<Server>,
    },
    /// Startup tolerated a failed bind (ADR 0125 §8): nothing to undo or commit.
    Unbound,
}
impl RebindableServer {
    pub fn new() -> (Self, RouterPublisher) {
        Self::with_token(crate::token::LaunchToken::fixed(None))
    }
    pub fn with_token(token: Arc<crate::token::LaunchToken>) -> (Self, RouterPublisher) {
        let (tx, rx) = watch::channel(None);
        (
            Self {
                current: None,
                router: rx,
                token,
                status: watch::channel(ListenerStatus::Starting).0,
                remote: None,
                #[cfg(test)]
                reserved_suggestion: None,
            },
            RouterPublisher(tx),
        )
    }
    /// Count this listener's requests in Health's `remote` block (GAP-H5).
    pub fn with_remote_stats(mut self, remote: Arc<crate::health::RemoteStats>) -> Self {
        self.remote = Some(remote);
        self
    }
    pub fn config(&self) -> Option<Server> {
        self.current.as_ref().map(|b| b.config.clone())
    }
    /// Health's `listener` block follows this.
    pub fn status(&self) -> watch::Receiver<ListenerStatus> {
        self.status.subscribe()
    }
    fn publish_status(&self, failed: Option<(Server, String, Option<u16>)>) {
        let status = match (&self.current, failed) {
            (Some(bound), _) => ListenerStatus::Listening {
                port: bound.config.port,
                scope: bound.config.scope,
            },
            (None, Some((config, reason, suggested_port))) => ListenerStatus::Failed {
                port: config.port,
                scope: config.scope,
                reason,
                suggested_port,
            },
            (None, None) => ListenerStatus::Starting,
        };
        self.status.send_if_modified(|s| {
            if *s == status {
                false
            } else {
                *s = status;
                true
            }
        });
    }
    /// Before the router is published the engine is still starting (ADR 0121 §7 installs it
    /// right after settings startup), so a failed bind is tolerated there (ADR 0125 §8).
    fn starting(&self) -> bool {
        self.router.borrow().is_none()
    }
    pub async fn apply(&mut self, config: Server) -> Result<ListenerApplied, StepError> {
        let result = self.apply_inner(config.clone()).await;
        match &result {
            Ok(_) => self.publish_status(None),
            Err(e) if self.starting() && self.current.is_none() => {
                // Startup: keep running without a public listener; the operator fixes the port
                // through the private origin. Health names the reason and a free port.
                tracing::error!(port = config.port, reason = %e.message, "public listener not started; the engine runs without it");
                #[cfg(not(test))]
                let suggested = suggest_port(&config).await;
                #[cfg(test)]
                let suggested = if let Some(held) = &self.reserved_suggestion {
                    suggested_listeners(&config).await.map(|(port, listeners)| {
                        *held.lock().unwrap() = listeners;
                        port
                    })
                } else {
                    suggest_port(&config).await
                };
                self.publish_status(Some((config, e.message.clone(), suggested)));
                return Ok(ListenerApplied {
                    previous: Previous::Unbound,
                });
            }
            Err(_) => {}
        }
        result
    }
    async fn apply_inner(&mut self, config: Server) -> Result<ListenerApplied, StepError> {
        let old = self.config();
        if old
            .as_ref()
            .is_some_and(|old| old.port == config.port && local(old.scope) == local(config.scope))
        {
            self.current.as_mut().expect("bound").policy(config);
            return Ok(ListenerApplied {
                previous: Previous::Policy(old.expect("bound")),
            });
        }
        // A wildcard and loopback bind on the SAME port overlap. The OS cannot hold both.
        // Stop only the accept tasks (existing requests are separate axum tasks), then bind;
        // retain the config as an undo and restore it if acquisition fails. Port changes do
        // not take this path: the old socket stays open until commit + 2 seconds.
        let restore = old.filter(|old| old.port == config.port);
        let held = self.current.take();
        let held = if restore.is_some() {
            if let Some(old) = held {
                old.stop().await;
            }
            None
        } else {
            held
        };
        match self.bind(config).await {
            Ok(bound) => {
                self.current = Some(bound);
                Ok(ListenerApplied {
                    previous: Previous::Socket { held, restore },
                })
            }
            Err(error) => {
                self.current = held;
                if let Some(old) = restore {
                    match self.bind(old).await {
                        Ok(bound) => self.current = Some(bound),
                        Err(undo) => {
                            tracing::error!(error = %undo.message, "old HTTP listener could not be restored");
                            return Err(format!(
                                "{} The old listener couldn't be restored.",
                                error.message
                            )
                            .into());
                        }
                    }
                }
                Err(error)
            }
        }
    }
    pub async fn undo(&mut self, applied: ListenerApplied) -> Result<(), StepError> {
        match applied.previous {
            Previous::Policy(old) => self.current.as_mut().expect("bound").policy(old),
            Previous::Socket { held, restore } => {
                if let Some(new) = self.current.take() {
                    new.stop().await;
                }
                self.current = held;
                if let Some(old) = restore {
                    self.current = Some(self.bind(old).await?);
                }
            }
            Previous::Unbound => {}
        }
        self.publish_status(None);
        Ok(())
    }
    pub fn commit(&mut self, applied: ListenerApplied) {
        if let Previous::Socket {
            held: Some(old), ..
        } = applied.previous
        {
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                old.stop().await;
            });
        }
    }
    pub async fn shutdown(&mut self) {
        if let Some(bound) = self.current.take() {
            bound.stop().await;
        }
        self.publish_status(None);
    }
    // Acquire the whole set before spawning anything: an IPv6 failure never leaks IPv4.
    async fn acquire_listeners(
        &self,
        config: &Server,
    ) -> std::io::Result<Vec<tokio::net::TcpListener>> {
        #[cfg(test)]
        if let Some(held) = &self.reserved_suggestion {
            let mut held = held.lock().unwrap();
            if held
                .first()
                .is_some_and(|l| l.local_addr().unwrap().port() == config.port)
            {
                return Ok(std::mem::take(&mut *held));
            }
        }
        if local(config.scope) {
            let v4 = bind_tcp((Ipv4Addr::LOCALHOST, config.port).into()).await;
            let v6 = bind_tcp((Ipv6Addr::LOCALHOST, config.port).into()).await;
            localhost_set(v4, v6)
        } else {
            bind_tcp((Ipv4Addr::UNSPECIFIED, config.port).into())
                .await
                .map(|listener| vec![listener])
        }
    }
    async fn bind(&self, config: Server) -> Result<Bound, StepError> {
        let plain = |e: &std::io::Error| {
            tracing::error!(port = config.port, error = %e, "HTTP listener bind failed");
            StepError::from(if e.kind() == std::io::ErrorKind::AddrInUse {
                format!("Port {} is already used by another program.", config.port)
            } else {
                "Couldn't start the remote control listener.".into()
            })
        };
        let listeners = self
            .acquire_listeners(&config)
            .await
            .map_err(|e| plain(&e))?;
        let policy = Arc::new(RwLock::new(config.clone()));
        let mut tasks = Vec::new();
        for listener in listeners {
            let gate = Gate::new(
                policy.clone(),
                self.token.clone(),
                None,
                self.remote.clone(),
            );
            let mut router = self.router.clone();
            tasks.push(tokio::spawn(async move {
                let app = loop {
                    let app = router.borrow_and_update().clone();
                    if let Some(app) = app {
                        break app;
                    }
                    if router.changed().await.is_err() {
                        return;
                    }
                };
                let app = app.layer(middleware::from_fn_with_state(gate, gate_request));
                if let Err(e) = axum::serve(
                    listener,
                    app.into_make_service_with_connect_info::<SocketAddr>(),
                )
                .await
                {
                    tracing::error!(error = %e, "HTTP listener stopped");
                }
            }));
        }
        Ok(Bound {
            config,
            policy,
            tasks,
        })
    }
}
fn local(scope: Scope) -> bool {
    scope == Scope::Localhost
}
/// The public listener's bind. Under `cfg(test)` a socket the test rig reserved for this exact
/// address (`crate::test_ports`) is taken over instead, so no free-port gap opens.
async fn bind_tcp(addr: SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    #[cfg(test)]
    if let Some(held) = crate::test_ports::take_tcp(addr) {
        return held;
    }
    tokio::net::TcpListener::bind(addr).await
}
/// "This computer only" binds IPv4 and IPv6 loopback as one set. A host without IPv6
/// (`AddrNotAvailable`/`Unsupported` on `::1`) still gets the scope on IPv4 alone, with a
/// warning; any other `::1` failure, or an IPv4 failure, fails the set (R1-4, ADR 0115).
fn localhost_set<L>(v4: std::io::Result<L>, v6: std::io::Result<L>) -> std::io::Result<Vec<L>> {
    let v4 = v4?;
    match v6 {
        Ok(v6) => Ok(vec![v4, v6]),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::AddrNotAvailable | std::io::ErrorKind::Unsupported
            ) =>
        {
            tracing::warn!(error = %e, "IPv6 loopback is not available; this computer only binds IPv4 loopback");
            Ok(vec![v4])
        }
        Err(e) => Err(e),
    }
}
impl Scope {
    pub fn allows(self, ip: IpAddr) -> bool {
        let ip = match ip {
            IpAddr::V6(v) => v.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
            _ => ip,
        };
        match self {
            Self::Anyone => true,
            Self::Localhost => ip.is_loopback(),
            Self::Lan => match ip {
                IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
                IpAddr::V6(v) => {
                    v.is_loopback()
                        || (v.segments()[0] & 0xfe00 == 0xfc00)
                        || (v.segments()[0] & 0xffc0 == 0xfe80)
                }
            },
        }
    }
}
/// `NOPLAYOUT_DEV_ORIGIN` (ADR 0136 §4): one exact origin, e.g. `http://localhost:5173`, that
/// the gate admits for state-changing requests and CORS answers, for the vite dev loop. Unset
/// by default, read once; never set by the kit or the app. The engine logs it at warn on start.
pub const ENV_DEV_ORIGIN: &str = "NOPLAYOUT_DEV_ORIGIN";

/// The development origin, read once from the environment (`None` when unset, empty or not an
/// origin).
pub fn dev_origin() -> Option<&'static str> {
    static ORIGIN: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ORIGIN
        .get_or_init(|| {
            std::env::var(ENV_DEV_ORIGIN)
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty() && parse_origin(s).is_some())
        })
        .as_deref()
}

/// The packaged app's webview origin, exactly as Tauri v2 serializes it on this platform:
/// `tauri://localhost` on macOS and Linux, `http://tauri.localhost` on Windows (Tauri's
/// default without `useHttpsScheme`, which this app does not set). ONE origin, compared whole:
/// no other port (`tauri://localhost:9999`), scheme alias (`https://tauri.localhost`) or the
/// other platform's form (review t_5862947a R2: a real page served by a local server at
/// `http://tauri.localhost:<port>` sends that origin itself).
#[cfg(not(windows))]
pub(crate) const PACKAGED_APP_ORIGIN: &str = "tauri://localhost";
#[cfg(windows)]
pub(crate) const PACKAGED_APP_ORIGIN: &str = "http://tauri.localhost";

/// `origin` (an `Origin` header value) is the packaged app's own webview
/// ([`PACKAGED_APP_ORIGIN`]; ASCII case-insensitive, as the dev origin is).
fn packaged_app_origin(origin: &str) -> bool {
    origin.trim().eq_ignore_ascii_case(PACKAGED_APP_ORIGIN)
}

/// The app origins (ADR 0125 §8, ADR 0136 §5, common-ui §2): the packaged webview
/// ([`PACKAGED_APP_ORIGIN`], exactly) and the development origin when set (exact scheme, host
/// and port). The ONE allow-list the gate's cross-origin rule and the CORS answers share
/// (there are not two lists). Only the packaged origin is also admitted ahead of the
/// cross-site rule (`refuse_origin`); the development origin is not.
fn app_origin(origin: &str, dev: Option<&str>) -> bool {
    packaged_app_origin(origin)
        || parse_origin(origin)
            .zip(dev.and_then(parse_origin))
            .is_some_and(|(o, d)| d.scheme == o.scheme && d.host == o.host && d.port == o.port)
}

/// The request's `Origin` when it is an app origin: the value CORS echoes (GAP-E10). Any other
/// origin, or none, gets no CORS headers at all (the browser then refuses to read the answer).
pub(crate) fn cors_origin(request: &Request, dev: Option<&str>) -> Option<String> {
    let origin = request
        .headers()
        .get(axum::http::header::ORIGIN)?
        .to_str()
        .ok()?
        .trim();
    app_origin(origin, dev).then(|| origin.to_owned())
}

const CORS_ALLOW_METHODS: &str = "GET, POST, PUT, PATCH, DELETE";
const CORS_ALLOW_HEADERS: &str = "content-type, x-noplayout-token, if-match, authorization";
const CORS_EXPOSE_HEADERS: &str = "etag, retry-after";
/// Browsers may cache a preflight this long (seconds).
const CORS_MAX_AGE: &str = "600";

/// The CORS headers every answer to an app origin carries: the origin echoed, the headers a
/// client reads (`ETag`, `Retry-After`), `Vary: Origin`.
fn with_cors(mut response: Response, origin: Option<&str>) -> Response {
    let Some(origin) = origin.and_then(|o| axum::http::HeaderValue::from_str(o).ok()) else {
        return response;
    };
    let h = response.headers_mut();
    h.insert(axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
    h.insert(
        axum::http::header::ACCESS_CONTROL_EXPOSE_HEADERS,
        axum::http::HeaderValue::from_static(CORS_EXPOSE_HEADERS),
    );
    h.insert(
        axum::http::header::VARY,
        axum::http::HeaderValue::from_static("origin"),
    );
    response
}

/// A CORS preflight (`OPTIONS` from an app origin): 204 with the methods and headers the UI
/// uses. Answered before the scope/token check, since a preflight carries no credentials.
fn preflight(origin: &str) -> Response {
    let mut response = axum::http::StatusCode::NO_CONTENT.into_response();
    let h = response.headers_mut();
    h.insert(
        axum::http::header::ACCESS_CONTROL_ALLOW_METHODS,
        axum::http::HeaderValue::from_static(CORS_ALLOW_METHODS),
    );
    h.insert(
        axum::http::header::ACCESS_CONTROL_ALLOW_HEADERS,
        axum::http::HeaderValue::from_static(CORS_ALLOW_HEADERS),
    );
    h.insert(
        axum::http::header::ACCESS_CONTROL_MAX_AGE,
        axum::http::HeaderValue::from_static(CORS_MAX_AGE),
    );
    with_cors(response, Some(origin))
}

/// Words UI.md rev 4 has none for (the gate's problems keep ADR 0115's shape: the message in
/// `detail`).
pub(crate) mod gate_wording {
    /// A state-changing request from a page that is not the app or the engine's own UI.
    pub const ORIGIN_REFUSED: &str = "This page isn't allowed to control noPlayout."; // WORDING: Usopp to confirm
    /// A request whose `Host` names something this engine does not answer for (DNS rebinding).
    pub const HOST_REFUSED: &str = "This address isn't noPlayout's."; // WORDING: Usopp to confirm
}

/// Refused origins are logged once per origin per minute; the table holds this many.
const ORIGIN_LOG_CAP: usize = 64;

/// When each refused origin was last logged (origin only, never a URI or token).
#[derive(Default)]
struct OriginLog {
    seen: std::collections::HashMap<String, std::time::Instant>,
}
impl OriginLog {
    /// `true` when `origin` should be logged now.
    fn note(&mut self, origin: &str, now: std::time::Instant) -> bool {
        const WINDOW: std::time::Duration = std::time::Duration::from_secs(60);
        if self
            .seen
            .get(origin)
            .is_some_and(|t| now.duration_since(*t) < WINDOW)
        {
            return false;
        }
        if self.seen.len() >= ORIGIN_LOG_CAP && !self.seen.contains_key(origin) {
            self.seen.retain(|_, t| now.duration_since(*t) < WINDOW);
            if self.seen.len() >= ORIGIN_LOG_CAP
                && let Some(oldest) = self
                    .seen
                    .iter()
                    .min_by_key(|(_, t)| **t)
                    .map(|(o, _)| o.clone())
            {
                self.seen.remove(&oldest);
            }
        }
        self.seen.insert(origin.to_owned(), now);
        true
    }
    #[cfg(test)]
    fn len(&self) -> usize {
        self.seen.len()
    }
}

/// The gate's state: the live policy of this bind, the per-launch UI token, and (on the
/// engine's private loopback origin) that origin's port, so a renderer page's own origin is
/// told apart from the public one.
#[derive(Clone)]
struct Gate {
    policy: Arc<RwLock<Server>>,
    token: Arc<crate::token::LaunchToken>,
    private_port: Option<u16>,
    refused: Arc<std::sync::Mutex<OriginLog>>,
    /// Health's remote-control counters (GAP-H5); `None` in tests without Health.
    remote: Option<Arc<crate::health::RemoteStats>>,
}

impl Gate {
    fn new(
        policy: Arc<RwLock<Server>>,
        token: Arc<crate::token::LaunchToken>,
        private_port: Option<u16>,
        remote: Option<Arc<crate::health::RemoteStats>>,
    ) -> Self {
        Self {
            policy,
            token,
            private_port,
            refused: Arc::default(),
            remote,
        }
    }
}

/// Wrap `router` in the same gate the public listener applies (scope, token, cross-origin and
/// Host rules), following a policy the caller updates: the engine's private loopback origin
/// serves the user routes behind the document's access token too (ADR 0125 §8). `private_port`
/// is that origin's port: a request whose `Origin` is that origin comes from a page the
/// renderer loaded (an OGraf graphic) unless it carries the launch token (the app relay).
pub fn gated(
    router: Router,
    policy: Arc<RwLock<Server>>,
    token: Arc<crate::token::LaunchToken>,
    private_port: u16,
    remote: Option<Arc<crate::health::RemoteStats>>,
) -> Router {
    router.layer(middleware::from_fn_with_state(
        Gate::new(policy, token, Some(private_port), remote),
        gate_request,
    ))
}
async fn gate_request(
    State(gate): State<Gate>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut request: Request,
    next: Next,
) -> Response {
    let config = gate.policy.read().expect("listener policy").clone();
    // Pair the admitted credential with its generation before any await, including upgrade.
    let (launch, generation) = gate.token.admission();
    // GAP-H5: every gated request counts; a state-changing one from another computer is the
    // "last command" (method and path only: never the query string, which may carry a token).
    if let Some(remote) = &gate.remote {
        remote.note_request(std::time::Instant::now());
        if !peer.ip().is_loopback()
            && state_changing(request.method())
            && request.method() != axum::http::Method::OPTIONS
        {
            remote.note_command(format!("{} {}", request.method(), request.uri().path()));
        }
    }
    if !peer.ip().is_loopback() && state_changing(request.method()) {
        tracing::info!(source = %peer, method = %request.method(), "state-changing HTTP request");
    }
    // GAP-E10: an app origin gets CORS answers; every other origin gets none.
    let dev = dev_origin();
    let cors = cors_origin(&request, dev);
    if let Some((problem, origin)) = refuse_origin(
        &config,
        launch.as_deref(),
        gate.private_port,
        peer.ip(),
        &request,
        dev,
    ) {
        if let Some(origin) = origin
            && gate
                .refused
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .note(&origin, std::time::Instant::now())
        {
            tracing::warn!(%origin, "cross-origin state-changing request refused");
        }
        return with_cors(problem.into_response(), cors.as_deref());
    }
    if request.method() == axum::http::Method::OPTIONS
        && let Some(origin) = cors.as_deref()
    {
        return preflight(origin);
    }
    let response = match refuse(&config, launch.as_deref(), peer.ip(), &request) {
        Some(problem) => problem.into_response(),
        None => {
            let credential =
                if peer.ip().is_loopback() && presents_launch_token(&request, launch.as_deref()) {
                    super::SocketCredential::Launch(generation)
                } else if config.access_token.is_some() {
                    super::SocketCredential::User
                } else {
                    super::SocketCredential::Scope
                };
            request.extensions_mut().insert(credential);
            next.run(request).await
        }
    };
    with_cors(response, cors.as_deref())
}

fn state_changing(method: &axum::http::Method) -> bool {
    !matches!(
        *method,
        axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::OPTIONS
    )
}

/// The browser rules (ADR 0125 §8, review R-E findings 1 and 6): `None` admits.
///
/// Every request: `Host` (or the URI's authority) must be an IP literal, `localhost`, the OS
/// host name or `<hostname>.local`, any port; anything else is a DNS-rebinding read and is
/// refused. State-changing methods: no `Origin` is fine (curl, Companion, RossTalk bridges);
/// `Sec-Fetch-Site: cross-site` is refused except from the packaged app's exact origin
/// ([`PACKAGED_APP_ORIGIN`], admitted first); the app origins (`app_origin`: that origin plus
/// the development origin `dev`, which is NOT admitted cross-site) and the engine's own public
/// origins (`http`, a loopback name or
/// the address the request reached, the public port) are admitted; the private renderer origin is admitted only with the launch token from loopback
/// (the app relay has it, graphics running in CEF do not); anything else is refused. The
/// refused origin is returned for the throttled log.
pub(crate) fn refuse_origin(
    config: &Server,
    ui_token: Option<&str>,
    private_port: Option<u16>,
    peer: IpAddr,
    request: &Request,
    dev: Option<&str>,
) -> Option<(Problem, Option<String>)> {
    let refused = |detail: &str, origin: Option<String>| {
        Some((Problem::new(403, detail, serde_json::json!({})), origin))
    };
    let Some(host) = request_host(request).filter(|h| host_allowed(h)) else {
        tracing::warn!(source = %peer, "HTTP request for a host that is not this engine refused");
        return refused(gate_wording::HOST_REFUSED, None);
    };
    if !state_changing(request.method()) {
        return None;
    }
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
    };
    // The packaged app's own webview first: WKWebView sends `Sec-Fetch-Site: cross-site` for
    // every request from `tauri://localhost` to the engine (another scheme is another site),
    // so the cross-site rule below would refuse the app itself (mini keys run 2026-12-07).
    // Exactly `PACKAGED_APP_ORIGIN`: not another port or scheme alias, and not the development
    // origin (that one is admitted below only when the request is not cross-site).
    if header("origin").is_some_and(packaged_app_origin) {
        return None;
    }
    if header("sec-fetch-site").is_some_and(|s| s.eq_ignore_ascii_case("cross-site")) {
        return refused(
            gate_wording::ORIGIN_REFUSED,
            header("origin").map(str::to_owned),
        );
    }
    let origin = header("origin")?;
    let logged = Some(origin.chars().take(256).collect::<String>());
    let Some(o) = parse_origin(origin) else {
        return refused(gate_wording::ORIGIN_REFUSED, logged);
    };
    if app_origin(origin, dev) {
        return None;
    }
    let loopback_name = matches!(o.host.as_str(), "127.0.0.1" | "localhost" | "[::1]");
    if o.scheme == "http"
        && o.port == config.port
        && (loopback_name || o.host == host.to_ascii_lowercase())
    {
        return None;
    }
    if o.scheme == "http" && Some(o.port) == private_port && loopback_name {
        if peer.is_loopback() && presents_launch_token(request, ui_token) {
            return None;
        }
        return refused(gate_wording::ORIGIN_REFUSED, logged);
    }
    refused(gate_wording::ORIGIN_REFUSED, logged)
}

/// `x-noplayout-token` or `?token=` equal to the per-launch token.
fn presents_launch_token(request: &Request, ui_token: Option<&str>) -> bool {
    let Some(launch) = ui_token else {
        return false;
    };
    let header = request
        .headers()
        .get(crate::TOKEN_HEADER)
        .and_then(|v| v.to_str().ok());
    let query = request
        .uri()
        .query()
        .and_then(|q| q.split('&').find_map(|p| p.strip_prefix("token=")));
    header
        .into_iter()
        .chain(query)
        .any(|p| crate::hostbus::state::token_eq(p, launch))
}

struct Origin {
    scheme: String,
    /// Lower-cased; an IPv6 literal keeps its brackets.
    host: String,
    /// The explicit port, or the scheme's default.
    port: u16,
}

fn parse_origin(value: &str) -> Option<Origin> {
    let uri: axum::http::Uri = value.parse().ok()?;
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    let authority = uri.authority()?;
    let port = authority.port_u16().unwrap_or(match scheme.as_str() {
        "https" => 443,
        _ => 80,
    });
    Some(Origin {
        scheme,
        host: authority.host().to_ascii_lowercase(),
        port,
    })
}

/// The host the request named, without the port: the URI's authority (HTTP/2) or `Host`.
fn request_host(request: &Request) -> Option<String> {
    if let Some(a) = request.uri().authority() {
        return Some(a.host().to_owned());
    }
    let host = request
        .headers()
        .get(axum::http::header::HOST)?
        .to_str()
        .ok()?
        .trim();
    if host.starts_with('[') {
        return host.find(']').map(|end| host[..=end].to_owned());
    }
    Some(host.split(':').next().unwrap_or(host).to_owned())
}

/// An IP literal, `localhost`, the OS host name or `<hostname>.local` (case-insensitive).
pub(crate) fn host_allowed(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty() {
        return false;
    }
    if h == "localhost" || h.parse::<Ipv4Addr>().is_ok() {
        return true;
    }
    if let Some(inner) = h.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        // A zone id (`fe80::1%25en0`) may follow the address.
        let address = inner.split('%').next().unwrap_or(inner);
        return address.parse::<Ipv6Addr>().is_ok();
    }
    os_host_name().is_some_and(|name| {
        let name = name.to_ascii_lowercase();
        let stem = name.strip_suffix(".local").unwrap_or(&name);
        h == name || h == stem || h == format!("{stem}.local")
    })
}

/// This computer's host name, read once.
pub(crate) fn os_host_name() -> Option<&'static str> {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(read_os_host_name).as_deref()
}

#[cfg(unix)]
fn read_os_host_name() -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: `gethostname` writes at most `buf.len()` bytes into `buf`, which is valid for
    // writes for its whole length and outlives the call.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if rc != 0 {
        return None;
    }
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    std::str::from_utf8(&buf[..end])
        .ok()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

#[cfg(windows)]
fn read_os_host_name() -> Option<String> {
    std::env::var("COMPUTERNAME")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

#[cfg(not(any(unix, windows)))]
fn read_os_host_name() -> Option<String> {
    None
}

/// The scope/token decision for one request (ADR 0115): `None` admits it.
///
/// Internal and host-protocol routes pass through to their own loopback + launch-authority
/// checks. Everything else needs the scope to allow the peer and, when the document sets an
/// access token, that token as `Authorization: Bearer` or `?token=`. From a loopback peer only,
/// the per-launch UI token (`x-noplayout-token` or `?token=`) satisfies that check too, so the
/// app and the monitor WebSocket work without knowing the document's token (R1-3). A LAN
/// peer presenting the launch token is refused; the user token never grants internal routes.
pub(crate) fn refuse(
    config: &Server,
    ui_token: Option<&str>,
    peer: IpAddr,
    request: &Request,
) -> Option<Problem> {
    let path = request.uri().path();
    if path.starts_with("/api/v1/internal/") || path.starts_with("/ws/host/") {
        return None;
    }
    if !config.scope.allows(peer) {
        tracing::warn!(source = %peer, "HTTP scope refused a peer");
        return Some(Problem::new(
            403,
            "This computer isn't allowed to connect.",
            serde_json::json!({}),
        ));
    }
    // No access token in the document: the scope alone decides.
    let expected = config.access_token.as_deref()?;
    let header = |name: axum::http::HeaderName| {
        request
            .headers()
            .get(name)
            .and_then(|s| s.to_str().ok())
            .map(str::to_owned)
    };
    let bearer = header(axum::http::header::AUTHORIZATION)
        .and_then(|s| s.strip_prefix("Bearer ").map(str::to_owned));
    // The document's token alphabet is URL-safe. No decoding or arbitrary query reflection.
    let query = request
        .uri()
        .query()
        .and_then(|q| q.split('&').find_map(|p| p.strip_prefix("token=")))
        .map(str::to_owned);
    let eq = |presented: &Option<String>, want: &str| {
        presented
            .as_deref()
            .is_some_and(|p| crate::hostbus::state::token_eq(p, want))
    };
    let user_ok = eq(&bearer, expected) || eq(&query, expected);
    let launch_ok = peer.is_loopback()
        && ui_token.is_some_and(|launch| {
            eq(
                &header(axum::http::HeaderName::from_static(crate::TOKEN_HEADER)),
                launch,
            ) || eq(&query, launch)
        });
    if user_ok || launch_ok {
        return None;
    }
    tracing::warn!(source = %peer, "HTTP access token missing or wrong");
    Some(Problem::new(
        401,
        "Check your access token.",
        serde_json::json!({}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    fn config(scope: Scope) -> Server {
        Server {
            port: 1,
            scope,
            access_token: Some("user_token_000".into()),
        }
    }
    fn get(uri: &str, headers: &[(&str, &str)]) -> Request {
        let mut b = Request::builder().uri(uri);
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        b.body(Body::empty()).unwrap()
    }
    const LAN: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
    const LO4: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
    const LO6: IpAddr = IpAddr::V6(Ipv6Addr::LOCALHOST);

    /// R1-3: the launch token stands in for the access token from loopback only.
    #[test]
    fn gate_accepts_the_launch_token_from_loopback_peers_only() {
        let c = config(Scope::Lan);
        let launch = Some("launch_token_111");
        let status = |peer, req: &Request| refuse(&c, launch, peer, req).map(|p| p.status);
        assert_eq!(status(LO4, &get("/api/v1/health", &[])), Some(401));
        assert_eq!(
            status(
                LO4,
                &get(
                    "/api/v1/health",
                    &[(crate::TOKEN_HEADER, "launch_token_111")]
                )
            ),
            None
        );
        assert_eq!(
            status(
                LO6,
                &get("/ws/monitor/1/program?token=launch_token_111", &[])
            ),
            None
        );
        assert_eq!(
            status(LO4, &get("/api/v1/health?token=user_token_000", &[])),
            None
        );
        assert_eq!(
            status(
                LAN,
                &get(
                    "/api/v1/health",
                    &[(crate::TOKEN_HEADER, "launch_token_111")]
                )
            ),
            Some(401),
            "a LAN peer presenting the launch token is refused"
        );
        assert_eq!(
            status(LAN, &get("/api/v1/health?token=launch_token_111", &[])),
            Some(401)
        );
        assert_eq!(
            status(
                LAN,
                &get(
                    "/api/v1/health",
                    &[("authorization", "Bearer user_token_000")]
                )
            ),
            None
        );
        assert_eq!(
            status(
                LO4,
                &get("/api/v1/health", &[(crate::TOKEN_HEADER, "wrong")])
            ),
            Some(401)
        );
        // Without a launch token configured nothing but the access token admits.
        assert_eq!(
            refuse(
                &c,
                None,
                LO4,
                &get(
                    "/api/v1/health",
                    &[(crate::TOKEN_HEADER, "launch_token_111")]
                )
            )
            .map(|p| p.status),
            Some(401)
        );
        // Internal routes pass through to their own check, whatever is presented.
        assert_eq!(status(LAN, &get("/api/v1/internal/shutdown", &[])), None);
        // Scope first: a public peer is refused before any token is looked at.
        assert_eq!(
            status(
                IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)),
                &get("/api/v1/health?token=user_token_000", &[])
            ),
            Some(403)
        );
    }

    /// ADR 0125 §8 (R1-1 follow-up): with the configured port held by another socket, startup
    /// keeps the engine running with no public listener and Health says why and which port is
    /// free; once the router is published the same failure is a plain refused step again.
    #[tokio::test]
    async fn held_port_at_startup_is_tolerated_and_suggests_the_next_free_port() {
        let holder = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = holder.local_addr().unwrap().port();
        let (mut server, publisher) = RebindableServer::new();
        server.reserved_suggestion = Some(std::sync::Mutex::new(Vec::new()));
        let status = server.status();
        assert_eq!(*status.borrow(), ListenerStatus::Starting);
        let config = Server {
            port,
            scope: Scope::Localhost,
            access_token: None,
        };
        let lease = server
            .apply(config.clone())
            .await
            .expect("tolerated at startup");
        assert_eq!(server.config(), None, "nothing is bound");
        let suggested = match status.borrow().clone() {
            ListenerStatus::Failed {
                port: p,
                scope,
                reason,
                suggested_port,
            } => {
                assert_eq!((p, scope), (port, Scope::Localhost));
                assert_eq!(
                    reason,
                    format!("Port {port} is already used by another program.")
                );
                suggested_port.expect("a free port above the configured one")
            }
            other => panic!("{other:?}"),
        };
        assert!(suggested > port);
        // Observe the real successful probe while its sockets are still owned.
        // Production releases an advisory suggestion immediately; a later rebind
        // cannot assert past availability under parallel port-0 test load.
        {
            let probe = server.reserved_suggestion.as_ref().unwrap().lock().unwrap();
            assert!(!probe.is_empty());
            for listener in probe.iter() {
                assert_eq!(listener.local_addr().unwrap().port(), suggested);
            }
        }
        server.commit(lease);
        // After startup the router is published: the same failure is refused as a step and the
        // status keeps naming the failure (nothing else is bound).
        publisher.set_router(Router::new());
        let err = server
            .apply(config.clone())
            .await
            .err()
            .expect("refused once published");
        assert!(err.message.contains("already used"), "{}", err.message);
        assert!(matches!(*status.borrow(), ListenerStatus::Failed { .. }));
        // The operator's fix: the suggested port binds and Health reports it.
        let fixed = Server {
            port: suggested,
            ..config
        };
        let lease = server.apply(fixed).await.unwrap();
        server.commit(lease);
        assert_eq!(
            *status.borrow(),
            ListenerStatus::Listening {
                port: suggested,
                scope: Scope::Localhost
            }
        );
        server.shutdown().await;
        assert_eq!(*status.borrow(), ListenerStatus::Starting);
        drop(holder);
    }

    fn req(method: &str, uri: &str, headers: &[(&str, &str)]) -> Request {
        let mut b = Request::builder().method(method).uri(uri);
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        b.body(Body::empty()).unwrap()
    }

    /// R-E findings 1 and 6 (ADR 0125 §8): the cross-origin rule for state-changing requests
    /// and the Host guard for every request, one row per case.
    #[test]
    fn cross_origin_posts_and_foreign_hosts_are_refused() {
        let c = Server {
            port: 8686,
            scope: Scope::Anyone,
            access_token: None,
        };
        let launch = Some("launch_token_111");
        let path = "/api/v1/rundown/take";
        let public = |method: &str, headers: &[(&str, &str)]| {
            refuse_origin(&c, launch, None, LAN, &req(method, path, headers), None)
                .map(|(p, _)| p.status)
        };
        let private = |uri: &str, headers: &[(&str, &str)]| {
            refuse_origin(
                &c,
                launch,
                Some(51234),
                LO4,
                &req("POST", uri, headers),
                None,
            )
            .map(|(p, _)| p.status)
        };
        let host = ("host", "127.0.0.1:8686");
        // No Origin (curl, Companion, RossTalk bridges): unchanged.
        assert_eq!(public("POST", &[host]), None);
        // Sec-Fetch-Site: cross-site, with or without an own Origin.
        assert_eq!(
            public("POST", &[host, ("sec-fetch-site", "cross-site")]),
            Some(403)
        );
        assert_eq!(
            public(
                "POST",
                &[
                    host,
                    ("origin", "http://127.0.0.1:8686"),
                    ("sec-fetch-site", "cross-site")
                ]
            ),
            Some(403)
        );
        assert_eq!(
            public("POST", &[host, ("sec-fetch-site", "same-origin")]),
            None
        );
        // A foreign or opaque Origin.
        assert_eq!(
            public("POST", &[host, ("origin", "https://evil.example")]),
            Some(403)
        );
        assert_eq!(public("POST", &[host, ("origin", "null")]), Some(403));
        assert_eq!(
            public("PUT", &[host, ("origin", "https://evil.example")]),
            Some(403)
        );
        assert_eq!(
            public("DELETE", &[host, ("origin", "https://evil.example")]),
            Some(403)
        );
        assert_eq!(
            public("PATCH", &[host, ("origin", "https://evil.example")]),
            Some(403)
        );
        // The packaged app's origin, exactly (`PACKAGED_APP_ORIGIN`: `tauri://localhost` here,
        // `http://tauri.localhost` on Windows).
        let upper = PACKAGED_APP_ORIGIN.to_ascii_uppercase();
        for o in [PACKAGED_APP_ORIGIN, upper.as_str()] {
            assert_eq!(public("POST", &[host, ("origin", o)]), None, "{o}");
            // WKWebView marks every app request cross-site (mini keys run 2026-12-07).
            assert_eq!(
                public(
                    "POST",
                    &[host, ("origin", o), ("sec-fetch-site", "cross-site")]
                ),
                None,
                "{o} cross-site"
            );
        }
        // Review t_5862947a R2: no other port, scheme alias or the other platform's form of
        // the packaged origin, cross-site or not. A real page served by a local server at
        // `http://tauri.localhost:<port>` sends exactly such an origin.
        for o in [
            "tauri://localhost",
            "tauri://localhost:9999",
            "tauri://localhost:80",
            "tauri://localhost:443",
            "tauri://localhost/",
            "tauri://localhost.evil",
            "tauri://tauri.localhost",
            "http://tauri.localhost",
            "https://tauri.localhost",
            "http://tauri.localhost:80",
            "http://tauri.localhost:43210",
            "https://tauri.localhost:43210",
            "http://tauri.localhost.evil",
            "http://localhost",
            "tauri://127.0.0.1",
        ]
        .into_iter()
        .filter(|o| *o != PACKAGED_APP_ORIGIN)
        {
            assert_eq!(public("POST", &[host, ("origin", o)]), Some(403), "{o}");
            assert_eq!(
                public(
                    "POST",
                    &[host, ("origin", o), ("sec-fetch-site", "cross-site")]
                ),
                Some(403),
                "{o} cross-site"
            );
        }
        // Cross-site from anything else is still refused, whatever Origin it claims,
        // including the engine's own public and private origins.
        for o in [
            "https://evil.example",
            "null",
            "tauri://evil",
            "http://localhost:1",
            "http://localhost:8686",
            "http://[::1]:8686",
            "http://127.0.0.1:51234",
        ] {
            assert_eq!(
                public(
                    "POST",
                    &[host, ("origin", o), ("sec-fetch-site", "cross-site")]
                ),
                Some(403),
                "{o} cross-site"
            );
        }
        // The engine's own public origins: http, a loopback name or the address the request
        // reached, the public port.
        for o in [
            "http://127.0.0.1:8686",
            "http://localhost:8686",
            "http://[::1]:8686",
            "http://LOCALHOST:8686",
        ] {
            assert_eq!(public("POST", &[host, ("origin", o)]), None, "{o}");
        }
        assert_eq!(
            public(
                "POST",
                &[
                    ("host", "192.168.1.5:8686"),
                    ("origin", "http://192.168.1.5:8686")
                ]
            ),
            None
        );
        assert_eq!(
            public(
                "POST",
                &[
                    ("host", "192.168.1.9:8686"),
                    ("origin", "http://192.168.1.5:8686")
                ]
            ),
            Some(403),
            "another address on our port is not us"
        );
        assert_eq!(
            public("POST", &[host, ("origin", "http://127.0.0.1:9999")]),
            Some(403),
            "another port"
        );
        assert_eq!(
            public("POST", &[host, ("origin", "https://127.0.0.1:8686")]),
            Some(403),
            "another scheme"
        );
        assert_eq!(
            public("POST", &[host, ("origin", "http://127.0.0.1")]),
            Some(403),
            "port 80 is not the public port"
        );
        // Reads are not state-changing: the Origin does not matter.
        assert_eq!(
            public("GET", &[host, ("origin", "https://evil.example")]),
            None
        );
        assert_eq!(
            public("OPTIONS", &[host, ("origin", "https://evil.example")]),
            None
        );
        // The private renderer origin (graphics running in CEF): the launch token only.
        let phost = ("host", "127.0.0.1:51234");
        let renderer = ("origin", "http://127.0.0.1:51234");
        assert_eq!(private(path, &[phost, renderer]), Some(403));
        assert_eq!(
            private(
                path,
                &[phost, renderer, (crate::TOKEN_HEADER, "launch_token_111")]
            ),
            None
        );
        assert_eq!(
            private(
                "/api/v1/rundown/take?token=launch_token_111",
                &[phost, renderer]
            ),
            None
        );
        assert_eq!(
            private(path, &[phost, renderer, (crate::TOKEN_HEADER, "wrong")]),
            Some(403)
        );
        // The app relay (ADR 0093): the launch token, no Origin.
        assert_eq!(
            private(path, &[phost, (crate::TOKEN_HEADER, "launch_token_111")]),
            None
        );
        // The user's access token does not stand in for the launch token there.
        let with_user = Server {
            access_token: Some("user_token_000".into()),
            ..c.clone()
        };
        assert_eq!(
            refuse_origin(
                &with_user,
                launch,
                Some(51234),
                LO4,
                &req(
                    "POST",
                    path,
                    &[phost, renderer, ("authorization", "Bearer user_token_000")]
                ),
                None,
            )
            .map(|(p, _)| p.status),
            Some(403)
        );
        // On the public listener the private port means nothing: another port.
        assert_eq!(public("POST", &[host, renderer]), Some(403));
        // Only a loopback peer can be the renderer page.
        assert_eq!(
            refuse_origin(
                &c,
                launch,
                Some(51234),
                LAN,
                &req(
                    "POST",
                    path,
                    &[phost, renderer, (crate::TOKEN_HEADER, "launch_token_111")]
                ),
                None,
            )
            .map(|(p, _)| p.status),
            Some(403)
        );
        // The refusal names the origin for the throttled log, never the URI.
        let (_, origin) = refuse_origin(
            &c,
            launch,
            None,
            LAN,
            &req("POST", path, &[host, ("origin", "https://evil.example")]),
            None,
        )
        .unwrap();
        assert_eq!(origin.as_deref(), Some("https://evil.example"));

        // The Host guard (DNS rebinding), every method: an IP literal, localhost, the OS host
        // name or <hostname>.local, any port; anything else, or no Host, is refused.
        for h in [
            "127.0.0.1:8686",
            "127.0.0.1",
            "localhost",
            "LOCALHOST:8686",
            "[::1]:8686",
            "192.168.1.5",
            "[fe80::1%25en0]:8686",
        ] {
            assert_eq!(public("GET", &[("host", h)]), None, "{h}");
        }
        for h in [
            "evil.example",
            "evil.example:8686",
            "noplayout.attacker.com:8686",
            "localhost.evil.example",
        ] {
            assert_eq!(public("GET", &[("host", h)]), Some(403), "{h}");
            assert_eq!(public("POST", &[("host", h)]), Some(403), "{h}");
        }
        assert_eq!(public("GET", &[]), Some(403), "no Host at all");
        if let Some(name) = os_host_name() {
            let stem = name.strip_suffix(".local").unwrap_or(name);
            assert_eq!(public("GET", &[("host", name)]), None, "{name}");
            assert_eq!(public("GET", &[("host", stem)]), None, "{stem}");
            assert_eq!(
                public("GET", &[("host", &format!("{stem}.local:8686"))]),
                None
            );
            assert_eq!(
                public("GET", &[("host", &format!("{stem}.evil.example"))]),
                Some(403)
            );
        }
        // Internal and host-protocol routes are behind the same Host guard.
        assert_eq!(
            refuse_origin(
                &c,
                launch,
                None,
                LO4,
                &req("GET", "/ws/host/1", &[("host", "evil.example")]),
                None,
            )
            .map(|(p, _)| p.status),
            Some(403)
        );
    }

    /// GAP-E10 / ADR 0136 §4: the gate and CORS share one allow-list: the app origins and the
    /// development origin (exact), nothing else; `cors_origin` echoes exactly those.
    #[test]
    fn dev_origin_is_admitted_exactly_and_cors_echoes_app_origins_only() {
        let c = Server {
            port: 8686,
            scope: Scope::Anyone,
            access_token: None,
        };
        let dev = Some("http://localhost:5173");
        let post = |origin: &str, dev: Option<&str>| {
            refuse_origin(
                &c,
                None,
                None,
                LAN,
                &req(
                    "POST",
                    "/api/v1/rundown/take",
                    &[("host", "127.0.0.1:8686"), ("origin", origin)],
                ),
                dev,
            )
            .map(|(p, _)| p.status)
        };
        assert_eq!(post("http://localhost:5173", dev), None);
        assert_eq!(post("HTTP://LOCALHOST:5173", dev), None, "case-insensitive");
        assert_eq!(
            post("http://localhost:5173", None),
            Some(403),
            "unset: refused"
        );
        assert_eq!(
            post("http://localhost:5174", dev),
            Some(403),
            "another port"
        );
        assert_eq!(
            post("https://localhost:5173", dev),
            Some(403),
            "another scheme"
        );
        assert_eq!(
            post("http://127.0.0.1:5173", dev),
            Some(403),
            "another host"
        );
        // The development origin never joins the packaged origin's early admission: a
        // cross-site request from it is refused like any other (review t_5862947a R2), even
        // when the configured dev origin looks like a Tauri origin.
        let cross = |origin: &str, dev: Option<&str>| {
            refuse_origin(
                &c,
                None,
                None,
                LAN,
                &req(
                    "POST",
                    "/api/v1/rundown/take",
                    &[
                        ("host", "127.0.0.1:8686"),
                        ("origin", origin),
                        ("sec-fetch-site", "cross-site"),
                    ],
                ),
                dev,
            )
            .map(|(p, _)| p.status)
        };
        assert_eq!(cross("http://localhost:5173", dev), Some(403));
        for d in [
            "http://tauri.localhost:43210",
            "tauri://localhost:9999",
            "https://tauri.localhost",
        ] {
            assert_eq!(post(d, Some(d)), None, "{d}: exact dev origin, same-site");
            assert_eq!(cross(d, Some(d)), Some(403), "{d}: dev origin cross-site");
        }
        assert_eq!(
            cross(PACKAGED_APP_ORIGIN, dev),
            None,
            "packaged origin unchanged"
        );
        let cors = |headers: &[(&str, &str)], dev: Option<&str>| {
            cors_origin(&req("GET", "/api/v1/health", headers), dev)
        };
        assert_eq!(
            cors(&[("origin", PACKAGED_APP_ORIGIN)], None).as_deref(),
            Some(PACKAGED_APP_ORIGIN)
        );
        for o in [
            "tauri://localhost",
            "tauri://localhost:9999",
            "http://tauri.localhost",
            "https://tauri.localhost",
            "http://tauri.localhost:43210",
        ]
        .into_iter()
        .filter(|o| *o != PACKAGED_APP_ORIGIN)
        {
            assert_eq!(cors(&[("origin", o)], None), None, "{o}");
            assert_eq!(cors(&[("origin", o)], dev), None, "{o} with dev set");
        }
        assert_eq!(
            cors(&[("origin", "http://localhost:5173")], dev).as_deref(),
            Some("http://localhost:5173")
        );
        assert_eq!(cors(&[("origin", "http://localhost:5173")], None), None);
        assert_eq!(
            cors(&[("origin", "http://127.0.0.1:8686")], dev),
            None,
            "own origin: same-origin, no CORS"
        );
        assert_eq!(cors(&[("origin", "https://evil.example")], dev), None);
        assert_eq!(cors(&[("origin", "null")], dev), None);
        assert_eq!(cors(&[], dev), None);
    }

    /// A refused origin is logged once per origin per minute, and the table stays bounded.
    #[test]
    fn refused_origins_are_logged_once_a_minute() {
        let mut log = OriginLog::default();
        let t0 = std::time::Instant::now();
        assert!(log.note("https://a.example", t0));
        assert!(!log.note("https://a.example", t0 + std::time::Duration::from_secs(30)));
        assert!(log.note("https://b.example", t0 + std::time::Duration::from_secs(30)));
        assert!(log.note("https://a.example", t0 + std::time::Duration::from_secs(61)));
        for i in 0..200 {
            log.note(
                &format!("https://{i}.example"),
                t0 + std::time::Duration::from_secs(62),
            );
        }
        assert!(log.len() <= ORIGIN_LOG_CAP);
    }

    /// R-E finding 11: for "This computer only" the suggestion must bind on `::1` too, so a
    /// port whose IPv6 side is taken is skipped.
    #[tokio::test]
    async fn suggest_port_skips_a_port_whose_ipv6_loopback_side_is_taken() {
        let holder = match tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("no IPv6 loopback here ({e}); nothing to probe");
                return;
            }
        };
        let taken = holder.local_addr().unwrap().port();
        let config = Server {
            port: taken - 1,
            scope: Scope::Localhost,
            access_token: None,
        };
        let (suggested, listeners) = suggested_listeners(&config).await.expect("a free port");
        assert_ne!(suggested, taken, "suggested a port whose ::1 side is held");
        assert!(suggested > taken - 1);
        let addresses: Vec<_> = listeners.iter().map(|l| l.local_addr().unwrap()).collect();
        assert!(addresses.contains(&SocketAddr::from((Ipv4Addr::LOCALHOST, suggested))));
        assert!(addresses.contains(&SocketAddr::from((Ipv6Addr::LOCALHOST, suggested))));
        drop((listeners, holder));
    }

    /// R1-4: "This computer only" survives a host without IPv6.
    #[test]
    fn localhost_scope_binds_on_ipv4_alone_when_ipv6_is_unavailable() {
        use std::io::{Error, ErrorKind};
        let err = |k: ErrorKind| Error::new(k, "injected");
        assert_eq!(localhost_set(Ok(4), Ok(6)).unwrap(), vec![4, 6]);
        assert_eq!(
            localhost_set(Ok(4), Err(err(ErrorKind::AddrNotAvailable))).unwrap(),
            vec![4]
        );
        assert_eq!(
            localhost_set(Ok(4), Err(err(ErrorKind::Unsupported))).unwrap(),
            vec![4]
        );
        assert_eq!(
            localhost_set(Ok(4), Err(err(ErrorKind::AddrInUse)))
                .unwrap_err()
                .kind(),
            ErrorKind::AddrInUse,
            "a taken ::1 port is still a failure"
        );
        assert_eq!(
            localhost_set(Err(err(ErrorKind::AddrInUse)), Ok(6))
                .unwrap_err()
                .kind(),
            ErrorKind::AddrInUse
        );
        assert_eq!(
            localhost_set::<u8>(
                Err(err(ErrorKind::PermissionDenied)),
                Err(err(ErrorKind::AddrNotAvailable))
            )
            .unwrap_err()
            .kind(),
            ErrorKind::PermissionDenied,
            "IPv4 never falls back"
        );
    }
}
