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
    /// The per-launch UI token (`NOPLAYOUT_UI_TOKEN`); from a loopback peer it satisfies the
    /// user access-token gate (ADR 0115). Never granted to LAN peers or internal routes here.
    ui_token: Option<String>,
    /// What Health reports under `listener` (ADR 0125 §8).
    status: watch::Sender<ListenerStatus>,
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
        suggested_port: Option<u16>,
    },
}

/// How many ports above the configured one `suggest_port` probes.
const SUGGEST_PROBE_SPAN: u16 = 200;

/// The next free port above `config.port` for the same scope: probed by binding and released
/// at once, never kept. `None` when nothing within the span binds. "This computer only" probes
/// both loopback sides, as the real bind does (`localhost_set`; R-E finding 11).
pub async fn suggest_port(config: &Server) -> Option<u16> {
    let mut port = config.port;
    for _ in 0..SUGGEST_PROBE_SPAN {
        port = port.checked_add(1)?;
        let ok = if local(config.scope) {
            let v4 = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await;
            let v6 = tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await;
            localhost_set(v4, v6).is_ok()
        } else {
            tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
                .await
                .is_ok()
        };
        if ok {
            return Some(port);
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
        Self::with_ui_token(None)
    }
    pub fn with_ui_token(ui_token: Option<String>) -> (Self, RouterPublisher) {
        let (tx, rx) = watch::channel(None);
        (
            Self {
                current: None,
                router: rx,
                ui_token,
                status: watch::channel(ListenerStatus::Starting).0,
            },
            RouterPublisher(tx),
        )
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
                let suggested = suggest_port(&config).await;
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
    async fn bind(&self, config: Server) -> Result<Bound, StepError> {
        let plain = |e: &std::io::Error| {
            tracing::error!(port = config.port, error = %e, "HTTP listener bind failed");
            StepError::from(if e.kind() == std::io::ErrorKind::AddrInUse {
                format!("Port {} is already used by another program.", config.port)
            } else {
                "Couldn't start the remote control listener.".into()
            })
        };
        // Acquire the whole set before spawning anything: an IPv6 failure never leaks IPv4.
        let listeners = if local(config.scope) {
            let v4 = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, config.port)).await;
            let v6 = tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, config.port)).await;
            localhost_set(v4, v6).map_err(|e| plain(&e))?
        } else {
            vec![
                tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, config.port))
                    .await
                    .map_err(|e| plain(&e))?,
            ]
        };
        let policy = Arc::new(RwLock::new(config.clone()));
        let mut tasks = Vec::new();
        for listener in listeners {
            let gate = Gate {
                policy: policy.clone(),
                ui_token: self.ui_token.clone(),
            };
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
/// The gate's state: the live policy of this bind and the per-launch UI token.
#[derive(Clone)]
struct Gate {
    policy: Arc<RwLock<Server>>,
    ui_token: Option<String>,
}

/// Wrap `router` in the same scope/token gate the public listener applies, following a policy
/// the caller updates (the engine's private loopback origin serves the user routes behind the
/// document's access token too, ADR 0125 §8; its peers are loopback, so only the token rule
/// applies there).
pub fn gated(router: Router, policy: Arc<RwLock<Server>>, ui_token: Option<String>) -> Router {
    router.layer(middleware::from_fn_with_state(
        Gate { policy, ui_token },
        gate_request,
    ))
}
async fn gate_request(
    State(gate): State<Gate>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let config = gate.policy.read().expect("listener policy").clone();
    if !peer.ip().is_loopback()
        && !matches!(
            *request.method(),
            axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::OPTIONS
        )
    {
        tracing::info!(source = %peer, method = %request.method(), "state-changing HTTP request");
    }
    match refuse(&config, gate.ui_token.as_deref(), peer.ip(), &request) {
        Some(problem) => problem.into_response(),
        None => next.run(request).await,
    }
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
        // Probed, not bound: the suggestion is still free.
        let probe = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, suggested)).await;
        assert!(probe.is_ok());
        drop(probe);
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
        let suggested = suggest_port(&config).await.expect("a free port");
        assert_ne!(suggested, taken, "suggested a port whose ::1 side is held");
        assert!(suggested > taken - 1);
        let v4 = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, suggested)).await;
        let v6 = tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, suggested)).await;
        assert!(
            v4.is_ok() && v6.is_ok(),
            "the suggestion binds on both sides"
        );
        drop((v4, v6, holder));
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
