//! The editor preview supervisor (ADR 0145 §2, §5, §6, §12): one editor renderer tree, launched
//! lazily for the one visible Edit view that holds the lease, niced below air, metered at 1 Hz
//! and torn down whole on stop, lease expiry, crash or budget. It is NOT a channel supervisor:
//! no program ring, standby slot, timing state or recovery thresholds are touched, and nothing
//! here is on the frame path.
//!
//! This slice is the lifecycle and the guard. Load/seek/play/capture and the frame relay need
//! the renderer's editor role (ADR 0145 §1, §8–§10); until that exists the renderer refuses the
//! role at start, so a lease ends `failed` with the UI's plain wording, never a fake frame.
use crate::children::{self, ChildHandle, Kind, Launch};
use crate::designed::api::{
    EditorFailure, EditorHealth, Issue, PreviewSourceKind, PreviewStart, PreviewStatus,
};
use crate::editor::session::SessionBus;
use crate::health::{ChildHealth, HealthState};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, oneshot};

/// UI.md / ADR 0145 §12 wording. Resource refusals go to Usopp for review (`wording_needed`).
pub mod wording {
    pub const DID_NOT_START: &str = "Preview renderer didn't start.";
    pub const STOPPED_OVER_BUDGET: &str = "Preview stopped to protect playout.";
    pub const CRASHED: &str = "Preview renderer stopped unexpectedly.";
    pub const LEASE_HELD: &str = "Another view is already previewing. Close it to preview here.";
    pub const LEASE_GONE: &str = "This preview has ended. Start it again.";
    pub const PRIORITY: &str = "Preview renderer couldn't be started at low priority.";
}

/// ADR 0145 §6 figures for the 8 GB reference; one place, so a future amendment is one edit.
pub const SOFT_MIB: u64 = 640;
pub const STOP_MIB: u64 = 768;
pub const COMBINED_MIB: u64 = 6144;
/// ADR 0145 §2: a visible view renews every 2 s; the lease expires after 6 s.
pub const LEASE_TTL: Duration = Duration::from_secs(6);
/// ADR 0145 §4: the editing/scrub cap. Reported in health; enforced in the editor role.
pub const CAP_FPS: u32 = 10;
/// Consecutive 1 Hz samples over [`STOP_MIB`] that stop the tree (ADR 0145 §6).
const OVER_STOP_SAMPLES: u32 = 2;

#[derive(Debug, Clone)]
pub struct PreviewConfig {
    pub renderer_exe: PathBuf,
    pub cache_dir: PathBuf,
    pub soft_mib: u64,
    pub stop_mib: u64,
    pub combined_mib: u64,
    pub lease_ttl: Duration,
    /// Between spawn and `Hello`; [`Kind::Renderer`]'s bound for the engine.
    pub hello_timeout: Duration,
    /// The 1 Hz tick (tests shorten it).
    pub tick: Duration,
}

impl PreviewConfig {
    pub fn new(renderer_exe: PathBuf, cache_dir: PathBuf) -> Self {
        Self {
            renderer_exe,
            cache_dir,
            soft_mib: SOFT_MIB,
            stop_mib: STOP_MIB,
            combined_mib: COMBINED_MIB,
            lease_ttl: LEASE_TTL,
            hello_timeout: Kind::Renderer.hello_timeout(),
            tick: Duration::from_secs(1),
        }
    }
}

/// One 1 Hz memory sample (ADR 0145 §6): the editor tree (parent plus every descendant) and
/// the conservative noPlayout + noComms summed RSS, both in MiB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sample {
    pub tree_mib: u64,
    pub combined_mib: u64,
}

/// Measures the editor tree; `None` when the OS does not say. Runs on the blocking pool.
pub trait Meter: Send + 'static {
    fn sample(&mut self, root_pid: u32) -> Option<Sample>;
}

/// The existing `sysinfo` facility (GAP-H6); process list refreshed with memory only.
pub struct SysinfoMeter {
    system: Option<sysinfo::System>,
}
impl Default for SysinfoMeter {
    fn default() -> Self {
        Self {
            system: sysinfo::System::new().ok(),
        }
    }
}
impl Meter for SysinfoMeter {
    fn sample(&mut self, root_pid: u32) -> Option<Sample> {
        let system = self.system.as_mut()?;
        system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::All,
            true,
            sysinfo::ProcessRefreshKind::nothing().with_memory(),
        );
        let processes = system.processes();
        let mut tree = vec![sysinfo::Pid::from_u32(root_pid)];
        let mut tree_bytes = 0u64;
        let mut i = 0;
        while i < tree.len() {
            let pid = tree[i];
            i += 1;
            if let Some(p) = processes.get(&pid) {
                tree_bytes += p.memory();
            }
            for (child, p) in processes {
                if p.parent() == Some(pid) && !tree.contains(child) {
                    tree.push(*child);
                }
            }
        }
        let combined_bytes: u64 = processes
            .values()
            .filter(|p| {
                let name = p.name().to_string_lossy().to_ascii_lowercase();
                name.starts_with("noplayout") || name.contains("nocomms")
            })
            .map(|p| p.memory())
            .sum();
        Some(Sample {
            tree_mib: tree_bytes / (1024 * 1024),
            combined_mib: combined_bytes / (1024 * 1024),
        })
    }
}

/// Lowers the editor tree's scheduling priority (ADR 0145 §5); the label goes to Health.
/// A failure fails preview startup closed, air continues.
pub trait Priority: Send + Sync + 'static {
    fn lower(&self, pid: u32) -> Result<String, String>;
}

/// nice +10 (unix) / BELOW_NORMAL_PRIORITY_CLASS (Windows) on the browser parent; CEF helpers
/// inherit it. Existing pinned libc / windows-sys facilities only.
pub struct OsPriority;
impl Priority for OsPriority {
    #[cfg(unix)]
    fn lower(&self, pid: u32) -> Result<String, String> {
        let id = libc::id_t::try_from(pid).map_err(|_| "pid out of range".to_owned())?;
        // SAFETY: setpriority has no memory-safety preconditions; it fails with -1/errno.
        let rc = unsafe { libc::setpriority(libc::PRIO_PROCESS, id, 10) };
        if rc == 0 {
            Ok("nice +10".into())
        } else {
            Err(std::io::Error::last_os_error().to_string())
        }
    }
    #[cfg(windows)]
    fn lower(&self, pid: u32) -> Result<String, String> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            BELOW_NORMAL_PRIORITY_CLASS, OpenProcess, PROCESS_SET_INFORMATION, SetPriorityClass,
        };
        // SAFETY: plain Win32 calls on a handle we open and close here.
        unsafe {
            let handle = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
            if handle.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let ok = SetPriorityClass(handle, BELOW_NORMAL_PRIORITY_CLASS) != 0;
            let err = std::io::Error::last_os_error();
            CloseHandle(handle);
            if ok {
                Ok("below normal".into())
            } else {
                Err(err.to_string())
            }
        }
    }
    #[cfg(not(any(unix, windows)))]
    fn lower(&self, _pid: u32) -> Result<String, String> {
        Err("no priority facility on this platform".into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewError {
    /// Another lease is active (ADR 0145 §2): the second view may edit and save, not preview.
    LeaseHeld,
    /// No such lease, or it ended (stopped, expired, or superseded).
    LeaseGone,
    /// The supervisor is not running.
    Unavailable,
}

/// Health's editor block (ADR 0145 §12): separate from every channel row.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorPreviewHealth {
    /// `idle` | `starting` | `running` | `failed` | `stopped`
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lease_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree_mib: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combined_mib: Option<u64>,
    pub soft_mib: u64,
    pub stop_mib: u64,
    pub combined_limit_mib: u64,
    /// `false` while combined RSS is over the line: new loads/captures are refused (§6).
    pub admission: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    pub cap_fps: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cef_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_failure: Option<EditorFailure>,
}

enum Phase {
    Starting,
    Failed(Vec<Issue>),
    Stopped,
}

struct Lease {
    id: String,
    source_kind: PreviewSourceKind,
    document_revision: u64,
    request_id: String,
    edit_sequence: u64,
    renewed_at: Instant,
    phase: Phase,
}

enum Msg {
    Start(
        PreviewStart,
        oneshot::Sender<Result<PreviewStatus, PreviewError>>,
    ),
    Renew(String, oneshot::Sender<Result<PreviewStatus, PreviewError>>),
    Stop(String, oneshot::Sender<Result<PreviewStatus, PreviewError>>),
    State(String, oneshot::Sender<Result<PreviewStatus, PreviewError>>),
    Shutdown(oneshot::Sender<()>),
}

#[derive(Clone)]
pub struct PreviewHandle {
    tx: mpsc::Sender<Msg>,
    status: broadcast::Sender<PreviewStatus>,
    sessions: SessionBus,
}

impl std::fmt::Debug for PreviewHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreviewHandle")
    }
}

impl PreviewHandle {
    pub fn start(
        config: PreviewConfig,
        meter: Box<dyn Meter>,
        priority: Arc<dyn Priority>,
        health: HealthState,
    ) -> Self {
        let (tx, rx) = mpsc::channel(32);
        let (status, _) = broadcast::channel(64);
        let sessions = SessionBus::default();
        let actor = Actor {
            config,
            meter: Some(meter),
            priority,
            health,
            lease: None,
            tree: None,
            launching: None,
            priority_label: None,
            cef_version: None,
            last_sample: None,
            over_stop: 0,
            last_failure: None,
            status: status.clone(),
            sessions: sessions.clone(),
            next_page_inc: 1,
        };
        // Health shows `idle` from the moment the supervisor exists.
        actor.publish_health();
        tokio::spawn(actor.run(rx));
        Self {
            tx,
            status,
            sessions,
        }
    }

    /// The editor page sessions (`/ws/editor/{session}`), one per lease, named by lease id.
    pub fn sessions(&self) -> &SessionBus {
        &self.sessions
    }

    /// Lifecycle frames for `/ws/events` (`editorPreview`).
    pub fn subscribe(&self) -> broadcast::Receiver<PreviewStatus> {
        self.status.subscribe()
    }

    async fn ask(
        &self,
        make: impl FnOnce(oneshot::Sender<Result<PreviewStatus, PreviewError>>) -> Msg,
    ) -> Result<PreviewStatus, PreviewError> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(make(tx))
            .await
            .map_err(|_| PreviewError::Unavailable)?;
        rx.await.map_err(|_| PreviewError::Unavailable)?
    }
    /// Acquire the lease and launch the tree (ADR 0145 §2).
    pub async fn start_preview(&self, start: PreviewStart) -> Result<PreviewStatus, PreviewError> {
        self.ask(|r| Msg::Start(start, r)).await
    }
    pub async fn renew(&self, lease_id: String) -> Result<PreviewStatus, PreviewError> {
        self.ask(|r| Msg::Renew(lease_id, r)).await
    }
    /// Closes the whole tree at once; the lease is released (ADR 0145 §2).
    pub async fn stop(&self, lease_id: String) -> Result<PreviewStatus, PreviewError> {
        self.ask(|r| Msg::Stop(lease_id, r)).await
    }
    pub async fn state(&self, lease_id: String) -> Result<PreviewStatus, PreviewError> {
        self.ask(|r| Msg::State(lease_id, r)).await
    }
    /// Engine shutdown: tear the tree down and stop the actor.
    pub async fn shutdown(&self) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Shutdown(tx)).await.is_ok() {
            let _ = rx.await;
        }
    }
}

type LaunchResult = Result<ChildHandle, children::LaunchError>;

struct Actor {
    config: PreviewConfig,
    /// Taken while a blocking sample runs; back afterwards.
    meter: Option<Box<dyn Meter>>,
    priority: Arc<dyn Priority>,
    health: HealthState,
    lease: Option<Lease>,
    tree: Option<ChildHandle>,
    /// A launch in flight; aborting it kills the spawned process (`kill_on_drop`).
    launching: Option<(tokio::task::JoinHandle<()>, oneshot::Receiver<LaunchResult>)>,
    priority_label: Option<String>,
    cef_version: Option<String>,
    last_sample: Option<Sample>,
    over_stop: u32,
    last_failure: Option<EditorFailure>,
    status: broadcast::Sender<PreviewStatus>,
    sessions: SessionBus,
    /// Monotonic across leases of this supervisor, so a page from an older lease is `superseded`.
    next_page_inc: u64,
}

impl Actor {
    async fn run(mut self, mut rx: mpsc::Receiver<Msg>) {
        let mut tick = tokio::time::interval(self.config.tick);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                msg = rx.recv() => match msg {
                    None => { self.teardown().await; return; }
                    Some(Msg::Shutdown(done)) => {
                        self.teardown().await;
                        let _ = done.send(());
                        return;
                    }
                    Some(Msg::Start(start, reply)) => { let _ = reply.send(self.start(start)); }
                    Some(Msg::Renew(id, reply)) => { let _ = reply.send(self.renew(&id)); }
                    Some(Msg::Stop(id, reply)) => { let _ = reply.send(self.stop(&id).await); }
                    Some(Msg::State(id, reply)) => { let _ = reply.send(self.state_of(&id)); }
                },
                launched = async {
                    match &mut self.launching {
                        Some((_, rx)) => rx.await,
                        None => std::future::pending().await,
                    }
                } => {
                    self.launching = None;
                    self.on_launched(launched.unwrap_or(Err(children::LaunchError::Protocol {
                        kind: "renderer",
                        detail: "the launch task stopped".into(),
                    }))).await;
                }
                _ = async {
                    match &self.tree {
                        Some(tree) => tree.wait_exit().await,
                        None => std::future::pending().await,
                    }
                } => {
                    self.on_exit().await;
                }
                _ = tick.tick() => {
                    self.on_tick().await;
                }
            }
        }
    }

    fn status(&self, lease: &Lease) -> PreviewStatus {
        let health = Some(EditorHealth {
            rss_bytes: self
                .last_sample
                .map(|s| s.tree_mib * 1024 * 1024)
                .unwrap_or(0),
            cap_fps: CAP_FPS,
            cef_version: self.cef_version.clone().unwrap_or_default(),
            gpu: None,
            priority: self
                .priority_label
                .clone()
                .unwrap_or_else(|| "unset".into()),
            lag_ms: None,
            last_failure: self.last_failure.clone(),
        });
        let (source_kind, lease_id, document_revision, request_id, edit_sequence) = (
            lease.source_kind,
            lease.id.clone(),
            lease.document_revision,
            lease.request_id.clone(),
            lease.edit_sequence,
        );
        match &lease.phase {
            Phase::Starting => PreviewStatus::Starting {
                source_kind,
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash: None,
                health,
            },
            Phase::Failed(issues) => PreviewStatus::Failed {
                source_kind,
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash: None,
                issues: issues.clone(),
                health,
            },
            Phase::Stopped => PreviewStatus::Stopped {
                source_kind,
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash: None,
                health,
            },
        }
    }

    fn phase_name(&self) -> &'static str {
        match &self.lease {
            None => "idle",
            Some(l) => match l.phase {
                Phase::Starting => "starting",
                Phase::Failed(_) => "failed",
                Phase::Stopped => "stopped",
            },
        }
    }

    fn admission(&self) -> bool {
        self.last_sample
            .is_none_or(|s| s.combined_mib <= self.config.combined_mib)
    }

    fn publish_health(&self) {
        self.health.publish_editor(EditorPreviewHealth {
            state: self.phase_name().into(),
            lease_id: self.lease.as_ref().map(|l| l.id.clone()),
            pid: self.tree.as_ref().and_then(|t| t.pid),
            tree_mib: self.last_sample.map(|s| s.tree_mib),
            combined_mib: self.last_sample.map(|s| s.combined_mib),
            soft_mib: self.config.soft_mib,
            stop_mib: self.config.stop_mib,
            combined_limit_mib: self.config.combined_mib,
            admission: self.admission(),
            priority: self.priority_label.clone(),
            cap_fps: CAP_FPS,
            cef_version: self.cef_version.clone(),
            last_failure: self.last_failure.clone(),
        });
    }

    fn announce(&self) {
        if let Some(lease) = &self.lease {
            let _ = self.status.send(self.status(lease));
        }
        self.publish_health();
    }

    /// Whether `lease` still owns the preview: active (starting/running) and renewed in time.
    fn lease_active(&self, now: Instant) -> bool {
        self.lease.as_ref().is_some_and(|l| {
            matches!(l.phase, Phase::Starting)
                && now.duration_since(l.renewed_at) <= self.config.lease_ttl
        })
    }

    fn start(&mut self, start: PreviewStart) -> Result<PreviewStatus, PreviewError> {
        let now = Instant::now();
        if self.lease_active(now) {
            return Err(PreviewError::LeaseHeld);
        }
        // A previous lease (failed/stopped/expired) gives way; its tree is already gone or
        // is torn down with it.
        self.abort_launch();
        if let Some(tree) = self.tree.take() {
            tokio::spawn(async move {
                let _ = tree.shutdown().await;
            });
        }
        let (source_kind, document_revision, request_id, edit_sequence) = match &start {
            PreviewStart::Designed {
                document_revision,
                request_id,
                edit_sequence,
                ..
            } => (
                PreviewSourceKind::Designed,
                *document_revision,
                request_id.clone(),
                *edit_sequence,
            ),
            PreviewStart::Coded {
                document_revision,
                request_id,
                edit_sequence,
                ..
            } => (
                PreviewSourceKind::Coded,
                *document_revision,
                request_id.clone(),
                *edit_sequence,
            ),
        };
        // The editor page's registration identity (ADR 0156 §11): injected into the page by
        // the renderer after load, checked by the session exactly as the program page's.
        let page_inc = self.next_page_inc;
        self.next_page_inc += 1;
        let id = crate::new_token();
        self.sessions.open(&id, page_inc, crate::new_token());
        self.lease = Some(Lease {
            id,
            source_kind,
            document_revision,
            request_id,
            edit_sequence,
            renewed_at: now,
            phase: Phase::Starting,
        });
        self.last_failure = None;
        self.over_stop = 0;
        self.last_sample = None;
        self.priority_label = None;
        self.cef_version = None;
        self.spawn_launch();
        self.announce();
        Ok(self.status(self.lease.as_ref().expect("just set")))
    }

    fn spawn_launch(&mut self) {
        let spec = Launch {
            kind: Kind::Renderer,
            exe: self.config.renderer_exe.clone(),
            args: vec![
                "--role".into(),
                "editor".into(),
                "--cache-dir".into(),
                self.config.cache_dir.clone().into_os_string(),
            ],
            output_format: None,
            env_remove: Vec::new(),
            monitor: None,
        };
        // The editor's own health slot (ADR 0145 §12): never a channel's renderer row.
        let slot = Arc::new(RwLock::new(ChildHealth::starting()));
        let timeout = self.config.hello_timeout;
        let (tx, rx) = oneshot::channel();
        let task = tokio::spawn(async move {
            let _ = tx.send(children::launch_within(spec, slot, timeout).await);
        });
        self.launching = Some((task, rx));
    }

    fn abort_launch(&mut self) {
        if let Some((task, _)) = self.launching.take() {
            task.abort();
        }
    }

    fn fail(&mut self, reason_code: &str, reason: &str, technical: Option<String>) {
        if let Some(t) = &technical {
            tracing::warn!(reason_code, "{reason} ({t})");
        } else {
            tracing::warn!(reason_code, "{reason}");
        }
        self.last_failure = Some(EditorFailure {
            reason_code: reason_code.into(),
            reason: reason.into(),
        });
        self.health.event(
            crate::health::EventTone::Warn,
            format!("editor preview: {reason}"),
        );
        if let Some(lease) = &mut self.lease {
            lease.phase = Phase::Failed(vec![Issue {
                reason_code: reason_code.into(),
                reason: reason.into(),
                r#where: "Preview".into(),
                technical,
                schema_path: None,
            }]);
            self.sessions.close(&lease.id);
        }
    }

    async fn on_launched(&mut self, result: LaunchResult) {
        let Some(lease) = &self.lease else {
            // Stopped while starting: the process is already gone with the aborted task, or
            // goes now.
            if let Ok(tree) = result {
                let _ = tree.shutdown().await;
            }
            return;
        };
        if !matches!(lease.phase, Phase::Starting) {
            if let Ok(tree) = result {
                let _ = tree.shutdown().await;
            }
            return;
        }
        match result {
            Err(e) => {
                self.fail(
                    "rendererStart",
                    wording::DID_NOT_START,
                    Some(e.plain_reason()),
                );
            }
            Ok(tree) => {
                if let noplayout_proto::Hello::Renderer(r) = &tree.hello {
                    self.cef_version = Some(r.cef_version.clone());
                }
                match tree
                    .pid
                    .ok_or_else(|| "no pid".to_owned())
                    .and_then(|pid| self.priority.lower(pid))
                {
                    Ok(label) => {
                        self.priority_label = Some(label);
                        self.tree = Some(tree);
                    }
                    Err(e) => {
                        // ADR 0145 §5: fail closed, air continues.
                        let _ = tree.shutdown().await;
                        self.fail("priority", wording::PRIORITY, Some(e));
                    }
                }
            }
        }
        self.announce();
    }

    async fn on_exit(&mut self) {
        self.tree = None;
        if self
            .lease
            .as_ref()
            .is_some_and(|l| matches!(l.phase, Phase::Starting))
        {
            // ADR 0145 §12: a crash ends only this tree; drafts live in the store; no
            // auto-restart, the UI's Try again starts a new lease.
            self.fail("rendererExited", wording::CRASHED, None);
        }
        self.announce();
    }

    async fn teardown(&mut self) {
        self.abort_launch();
        if let Some(l) = &self.lease {
            self.sessions.close(&l.id);
        }
        if let Some(tree) = self.tree.take() {
            let _ = tree.shutdown().await;
        }
    }

    fn renew(&mut self, id: &str) -> Result<PreviewStatus, PreviewError> {
        let now = Instant::now();
        let active = self.lease_active(now);
        match &mut self.lease {
            Some(l) if l.id == id && active => {
                l.renewed_at = now;
                Ok(self.status(self.lease.as_ref().expect("checked")))
            }
            Some(l) if l.id == id => Err(PreviewError::LeaseGone),
            _ => Err(PreviewError::LeaseGone),
        }
    }

    async fn stop(&mut self, id: &str) -> Result<PreviewStatus, PreviewError> {
        match &self.lease {
            Some(l) if l.id == id => {}
            _ => return Err(PreviewError::LeaseGone),
        }
        self.teardown().await;
        if let Some(l) = &mut self.lease {
            l.phase = Phase::Stopped;
        }
        self.announce();
        Ok(self.status(self.lease.as_ref().expect("checked")))
    }

    fn state_of(&self, id: &str) -> Result<PreviewStatus, PreviewError> {
        match &self.lease {
            Some(l) if l.id == id => Ok(self.status(l)),
            _ => Err(PreviewError::LeaseGone),
        }
    }

    async fn on_tick(&mut self) {
        let now = Instant::now();
        // Lease expiry (ADR 0145 §2): a UI that stopped renewing lost the preview; the tree
        // goes at once and the lease ends.
        if let Some(l) = &self.lease
            && matches!(l.phase, Phase::Starting)
            && now.duration_since(l.renewed_at) > self.config.lease_ttl
        {
            tracing::info!(lease = %l.id, "editor preview lease expired; tree closed");
            self.teardown().await;
            if let Some(l) = &mut self.lease {
                l.phase = Phase::Stopped;
            }
            self.announce();
            return;
        }
        let Some(pid) = self.tree.as_ref().and_then(|t| t.pid) else {
            return;
        };
        let Some(mut meter) = self.meter.take() else {
            return;
        };
        let sampled = tokio::task::spawn_blocking(move || {
            let sample = meter.sample(pid);
            (meter, sample)
        })
        .await;
        let Ok((meter, sample)) = sampled else {
            return;
        };
        self.meter = Some(meter);
        let Some(sample) = sample else {
            return;
        };
        self.last_sample = Some(sample);
        if sample.tree_mib > self.config.stop_mib {
            self.over_stop += 1;
        } else {
            self.over_stop = 0;
        }
        if sample.tree_mib > self.config.soft_mib {
            tracing::warn!(
                tree_mib = sample.tree_mib,
                soft_mib = self.config.soft_mib,
                "editor tree over its soft budget"
            );
        }
        if self.over_stop >= OVER_STOP_SAMPLES {
            // ADR 0145 §6: two consecutive samples over the line stop ONLY the editor tree.
            self.teardown().await;
            self.fail(
                "overBudget",
                wording::STOPPED_OVER_BUDGET,
                Some(format!(
                    "editor tree {} MiB over {} MiB on {} samples",
                    sample.tree_mib, self.config.stop_mib, OVER_STOP_SAMPLES
                )),
            );
            self.announce();
            return;
        }
        self.publish_health();
    }
}

#[cfg(all(test, unix))]
mod tests;
