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
}
impl RebindableServer {
    pub fn new() -> (Self, RouterPublisher) {
        let (tx, rx) = watch::channel(None);
        (
            Self {
                current: None,
                router: rx,
            },
            RouterPublisher(tx),
        )
    }
    pub fn config(&self) -> Option<Server> {
        self.current.as_ref().map(|b| b.config.clone())
    }
    pub async fn apply(&mut self, config: Server) -> Result<ListenerApplied, StepError> {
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
        }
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
    }
    async fn bind(&self, config: Server) -> Result<Bound, StepError> {
        let addresses: Vec<SocketAddr> = if local(config.scope) {
            vec![
                (Ipv4Addr::LOCALHOST, config.port).into(),
                (Ipv6Addr::LOCALHOST, config.port).into(),
            ]
        } else {
            vec![(Ipv4Addr::UNSPECIFIED, config.port).into()]
        };
        let mut listeners = Vec::new();
        // Acquire the whole set before spawning anything: an IPv6 failure never leaks IPv4.
        for addr in addresses {
            listeners.push(tokio::net::TcpListener::bind(addr).await.map_err(|e| {
                tracing::error!(port = config.port, error = %e, "HTTP listener bind failed");
                StepError::from(if e.kind() == std::io::ErrorKind::AddrInUse {
                    format!("Port {} is already used by another program.", config.port)
                } else {
                    "Couldn't start the remote control listener.".into()
                })
            })?);
        }
        let policy = Arc::new(RwLock::new(config.clone()));
        let mut tasks = Vec::new();
        for listener in listeners {
            let policy = policy.clone();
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
                let app = app.layer(middleware::from_fn_with_state(policy, gate));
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
async fn gate(
    State(policy): State<Arc<RwLock<Server>>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let config = policy.read().expect("listener policy").clone();
    if !peer.ip().is_loopback()
        && !matches!(
            *request.method(),
            axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::OPTIONS
        )
    {
        tracing::info!(source = %peer, method = %request.method(), "state-changing HTTP request");
    }
    let internal = request.uri().path().starts_with("/api/v1/internal/")
        || request.uri().path().starts_with("/ws/host/");
    // The existing internal handlers enforce loopback + per-launch UI/renderer authority.
    if internal {
        return next.run(request).await;
    }
    if !config.scope.allows(peer.ip()) {
        tracing::warn!(source = %peer, "HTTP scope refused a peer");
        return Problem::new(
            403,
            "This computer isn't allowed to connect.",
            serde_json::json!({}),
        )
        .into_response();
    }
    if let Some(expected) = config.access_token.as_deref() {
        let bearer = request
            .headers()
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|s| s.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "));
        // The document's token alphabet is URL-safe. No decoding or arbitrary query reflection.
        let query = request
            .uri()
            .query()
            .and_then(|q| q.split('&').find_map(|p| p.strip_prefix("token=")));
        if !bearer
            .or(query)
            .is_some_and(|p| crate::hostbus::state::token_eq(p, expected))
        {
            tracing::warn!(source = %peer, "HTTP access token missing or wrong");
            return Problem::new(401, "Check your access token.", serde_json::json!({}))
                .into_response();
        }
    }
    next.run(request).await
}
