//! The listener (ADR 0127 §7–10): a TCP acceptor plus a UDP socket on one port, bound where
//! the access scope binds the HTTP port; one task per TCP connection (ops awaited in arrival
//! order per connection, never across connections); nothing is ever written back. It
//! implements [`RossTalkOps`] with the settings transaction's acquire/hold/undo/commit shape
//! (ADR 0115): a new port is bound before the old one is released, a port in use fails the
//! apply with a plain message and the old listener keeps running.

use super::exec::{self, Outcome};
use super::parser::{Frame, Framer, Parsed};
use crate::health::{HealthState, RossTalkHealth};
use crate::playout::PlayoutHandle;
use crate::settings::{RossTalk, RossTalkOps, Scope};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::task::{JoinHandle, JoinSet};

/// Concurrent TCP clients; the next one is accepted and closed (ADR 0127 §7).
pub const MAX_TCP_CLIENTS: usize = 16;
/// Unknown-command log lines shown per connection before the per-minute summary (§5).
pub const UNKNOWN_LOG_BURST: u32 = 5;
/// Window for the unknown-command summary and for reconnect churn per peer IP (§5, §7).
pub const LOG_WINDOW: Duration = Duration::from_secs(60);
/// Largest UDP datagram read (a Carbonite sends a few commands at most).
const UDP_READ: usize = 65_536;

/// User-facing words (settings apply failures). UI.md §4 has "Port 8686 is already used by
/// another program." for the HTTP port; franky's package decision fixes this text for RossTalk.
pub mod wording {
    /// `{n}` is the port.
    pub const PORT_IN_USE: &str = "Port {n} is in use by another program."; // WORDING: Usopp to confirm
    pub const CANNOT_START: &str = "Couldn't start the RossTalk listener."; // WORDING: Usopp to confirm
}

/// Where the listener binds for a scope, IPv4 first: "This computer only" → both loopbacks
/// like the HTTP port (`http/rebind.rs`); anyone / LAN → every IPv4 interface, with LAN peers
/// filtered per connection and datagram (§7).
pub fn bind_addrs(scope: Scope, port: u16) -> Vec<SocketAddr> {
    match scope {
        Scope::Localhost => vec![
            (Ipv4Addr::LOCALHOST, port).into(),
            (Ipv6Addr::LOCALHOST, port).into(),
        ],
        Scope::Anyone | Scope::Lan => vec![(Ipv4Addr::UNSPECIFIED, port).into()],
    }
}

/// A host without IPv6 cannot bind `::1` (`AddrNotAvailable`, or `Unsupported` where the
/// stack is absent): tolerated, logged once per bind. Anything else on `::1` (the port taken,
/// permission) fails the step like an IPv4 failure (both or neither, §7).
pub(super) fn ipv6_loopback_unavailable(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::AddrNotAvailable | std::io::ErrorKind::Unsupported
    )
}

/// Both sockets of one address or neither.
async fn bind_pair(
    addr: SocketAddr,
) -> Result<(TcpListener, UdpSocket), (&'static str, std::io::Error)> {
    let tcp = TcpListener::bind(addr).await.map_err(|e| ("TCP", e))?;
    let udp = UdpSocket::bind(addr).await.map_err(|e| ("UDP", e))?;
    Ok((tcp, udp))
}

/// `Localhost` binds loopback, the other two bind every interface: same family → a scope
/// change is a policy change on the running sockets, not a rebind.
fn loopback_only(scope: Scope) -> bool {
    scope == Scope::Localhost
}

/// Health counters shared by the acceptor and every connection task (one block per engine).
pub(super) struct Stats {
    health: HealthState,
    base: Mutex<RossTalkHealth>,
    tcp_clients: AtomicUsize,
    /// UTC ms of the last command that reached the engine; 0 = none yet.
    last_command_at: AtomicU64,
    unknown: AtomicU64,
}

impl Stats {
    fn new(health: HealthState) -> Self {
        Self {
            health,
            base: Mutex::new(RossTalkHealth {
                enabled: false,
                port: 0,
                state: "off".into(),
                reason: None,
                tcp_clients: 0,
                last_command_at: None,
                unknown_count: 0,
            }),
            tcp_clients: AtomicUsize::new(0),
            last_command_at: AtomicU64::new(0),
            unknown: AtomicU64::new(0),
        }
    }

    fn set_base(&self, enabled: bool, port: u16, state: &str, reason: Option<String>) {
        {
            let mut b = self.base.lock().unwrap_or_else(|p| p.into_inner());
            b.enabled = enabled;
            b.port = port;
            b.state = state.into();
            b.reason = reason;
        }
        self.publish();
    }

    pub(super) fn snapshot(&self) -> RossTalkHealth {
        let mut h = self.base.lock().unwrap_or_else(|p| p.into_inner()).clone();
        h.tcp_clients = self.tcp_clients.load(Ordering::Relaxed);
        h.last_command_at = Some(self.last_command_at.load(Ordering::Relaxed)).filter(|t| *t > 0);
        h.unknown_count = self.unknown.load(Ordering::Relaxed);
        h
    }

    fn publish(&self) {
        self.health.publish_rosstalk(self.snapshot());
    }

    fn command_ran(&self) {
        self.last_command_at
            .store(crate::outputs::utc_ms(), Ordering::Relaxed);
        self.publish();
    }

    fn unknown_seen(&self) {
        self.unknown.fetch_add(1, Ordering::Relaxed);
        self.publish();
    }

    /// Admit a TCP client under the cap.
    fn admit(self: &Arc<Self>) -> Option<ClientSlot> {
        self.tcp_clients
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_TCP_CLIENTS).then_some(n + 1)
            })
            .ok()?;
        self.publish();
        Some(ClientSlot(self.clone()))
    }
}

/// Holds one of the 16 client slots; released on drop.
struct ClientSlot(Arc<Stats>);
impl Drop for ClientSlot {
    fn drop(&mut self) {
        self.0.tcp_clients.fetch_sub(1, Ordering::AcqRel);
        self.0.publish();
    }
}

/// First `burst` events are logged, then one summary per window (§5).
#[derive(Debug)]
pub(super) struct RateLimit {
    burst: u32,
    shown: u32,
    suppressed: u32,
    window_start: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum LogDecision {
    /// Log this one.
    Log,
    /// Log one summary line: this many were suppressed since the last line.
    Summary(u32),
    Quiet,
}

impl RateLimit {
    pub(super) fn new(burst: u32) -> Self {
        Self {
            burst,
            shown: 0,
            suppressed: 0,
            window_start: None,
        }
    }

    pub(super) fn decide(&mut self, now: Instant) -> LogDecision {
        if self.shown < self.burst {
            self.shown += 1;
            self.window_start = Some(now);
            return LogDecision::Log;
        }
        self.suppressed += 1;
        let elapsed = self
            .window_start
            .map_or(LOG_WINDOW, |start| now.saturating_duration_since(start));
        if elapsed >= LOG_WINDOW {
            self.window_start = Some(now);
            return LogDecision::Summary(std::mem::take(&mut self.suppressed));
        }
        LogDecision::Quiet
    }
}

/// Peer IPs the churn log remembers at most; beyond it the oldest entry goes (a spoofed-source
/// UDP flood under LAN scope adds one entry per address inside the window, §7).
pub const CHURN_LOG_MAX: usize = 1024;

/// Reconnect churn: one line per peer IP per window (§7), the suppressed count attached. Used
/// for scope refusals, client-cap refusals and admitted connections alike.
#[derive(Default)]
pub(super) struct ChurnLog {
    by_ip: HashMap<IpAddr, (Instant, u32)>,
}

impl ChurnLog {
    /// Peer IPs currently remembered (tests).
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.by_ip.len()
    }

    /// `Some(n)`: log now, `n` connections from this IP were not logged since the last line.
    pub(super) fn connected(&mut self, ip: IpAddr, now: Instant) -> Option<u32> {
        if self.by_ip.len() >= CHURN_LOG_MAX && !self.by_ip.contains_key(&ip) {
            self.by_ip
                .retain(|_, (at, _)| now.saturating_duration_since(*at) < LOG_WINDOW);
            if self.by_ip.len() >= CHURN_LOG_MAX
                && let Some(oldest) = self
                    .by_ip
                    .iter()
                    .min_by_key(|(_, (at, _))| *at)
                    .map(|(ip, _)| *ip)
            {
                self.by_ip.remove(&oldest);
            }
        }
        match self.by_ip.get_mut(&ip) {
            Some((at, suppressed)) if now.saturating_duration_since(*at) < LOG_WINDOW => {
                *suppressed += 1;
                None
            }
            Some(entry) => {
                let suppressed = entry.1;
                *entry = (now, 0);
                Some(suppressed)
            }
            None => {
                self.by_ip.insert(ip, (now, 0));
                Some(0)
            }
        }
    }
}

/// One bound port: the TCP acceptor task, the UDP task and the live scope policy.
struct Bound {
    config: RossTalk,
    scope: Arc<RwLock<Scope>>,
    local: SocketAddr,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for Bound {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
    }
}

impl Bound {
    async fn stop(mut self) {
        for t in &self.tasks {
            t.abort();
        }
        for t in self.tasks.drain(..) {
            let _ = t.await;
        }
    }
}

/// The undo lease of one `apply`.
pub struct RossTalkLease {
    previous_config: Option<RossTalk>,
    previous_failure: Option<String>,
    previous: Previous,
}

enum Previous {
    /// Only the scope policy changed on the running sockets.
    Policy(Scope),
    /// Sockets changed: `held` is the old listener (stopped at commit, restored on undo);
    /// `restore` is an old listener that had to be stopped before the new bind (same port,
    /// other family) and is rebound on undo.
    Socket {
        held: Option<Bound>,
        restore: Option<(RossTalk, Scope)>,
    },
}

/// The engine's RossTalk listener resource (one per engine).
pub struct RossTalkListener {
    stats: Arc<Stats>,
    playout: Arc<OnceLock<PlayoutHandle>>,
    current: Option<Bound>,
    /// The configuration as applied (a disabled one too): what `running()` reports.
    config: Option<RossTalk>,
    /// Why the last enable attempt failed, while nothing listens (Health `failed`).
    failure: Option<String>,
    /// Test seam: this many upcoming binds fail as if the port were in use.
    #[cfg(test)]
    bind_faults: std::sync::atomic::AtomicU32,
    /// Test rig sockets acquired with port 0 and never released before startup.
    #[cfg(test)]
    prebound: Mutex<Option<Vec<(TcpListener, UdpSocket)>>>,
}

impl RossTalkListener {
    /// `playout` is filled once the playout actor starts; commands before that are dropped
    /// with a log line (the settings startup apply may bind the port first).
    pub fn new(health: HealthState, playout: Arc<OnceLock<PlayoutHandle>>) -> Self {
        let stats = Arc::new(Stats::new(health));
        stats.publish();
        Self {
            stats,
            playout,
            current: None,
            config: None,
            failure: None,
            #[cfg(test)]
            bind_faults: std::sync::atomic::AtomicU32::new(0),
            #[cfg(test)]
            prebound: Mutex::new(None),
        }
    }

    /// Install the rig's already-owned socket set without a free-port/rebind gap.
    #[cfg(test)]
    pub(super) fn use_prebound(&self, pairs: Vec<(TcpListener, UdpSocket)>) -> u16 {
        let port = pairs[0].0.local_addr().unwrap().port();
        for (tcp, udp) in &pairs {
            assert_eq!(tcp.local_addr().unwrap().port(), port);
            assert_eq!(udp.local_addr().unwrap().port(), port);
        }
        assert!(self.prebound.lock().unwrap().replace(pairs).is_none());
        port
    }

    /// Make the next `n` binds fail with "port in use" (tests of the failure paths).
    #[cfg(test)]
    pub(super) fn fail_next_binds(&self, n: u32) {
        self.bind_faults.store(n, Ordering::Relaxed);
    }

    /// The bound address while listening (tests).
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.current.as_ref().map(|b| b.local)
    }

    pub fn health(&self) -> RossTalkHealth {
        self.stats.snapshot()
    }

    pub async fn shutdown(&mut self) {
        if let Some(b) = self.current.take() {
            b.stop().await;
        }
        self.publish_state();
    }

    fn publish_state(&self) {
        let (enabled, port) = match &self.config {
            Some(c) => (c.enabled, c.port),
            None => (false, 0),
        };
        let (state, reason) = match (&self.current, &self.failure) {
            (Some(_), _) => ("listening", None),
            (None, Some(reason)) => ("failed", Some(reason.clone())),
            (None, None) => ("off", None),
        };
        self.stats.set_base(enabled, port, state, reason);
    }

    async fn bind(&self, config: &RossTalk, scope: Scope) -> Result<Bound, String> {
        let plain = |what: &str, e: &std::io::Error| {
            tracing::error!(port = config.port, error = %e, "RossTalk {what} bind failed");
            if e.kind() == std::io::ErrorKind::AddrInUse {
                crate::playout::wording::fill(
                    wording::PORT_IN_USE,
                    &[("n", &config.port.to_string())],
                )
            } else {
                wording::CANNOT_START.into()
            }
        };
        #[cfg(test)]
        if self
            .bind_faults
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(plain(
                "TCP",
                &std::io::Error::from(std::io::ErrorKind::AddrInUse),
            ));
        }
        // Every socket or none: acquire the whole set before spawning anything, so a UDP or
        // `::1` failure never leaves a TCP or IPv4 listener behind.
        let mut pairs = Vec::new();
        #[cfg(test)]
        if let Some(reserved) = self.prebound.lock().unwrap().take() {
            assert_eq!(reserved[0].0.local_addr().unwrap().port(), config.port);
            pairs = reserved;
        }
        if pairs.is_empty() {
            for addr in bind_addrs(scope, config.port) {
                match bind_pair(addr).await {
                    Ok(pair) => pairs.push(pair),
                    Err((_, e)) if addr.is_ipv6() && ipv6_loopback_unavailable(&e) => {
                        tracing::warn!(port = config.port, error = %e,
                            "IPv6 loopback is not available; RossTalk this computer only binds IPv4 loopback");
                    }
                    Err((what, e)) => return Err(plain(what, &e)),
                }
            }
        }
        let local = pairs
            .first()
            .ok_or_else(|| wording::CANNOT_START.to_string())?
            .0
            .local_addr()
            .map_err(|e| plain("TCP", &e))?;
        let policy = Arc::new(RwLock::new(scope));
        let mut tasks = Vec::with_capacity(pairs.len() * 2);
        for (tcp, udp) in pairs {
            tasks.push(tokio::spawn(accept_loop(
                tcp,
                policy.clone(),
                self.stats.clone(),
                self.playout.clone(),
            )));
            tasks.push(tokio::spawn(udp_loop(
                udp,
                policy.clone(),
                self.stats.clone(),
                self.playout.clone(),
            )));
        }
        tracing::info!(port = local.port(), scope = ?scope, "RossTalk listener started");
        Ok(Bound {
            config: config.clone(),
            scope: policy,
            local,
            tasks,
        })
    }
}

impl RossTalkOps for RossTalkListener {
    type Lease = RossTalkLease;

    fn snapshot(&self) -> Option<RossTalk> {
        self.config.clone()
    }

    async fn apply(&mut self, config: RossTalk, scope: Scope) -> Result<Self::Lease, String> {
        let previous_config = self.config.clone();
        let previous_failure = self.failure.clone();
        let lease = |previous: Previous| RossTalkLease {
            previous_config: previous_config.clone(),
            previous_failure: previous_failure.clone(),
            previous,
        };
        if !config.enabled {
            let held = self.current.take();
            // A disabled apply before any configuration was applied is the settings startup
            // falling back after a failed enable: keep the reason in Health (ADR 0127 §9).
            if previous_config.is_some() {
                self.failure = None;
            }
            self.config = Some(config);
            self.publish_state();
            return Ok(lease(Previous::Socket {
                held,
                restore: None,
            }));
        }
        let same_sockets = self.current.as_ref().is_some_and(|b| {
            b.config.port == config.port
                && loopback_only(*b.scope.read().unwrap_or_else(|p| p.into_inner()))
                    == loopback_only(scope)
        });
        if same_sockets {
            let bound = self.current.as_mut().expect("bound");
            let old_scope = std::mem::replace(
                &mut *bound.scope.write().unwrap_or_else(|p| p.into_inner()),
                scope,
            );
            bound.config = config.clone();
            self.config = Some(config);
            self.failure = None;
            self.publish_state();
            return Ok(lease(Previous::Policy(old_scope)));
        }
        // Same port, other family: loopback and wildcard overlap, so the old sockets must go
        // first and come back if the new bind fails. A port change binds the new port first
        // and holds the old one until commit.
        let restore = self
            .current
            .as_ref()
            .filter(|b| b.config.port == config.port)
            .map(|b| {
                (
                    b.config.clone(),
                    *b.scope.read().unwrap_or_else(|p| p.into_inner()),
                )
            });
        let held = match (self.current.take(), restore.is_some()) {
            (Some(old), true) => {
                old.stop().await;
                None
            }
            (old, _) => old,
        };
        match self.bind(&config, scope).await {
            Ok(bound) => {
                self.current = Some(bound);
                self.config = Some(config);
                self.failure = None;
                self.publish_state();
                Ok(lease(Previous::Socket { held, restore }))
            }
            Err(message) => {
                self.current = held;
                if let Some((old, old_scope)) = restore {
                    match self.bind(&old, old_scope).await {
                        Ok(bound) => self.current = Some(bound),
                        Err(undo) => {
                            // Nothing listens now: report the running configuration as
                            // disabled so the next apply of an enabled document plans the
                            // step again, and keep the reason in Health (ADR 0127 §8).
                            tracing::error!(error = %undo, "old RossTalk listener could not be restored");
                            self.config = Some(RossTalk {
                                enabled: false,
                                port: config.port,
                            });
                            self.failure = Some(message.clone());
                            self.publish_state();
                            return Err(format!(
                                "{message} The old listener couldn't be restored."
                            ));
                        }
                    }
                }
                // A failed enable before any configuration was applied is the settings
                // startup: Health says `failed` with the reason until the fallback disables
                // it (kept, §9). At runtime the previously applied configuration is still
                // running (listening on the old port, or off), so Health reports that.
                if previous_config.is_none() {
                    self.failure = Some(message.clone());
                }
                self.publish_state();
                Err(message)
            }
        }
    }

    async fn undo(&mut self, lease: Self::Lease) -> Result<(), String> {
        match lease.previous {
            Previous::Policy(old_scope) => {
                if let Some(bound) = self.current.as_mut() {
                    *bound.scope.write().unwrap_or_else(|p| p.into_inner()) = old_scope;
                    if let Some(c) = &lease.previous_config {
                        bound.config = c.clone();
                    }
                }
            }
            Previous::Socket { held, restore } => {
                if let Some(new) = self.current.take() {
                    new.stop().await;
                }
                self.current = held;
                if let Some((old, old_scope)) = restore {
                    match self.bind(&old, old_scope).await {
                        Ok(bound) => self.current = Some(bound),
                        Err(e) => {
                            self.config = lease.previous_config;
                            self.failure = Some(e.clone());
                            self.publish_state();
                            return Err(e);
                        }
                    }
                }
            }
        }
        self.config = lease.previous_config;
        self.failure = lease.previous_failure;
        self.publish_state();
        Ok(())
    }

    fn commit(&mut self, lease: Self::Lease) {
        if let Previous::Socket {
            held: Some(old), ..
        } = lease.previous
        {
            tracing::info!(
                port = old.config.port,
                "RossTalk listener on the old port closed"
            );
            tokio::spawn(old.stop());
        }
    }
}

/// Accept loop: scope check, client cap, reconnect-churn log, one task per connection. The
/// connections are owned by the acceptor's `JoinSet`: when the acceptor is aborted (stop,
/// drop, disable, port change, scope rebind, shutdown) every client is closed and its slot
/// released with it (ADR 0127 §7).
async fn accept_loop(
    listener: TcpListener,
    scope: Arc<RwLock<Scope>>,
    stats: Arc<Stats>,
    playout: Arc<OnceLock<PlayoutHandle>>,
) {
    let mut churn = ChurnLog::default();
    let mut connections = JoinSet::new();
    loop {
        while connections.try_join_next().is_some() {}
        let (stream, peer) = match listener.accept().await {
            Ok(a) => a,
            Err(e) => {
                tracing::warn!(error = %e, "RossTalk accept failed");
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        let allowed = scope
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .allows(peer.ip());
        if !allowed {
            if let Some(n) = churn.connected(peer.ip(), Instant::now()) {
                tracing::warn!(%peer, suppressed = n, "RossTalk scope refused a peer");
            }
            drop(stream);
            continue;
        }
        let Some(slot) = stats.admit() else {
            // Companion reconnects every 2 s: one line per minute per IP, like churn.
            if let Some(n) = churn.connected(peer.ip(), Instant::now()) {
                tracing::warn!(%peer, max = MAX_TCP_CLIENTS, suppressed = n, "RossTalk client limit reached; connection closed");
            }
            drop(stream);
            continue;
        };
        if let Some(n) = churn.connected(peer.ip(), Instant::now()) {
            tracing::info!(%peer, reconnects_not_logged = n, "RossTalk client connected");
        }
        let _ = stream.set_nodelay(true);
        connections.spawn(serve_connection(
            stream,
            peer,
            slot,
            stats.clone(),
            playout.clone(),
        ));
    }
}

/// One TCP connection: frame, parse, run in order; never write; no idle timeout.
async fn serve_connection(
    mut stream: TcpStream,
    peer: SocketAddr,
    slot: ClientSlot,
    stats: Arc<Stats>,
    playout: Arc<OnceLock<PlayoutHandle>>,
) {
    let _slot = slot;
    let mut framer = Framer::new();
    let mut log = ConnLog::new(peer, "tcp");
    let mut buf = vec![0u8; 4096];
    loop {
        let n = match stream.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                tracing::debug!(%peer, error = %e, "RossTalk connection read failed");
                break;
            }
        };
        for frame in framer.push(&buf[..n]) {
            handle_frame(frame, &mut log, &stats, &playout).await;
        }
    }
    tracing::debug!(%peer, "RossTalk client disconnected");
}

/// The UDP socket: each datagram carries one or more terminated commands, run in order.
async fn udp_loop(
    socket: UdpSocket,
    scope: Arc<RwLock<Scope>>,
    stats: Arc<Stats>,
    playout: Arc<OnceLock<PlayoutHandle>>,
) {
    let mut buf = vec![0u8; UDP_READ];
    let mut churn = ChurnLog::default();
    let mut log = ConnLog::new((Ipv4Addr::UNSPECIFIED, 0).into(), "udp");
    loop {
        let (n, peer) = match socket.recv_from(&mut buf).await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error = %e, "RossTalk UDP receive failed");
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        let allowed = scope
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .allows(peer.ip());
        if !allowed {
            if let Some(k) = churn.connected(peer.ip(), Instant::now()) {
                tracing::warn!(%peer, suppressed = k, "RossTalk scope refused a UDP datagram");
            }
            continue;
        }
        log.peer = peer;
        let mut framer = Framer::new();
        for frame in framer.push(&buf[..n]) {
            handle_frame(frame, &mut log, &stats, &playout).await;
        }
    }
}

/// PLAN §2.12 rail 4: a command that changed state from a non-loopback address is logged at
/// `info` with its source (TCP and UDP alike); loopback traffic stays at `debug`. IPv4-mapped
/// IPv6 addresses count as their IPv4 form.
pub(super) fn done_level(peer: IpAddr) -> tracing::Level {
    let loopback = match peer {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    };
    if loopback {
        tracing::Level::DEBUG
    } else {
        tracing::Level::INFO
    }
}

/// Per-connection log state (per socket for UDP).
struct ConnLog {
    peer: SocketAddr,
    transport: &'static str,
    unknown: RateLimit,
    overlong_reported: bool,
    alias_reported: bool,
    starting_reported: bool,
}

impl ConnLog {
    fn new(peer: SocketAddr, transport: &'static str) -> Self {
        Self {
            peer,
            transport,
            unknown: RateLimit::new(UNKNOWN_LOG_BURST),
            overlong_reported: false,
            alias_reported: false,
            starting_reported: false,
        }
    }
}

async fn handle_frame(
    frame: Frame,
    log: &mut ConnLog,
    stats: &Stats,
    playout: &OnceLock<PlayoutHandle>,
) {
    let line = match frame {
        Frame::Overlong => {
            if !log.overlong_reported {
                log.overlong_reported = true;
                tracing::warn!(peer = %log.peer, transport = log.transport, max = super::parser::MAX_LINE,
                    "RossTalk line too long; dropped until the next line end (reported once per connection)");
            }
            return;
        }
        Frame::Line(l) => l,
    };
    let command = match super::parser::parse(&line) {
        Parsed::Empty | Parsed::Noop => return,
        Parsed::Unknown(u) => {
            stats.unknown_seen();
            match log.unknown.decide(Instant::now()) {
                LogDecision::Log => tracing::warn!(peer = %log.peer, transport = log.transport,
                    kind = ?u.kind, verb = %u.verb, "RossTalk command not understood; ignored"),
                LogDecision::Summary(n) => {
                    tracing::warn!(peer = %log.peer, transport = log.transport,
                    suppressed = n, "more RossTalk commands not understood in the last minute; ignored")
                }
                LogDecision::Quiet => {}
            }
            return;
        }
        Parsed::Command(c) => c,
    };
    if let super::parser::Command::Clra { alias: true } = &command
        && !log.alias_reported
    {
        log.alias_reported = true;
        tracing::info!(peer = %log.peer, "RossTalk CRLA accepted as CLRA (Companion 3.0–3.3 module); XPression itself would ignore it");
    }
    let Some(handle) = playout.get() else {
        if !log.starting_reported {
            log.starting_reported = true;
            tracing::warn!(peer = %log.peer, "RossTalk command dropped: {}", exec::wording::ENGINE_STARTING);
        }
        return;
    };
    stats.command_ran();
    let verb = command.verb();
    match exec::execute(&command, handle).await {
        Outcome::Done => {
            if done_level(log.peer.ip()) == tracing::Level::INFO {
                tracing::info!(peer = %log.peer, transport = log.transport, verb, "RossTalk command done")
            } else {
                tracing::debug!(peer = %log.peer, transport = log.transport, verb, "RossTalk command done")
            }
        }
        Outcome::Note(note) => tracing::info!(peer = %log.peer, verb, "RossTalk {verb}: {note}"),
        Outcome::Ignored(why) => {
            tracing::debug!(peer = %log.peer, verb, "RossTalk {verb} ignored: {why}")
        }
        Outcome::Refused(message) => {
            tracing::info!(peer = %log.peer, verb, "RossTalk {verb} refused: {message}")
        }
    }
}
