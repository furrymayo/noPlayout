//! The editor preview supervisor (ADR 0145 §2, §5, §6, §12): one editor renderer tree, launched
//! lazily for the one visible Edit view that holds the lease, niced below air, metered at 1 Hz
//! and torn down whole on stop, lease expiry, crash or budget. It is NOT a channel supervisor:
//! no program ring, standby slot, timing state or recovery thresholds are touched, and nothing
//! here is on the frame path.
//!
//! Browser/relay checkpoint: after Hello and priority lowering the supervisor sends OpenEditor
//! for the lease's private page at full raster. Its own monitor socket receives 960×540 q80
//! JPEGs. No viewers means cap 0; a viewer means cap 10. The existing 1 Hz tree guard and
//! self-only teardown remain in force.
//!
//! TODO(M5-E): capture/download HTTP consumers and Save thumbnails remain;
//! see STATUS.md and ADR 0156. Transient loads enter running only on a load-bound paint. Do not expose
//! the raw frame/identity watches as a finished transport by stamping a cached JPEG with a
//! newer observation. The HTTP frame route pairs exact sequences, never independent latest values.
use crate::children::{self, ChildHandle, Kind, Launch};
use crate::designed::Raster;
use crate::designed::api::{
    EditorFailure, EditorHealth, Issue, PreviewSourceKind, PreviewStart, PreviewStatus,
};
use crate::editor::session::SessionBus;
use crate::health::{ChildHealth, HealthState};
use noplayout_proto::{Down, EditorConfig, Event, MonitorConfig};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
mod coded;
pub use coded::CodedDraft;
mod capture;
mod control;

mod load;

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
/// ADR 0145 §4: the editing/scrub cap and the segment-playback cap, sent as `EditorCap`.
pub const CAP_FPS: u32 = 10;
pub const PLAYBACK_CAP_FPS: u32 = 30;
/// Bounds inline encoding and slow-socket memory, independently of the single live lease.
pub const MAX_FRAME_VIEWERS: usize = 4;
/// franky round 5 Q3 (a): the canvas relay's JPEG size and quality; every paint is relayed.
pub const RELAY_MONITOR: MonitorConfig = MonitorConfig {
    width: 960,
    height: 540,
    quality: 80,
    every_n: 1,
};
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
    /// The engine's private loopback origin, where the editor page lives
    /// (`http://127.0.0.1:{port}/host/editor.html?session=<leaseId>`).
    pub port: u16,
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
            port: 0,
        }
    }

    pub fn with_port(mut self, port: u16) -> Self {
        self.port = port;
        self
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
    /// A command belongs to an older saved base or edit sequence.
    Stale,
    /// Input must pass the frozen raster schema before any CEF process is created.
    Invalid,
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
    /// Cumulative unmatched editor BeginFrame pairs in the current renderer tree.
    pub dropped_frames: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cef_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_failure: Option<EditorFailure>,
}

/// The loaded draft and the page's last observed playback state: what makes a lease `running`
/// and each exact frame's identity (ADR 0145 §8). Set only by an identified, load-bound paint.
#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    pub frame_seq: u64,
    pub draft_hash: String,
    pub segment_id: Option<String>,
    pub time_ms: f64,
    pub paused: bool,
    pub looping: bool,
}

enum Phase {
    Starting,
    Running(Live),
    Failed(Vec<Issue>),
    Stopped,
}

impl Phase {
    /// The tree is wanted while starting or running.
    fn is_live(&self) -> bool {
        matches!(self, Phase::Starting | Phase::Running(_))
    }

    /// The last identified paint, never a command's latest unpaired observation.
    fn live(&self) -> Option<&Live> {
        match self {
            Self::Running(live) => Some(live),
            _ => None,
        }
    }
}

struct Lease {
    id: String,
    document_id: String,
    graphic_version: Option<String>,
    coded: Option<coded::Loaded>,
    loaded: Option<load::Loaded>,
    draft_hash: Option<String>,
    source_kind: PreviewSourceKind,
    document_revision: u64,
    request_id: String,
    edit_sequence: u64,
    raster: Raster,
    renewed_at: Instant,
    phase: Phase,
    /// The page identity sent in `OpenEditor` (the session checks registrations against it).
    page_inc: u64,
    page_token: String,
    /// Atomically replaced sanitized playback bytes; discarded with this lease.
    draft: Option<super::drafts::Inventory>,
}

/// The identity stamped on every relayed frame (ADR 0145 §8), published for the frame route
/// while the lease is `running`; `None` otherwise, so no frame goes out without one.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameIdentity {
    pub frame_seq: u64,
    pub source_kind: PreviewSourceKind,
    pub lease_id: String,
    pub document_revision: u64,
    pub request_id: String,
    pub edit_sequence: u64,
    pub draft_hash: String,
    pub raster: Raster,
    pub segment_id: String,
    pub time_ms: f64,
}

/// What a frame-route client follows: the lease's newest relayed picture and its identity.
/// Dropping it releases the viewer (the cap goes to 0 with the last one, ADR 0145 §4).
pub struct Frames {
    pub latest: watch::Receiver<Option<Arc<crate::monitor::Latest>>>,
    pub identity: watch::Receiver<Option<FrameIdentity>>,
    _viewer: ViewerGuard,
}

struct ViewerGuard(watch::Sender<usize>);

impl Drop for ViewerGuard {
    fn drop(&mut self) {
        self.0.send_modify(|n| *n = n.saturating_sub(1));
    }
}

enum Msg {
    Capture(capture::Message),
    LoadCoded(
        crate::designed::api::PreviewIdentity,
        CodedDraft,
        oneshot::Sender<Result<PreviewStatus, PreviewError>>,
    ),
    PlayCoded(
        crate::designed::api::PreviewCommand,
        oneshot::Sender<Result<PreviewStatus, PreviewError>>,
    ),
    Control(
        control::Request,
        oneshot::Sender<Result<PreviewStatus, PreviewError>>,
    ),
    LoadDraft(
        crate::designed::api::PreviewIdentity,
        super::drafts::Inventory,
        oneshot::Sender<Result<PreviewStatus, PreviewError>>,
    ),
    Start(
        PreviewStart,
        oneshot::Sender<Result<PreviewStatus, PreviewError>>,
    ),
    Renew(String, oneshot::Sender<Result<PreviewStatus, PreviewError>>),
    Stop(String, oneshot::Sender<Result<PreviewStatus, PreviewError>>),
    State(String, oneshot::Sender<Result<PreviewStatus, PreviewError>>),
    #[cfg(test)]
    InstallDraft(
        String,
        super::drafts::Inventory,
        oneshot::Sender<Result<(), PreviewError>>,
    ),
    DraftAsset(
        String,
        String,
        String,
        oneshot::Sender<Option<super::drafts::Asset>>,
    ),
    Shutdown(oneshot::Sender<()>),
}

#[derive(Clone)]
pub struct PreviewHandle {
    tx: mpsc::Sender<Msg>,
    status: broadcast::Sender<PreviewStatus>,
    sessions: SessionBus,
    hub: crate::monitor::Hub,
    identity: watch::Sender<Option<FrameIdentity>>,
    viewers: watch::Sender<usize>,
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
        // The editor's own relay (ADR 0145 §8): the same newest-cell + credit pattern as the
        // channels' monitor, keyed by lease id, never a channel's program/preview cells.
        let hub = crate::monitor::Hub::new();
        let (identity, _) = watch::channel(None);
        let (viewers, viewers_rx) = watch::channel(0usize);
        let actor = Actor {
            config,
            meter: Some(meter),
            priority,
            health,
            lease: None,
            tree: None,
            events: None,
            launching: None,
            priority_label: None,
            cef_version: None,
            last_sample: None,
            over_stop: 0,
            last_failure: None,
            status: status.clone(),
            sessions: sessions.clone(),
            next_page_inc: 1,
            hub: hub.clone(),
            identity: identity.clone(),
            viewers: viewers_rx,
            cap_sent: None,
            dropped_frames: 0,
            loading: None,
            controls: control::Controls::default(),
            capture_token: None,
            capture_pending: None,
            captures: capture::Artifacts::default(),
            next_capture: 1,
        };
        // Health shows `idle` from the moment the supervisor exists.
        actor.publish_health();
        tokio::spawn(actor.run(rx));
        Self {
            tx,
            status,
            sessions,
            hub,
            identity,
            viewers,
        }
    }

    /// The editor page sessions (`/ws/editor/{session}`), one per lease, named by lease id.
    pub fn sessions(&self) -> &SessionBus {
        &self.sessions
    }

    /// Validated immutable authoring draft; never a publication or an arbitrary URL.
    pub async fn load_coded(
        &self,
        identity: crate::designed::api::PreviewIdentity,
        draft: CodedDraft,
    ) -> Result<PreviewStatus, PreviewError> {
        self.ask(|r| Msg::LoadCoded(identity, draft, r)).await
    }

    pub async fn play_coded(
        &self,
        command: crate::designed::api::PreviewCommand,
    ) -> Result<PreviewStatus, PreviewError> {
        self.ask(|r| Msg::PlayCoded(command, r)).await
    }

    /// Validated immutable authoring draft; never a publication or an arbitrary URL.
    pub async fn load_draft(
        &self,
        identity: crate::designed::api::PreviewIdentity,
        draft: super::drafts::Inventory,
    ) -> Result<PreviewStatus, PreviewError> {
        self.ask(|r| Msg::LoadDraft(identity, draft, r)).await
    }

    /// D14 asset-route fixture seam. Production uses load_draft so installing bytes cannot
    /// bypass load-incarnation binding or strand an earlier private instance.
    #[cfg(test)]
    pub async fn install_draft(
        &self,
        lease: String,
        draft: super::drafts::Inventory,
    ) -> Result<(), PreviewError> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Msg::InstallDraft(lease, draft, tx))
            .await
            .map_err(|_| PreviewError::Unavailable)?;
        rx.await.map_err(|_| PreviewError::Unavailable)?
    }

    /// Frozen Designed controls; completes only after the page result AND its load-bound paint.
    pub async fn command(
        &self,
        command: crate::designed::api::PreviewCommand,
    ) -> Result<PreviewStatus, PreviewError> {
        let request = control::Request::parse(command)?;
        self.ask(|reply| Msg::Control(request, reply)).await
    }

    pub async fn draft_asset(
        &self,
        lease: String,
        hash: String,
        key: String,
    ) -> Option<super::drafts::Asset> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Msg::DraftAsset(lease, hash, key, tx))
            .await
            .ok()?;
        rx.await.ok().flatten()
    }

    /// Follow a lease's relayed pictures (the frame route). `None` for a lease that is not
    /// open. Counts as a viewer until dropped.
    pub fn frames(&self, lease_id: &str) -> Option<Frames> {
        let latest = self
            .hub
            .subscribe(lease_id, noplayout_proto::MonitorSource::Preview)?;
        if !self.viewers.send_if_modified(|n| {
            if *n >= MAX_FRAME_VIEWERS {
                return false;
            }
            *n += 1;
            true
        }) {
            return None;
        }
        Some(Frames {
            latest,
            identity: self.identity.subscribe(),
            _viewer: ViewerGuard(self.viewers.clone()),
        })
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
    capture_token: Option<String>,
    capture_pending: Option<capture::actor::Pending>,
    captures: capture::Artifacts,
    next_capture: u64,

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
    /// The tree's events (`EditorLoaded`, `EditorTerminated`, …), taken from the handle.
    events: Option<mpsc::UnboundedReceiver<Event>>,
    /// The editor's relay, keyed by lease id (ADR 0145 §8).
    hub: crate::monitor::Hub,
    identity: watch::Sender<Option<FrameIdentity>>,
    /// Frame-route viewers of the current lease; the cap follows it (ADR 0145 §4).
    viewers: watch::Receiver<usize>,
    /// The last `EditorCap` sent to the tree; `None` before `OpenEditor`.
    cap_sent: Option<u8>,
    dropped_frames: u64,
    loading: Option<tokio::task::JoinHandle<Result<(), String>>>,
    controls: control::Controls,
}

impl Actor {
    async fn run(mut self, mut rx: mpsc::Receiver<Msg>) {
        let mut tick = tokio::time::interval(self.config.tick);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            self.drive_coded_load();
            self.drive_load();
            self.drive_controls();
            let control_deadline = self
                .capture_pending
                .as_ref()
                .map(|p| p.deadline)
                .or_else(|| self.controls.deadline())
                .or_else(|| {
                    self.lease
                        .as_ref()
                        .and_then(|l| l.coded.as_ref())
                        .and_then(coded::Loaded::deadline)
                });
            tokio::select! {
                msg = rx.recv() => match msg {
                    None => { self.teardown().await; return; }
                    Some(Msg::Shutdown(done)) => {
                        self.teardown().await;
                        let _ = done.send(());
                        return;
                    }
                    Some(Msg::Capture(message))=>self.capture_message(message).await,
                    Some(Msg::Start(start, reply)) => { let result=if self.capture_token.is_none(){self.start(start)}else{Err(PreviewError::Unavailable)};let _ = reply.send(result); }
                    Some(Msg::LoadCoded(identity, draft, reply)) => { let result=if self.capture_token.is_none(){self.load_coded(identity,draft)}else{Err(PreviewError::Unavailable)}; let _ = reply.send(result); }
                    Some(Msg::PlayCoded(command, reply)) => {if self.capture_token.is_none(){self.play_coded(command,reply)}else{let _=reply.send(Err(PreviewError::Unavailable));}},
                    Some(Msg::Control(request, reply)) => {if self.capture_token.is_none(){self.queue_control(request,reply)}else{let _=reply.send(Err(PreviewError::Unavailable));}},
                    Some(Msg::LoadDraft(identity, draft, reply)) => { let result=if self.capture_token.is_none(){self.load_draft(identity,draft)}else{Err(PreviewError::Unavailable)};let _ = reply.send(result); }
                    Some(Msg::Renew(id, reply)) => { let _ = reply.send(self.renew(&id)); }
                    Some(Msg::Stop(id, reply)) => { let _ = reply.send(self.stop(&id).await); }
                    Some(Msg::State(id, reply)) => { let _ = reply.send(self.state_of(&id)); }
                    #[cfg(test)]
                    Some(Msg::InstallDraft(id, draft, reply)) => {
                        let result = if self.lease_active(Instant::now()) && self.lease.as_ref().is_some_and(|lease| lease.id == id) {
                            if let Some(job) = self.loading.take() { job.abort(); }
                            let lease = self.lease.as_mut().expect("checked");
                            lease.loaded = None; lease.phase = Phase::Starting;
                            lease.draft = Some(draft);
                            self.publish_identity();
                            Ok(())
                        } else { Err(PreviewError::LeaseGone) };
                        let _ = reply.send(result);
                    }
                    Some(Msg::DraftAsset(id, hash, key, reply)) => {
                        let asset = self.lease.as_ref()
                            .filter(|lease| lease.id == id && self.lease_active(Instant::now()))
                            .and_then(|lease| {
                                lease.draft.as_ref().filter(|draft| draft.hash() == hash).and_then(|draft| draft.asset(&key))
                                    .or_else(|| lease.coded.as_ref().filter(|c| c.draft.hash() == hash).and_then(|c| c.draft.asset(&key)))
                            });
                        let _ = reply.send(asset);
                    }
                },
                result = self.controls.result() => self.control_result(result).await,
                _ = async {
                    match control_deadline {
                        Some(at) => tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await,
                        None => std::future::pending().await,
                    }
                } => {
                    self.teardown().await;
                    self.fail("editorCommand", wording::CRASHED, Some("editor command did not obtain its identified paint before the command deadline".into())); self.announce();
                },
                loaded = async {
                    match &mut self.loading { Some(job) => job.await, None => std::future::pending().await }
                } => {
                    self.loading = None;
                    if let Err(why) = loaded.unwrap_or_else(|e| Err(e.to_string())) {
                        self.teardown().await;
                        self.fail("draftLoad", wording::DID_NOT_START, Some(why)); self.announce();
                    } else {
                        self.coded_acknowledged();
                    }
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
                event = async {
                    match &mut self.events {
                        Some(rx) => rx.recv().await,
                        None => std::future::pending().await,
                    }
                } => match event {
                    Some(event) => self.on_event(event).await,
                    None => self.events = None,
                },
                changed = self.viewers.changed() => {
                    if changed.is_err() {
                        // The handle is gone: no more viewers will come; the actor ends with
                        // the next message or the sender's drop above.
                        self.viewers.mark_unchanged();
                    }
                    self.send_cap().await;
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
            cap_fps: self.cap_sent.map_or(0, u32::from),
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
            Phase::Running(live) => PreviewStatus::Running {
                source_kind,
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash: live.draft_hash.clone(),
                segment_id: live.segment_id.clone(),
                time_ms: live.time_ms,
                paused: live.paused,
                r#loop: live.looping,
                health,
            },
            Phase::Starting => PreviewStatus::Starting {
                source_kind,
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash: lease.draft_hash.clone(),
                health,
            },
            Phase::Failed(issues) => PreviewStatus::Failed {
                source_kind,
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash: lease.draft_hash.clone(),
                issues: issues.clone(),
                health,
            },
            Phase::Stopped => PreviewStatus::Stopped {
                source_kind,
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash: lease.draft_hash.clone(),
                health,
            },
        }
    }

    fn phase_name(&self) -> &'static str {
        match &self.lease {
            None => "idle",
            Some(l) => match l.phase {
                Phase::Starting => "starting",
                Phase::Running(_) => "running",
                Phase::Failed(_) => "failed",
                Phase::Stopped => "stopped",
            },
        }
    }

    /// Publish the frame identity the relay stamps on pictures: the lease's while it is
    /// `running`, `None` otherwise (no picture without a draft to attribute it to).
    fn publish_identity(&self) {
        let identity = self.lease.as_ref().and_then(|l| {
            let identity = l
                .loaded
                .as_ref()
                .map(|loaded| &loaded.identity)
                .or_else(|| l.coded.as_ref().map(|loaded| &loaded.identity))?;
            l.phase.live().map(|live| FrameIdentity {
                frame_seq: live.frame_seq,
                source_kind: l.source_kind,
                lease_id: l.id.clone(),
                document_revision: identity.document_revision,
                request_id: identity.request_id.clone(),
                edit_sequence: identity.edit_sequence,
                draft_hash: live.draft_hash.clone(),
                raster: l.raster.clone(),
                segment_id: live.segment_id.clone().unwrap_or_else(|| "in".into()),
                time_ms: live.time_ms,
            })
        });
        self.identity.send_if_modified(|current| {
            if *current == identity {
                false
            } else {
                *current = identity;
                true
            }
        });
    }

    /// The cap the tree should run at now (ADR 0145 §4): 0 with no frame-route viewer (Edit
    /// hidden: nothing painted or relayed), 30 while a segment plays, else 10.
    fn wanted_cap(&self) -> u8 {
        if *self.viewers.borrow() == 0 {
            return 0;
        }
        match self.lease.as_ref().and_then(|l| l.phase.live()) {
            Some(live) if !live.paused => PLAYBACK_CAP_FPS as u8,
            _ => CAP_FPS as u8,
        }
    }

    /// Send `EditorCap` when the wanted cap differs from the last one sent (after `OpenEditor`).
    async fn send_cap(&mut self) {
        let Some(sent) = self.cap_sent else { return };
        let fps = self.wanted_cap();
        if fps == sent {
            return;
        }
        if let Some(tree) = &self.tree {
            if let Err(e) = tree.send(Down::EditorCap { fps }).await {
                tracing::debug!("editor cap not sent: {e}");
                return;
            }
            self.cap_sent = Some(fps);
            self.publish_health();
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
            cap_fps: self.cap_sent.map_or(0, u32::from),
            cef_version: self.cef_version.clone(),
            dropped_frames: self.dropped_frames,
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
            l.phase.is_live() && now.duration_since(l.renewed_at) <= self.config.lease_ttl
        })
    }

    fn start(&mut self, start: PreviewStart) -> Result<PreviewStatus, PreviewError> {
        // Serde checks shape, not the schema's raster bounds. Enforce the frozen rule at this
        // allocation boundary before a user-supplied raster can reach CEF.
        let raster = match &start {
            PreviewStart::Designed { raster, .. } | PreviewStart::Coded { raster, .. } => raster,
        };
        static RASTER: std::sync::OnceLock<jsonschema::Validator> = std::sync::OnceLock::new();
        let schema = RASTER.get_or_init(|| {
            let document: serde_json::Value =
                serde_json::from_str(crate::designed::SCHEMA).expect("frozen document schema");
            jsonschema::validator_for(
                &serde_json::json!({"$ref":"#/$defs/raster", "$defs":document["$defs"]}),
            )
            .expect("frozen raster schema")
        });
        if !schema.is_valid(&serde_json::to_value(raster).expect("raster serializes"))
            || u64::from(raster.width) * u64::from(raster.height)
                > crate::designed::MAX_RASTER_PIXELS
        {
            return Err(PreviewError::Invalid);
        }
        let now = Instant::now();
        if self.lease_active(now) {
            return Err(PreviewError::LeaseHeld);
        }
        // A previous lease (failed/stopped/expired) gives way; its tree is already gone or
        // is torn down with it.
        self.controls.cancel(PreviewError::LeaseGone);
        self.abort_launch();
        if let Some(job) = self.loading.take() {
            job.abort();
        }
        self.events = None;
        self.cap_sent = None;
        if let Some(tree) = self.tree.take() {
            tokio::spawn(async move {
                let _ = tree.shutdown().await;
            });
        }
        if let Some(old) = &self.lease {
            self.hub.remove_channel(&old.id);
            self.sessions.close(&old.id);
        }
        let (source_kind, document_revision, request_id, edit_sequence, raster) = match &start {
            PreviewStart::Designed {
                document_revision,
                request_id,
                edit_sequence,
                raster,
                ..
            } => (
                PreviewSourceKind::Designed,
                *document_revision,
                request_id.clone(),
                *edit_sequence,
                raster.clone(),
            ),
            PreviewStart::Coded {
                document_revision,
                request_id,
                edit_sequence,
                raster,
                ..
            } => (
                PreviewSourceKind::Coded,
                *document_revision,
                request_id.clone(),
                *edit_sequence,
                raster.clone(),
            ),
        };
        // The editor page's registration identity (ADR 0156 §11): injected into the page by
        // the renderer after load, checked by the session exactly as the program page's.
        let page_inc = self.next_page_inc;
        self.next_page_inc += 1;
        let page_token = crate::new_token();
        let id = crate::new_token();
        self.sessions.open(&id, page_inc, page_token.clone());
        self.lease = Some(Lease {
            id: id.clone(),
            document_id: match &start {
                PreviewStart::Designed { document_id, .. } => document_id.clone(),
                PreviewStart::Coded { graphic_id, .. } => graphic_id.clone(),
            },
            graphic_version: match &start {
                PreviewStart::Coded {
                    graphic_version, ..
                } => Some(graphic_version.clone()),
                _ => None,
            },
            coded: None,
            loaded: None,
            draft_hash: None,
            source_kind,
            document_revision,
            request_id,
            edit_sequence,
            raster,
            renewed_at: now,
            phase: Phase::Starting,
            page_inc,
            page_token,
            draft: None,
        });
        self.last_failure = None;
        self.dropped_frames = 0;
        self.over_stop = 0;
        self.last_sample = None;
        self.priority_label = None;
        self.cef_version = None;
        self.publish_identity();
        // The tree's own monitor socket (ADR 0145 §8): its frames are this lease's pictures.
        match self.hub.listen(&id) {
            Ok(tap) => self.spawn_launch(tap),
            Err(e) => self.fail(
                "rendererStart",
                wording::DID_NOT_START,
                Some(format!("editor monitor socket: {e}")),
            ),
        }
        self.announce();
        Ok(self.status(self.lease.as_ref().expect("just set")))
    }

    fn spawn_launch(&mut self, tap: crate::monitor::Tap) {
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
            monitor: Some(tap),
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
        self.cancel_native_capture();
        self.capture_token = None;
        self.controls.cancel(PreviewError::LeaseGone);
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
            lease.draft = None;
            lease.loaded = None;
            lease.phase = Phase::Failed(vec![Issue {
                reason_code: reason_code.into(),
                reason: reason.into(),
                r#where: "Preview".into(),
                technical,
                schema_path: None,
            }]);
            lease.coded = None;
            self.sessions.close(&lease.id);
            // Some failures (launch/priority/exit) bypass teardown. Close every frame
            // watcher here too, so a failed client cannot keep a viewer slot indefinitely.
            self.hub.remove_channel(&lease.id);
        }
        self.publish_identity();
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
                let mut token = None;
                if let noplayout_proto::Hello::Renderer(r) = &tree.hello {
                    self.cef_version = Some(r.cef_version.clone());
                    token = Some(r.token.clone());
                }
                match tree
                    .pid
                    .ok_or_else(|| "no pid".to_owned())
                    .and_then(|pid| self.priority.lower(pid))
                {
                    Ok(label) => {
                        self.priority_label = Some(label);
                        // Only this tree's frames count for the lease (the relay's source
                        // check); then the browser opens on the lease's private page.
                        self.hub.set_preview_source(&lease.id, token);
                        self.events = tree.take_events();
                        let cap = self.wanted_cap();
                        let open = Down::OpenEditor(EditorConfig {
                            url: format!(
                                "http://127.0.0.1:{}/host/editor.html?session={}",
                                self.config.port, lease.id
                            ),
                            width: lease.raster.width,
                            height: lease.raster.height,
                            page_inc: lease.page_inc,
                            page_token: lease.page_token.clone(),
                            cap_fps: cap,
                            monitor: RELAY_MONITOR,
                        });
                        match tree.send(open).await {
                            Ok(()) => {
                                self.cap_sent = Some(cap);
                                self.tree = Some(tree);
                            }
                            Err(e) => {
                                let _ = tree.shutdown().await;
                                self.fail("rendererStart", wording::DID_NOT_START, Some(e));
                            }
                        }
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

    /// An event from the tree (ADR 0156 §10). Program-renderer events have no meaning here.
    async fn on_event(&mut self, event: Event) {
        match event {
            Event::EditorFrameBound {
                frame,
                load_id,
                command_seq,
            } => {
                if !self.lease_active(Instant::now()) {
                    return;
                }
                let live = self
                    .lease
                    .as_mut()
                    .and_then(|lease| lease.loaded.as_mut())
                    .and_then(|loaded| loaded.accept(&frame, &load_id, command_seq));
                if let Some(live) = live {
                    self.control_paint(live);
                    self.send_cap().await;
                }
                let coded_live = self.lease.as_mut().and_then(|lease| {
                    lease.coded.as_mut().and_then(|loaded| {
                        loaded.accept(&frame, &load_id, command_seq, &lease.raster)
                    })
                });
                if let Some(live) = coded_live {
                    self.coded_paint(live);
                    self.send_cap().await;
                }
            }
            Event::EditorFramesDropped { total } => {
                self.dropped_frames = self.dropped_frames.max(total);
                self.publish_health();
            }
            Event::EditorLoaded { http_status } => {
                if (200..400).contains(&http_status) {
                    tracing::info!(http_status, "editor page loaded");
                } else {
                    self.teardown().await;
                    self.fail(
                        "pageLoad",
                        wording::DID_NOT_START,
                        Some(format!("editor page answered HTTP {http_status}")),
                    );
                    self.announce();
                }
            }
            Event::EditorFailed { why } => {
                self.teardown().await;
                self.fail("editorBrowser", wording::DID_NOT_START, Some(why));
                self.announce();
            }
            Event::EditorTerminated { status } => {
                // The page's render process died: the whole tree goes (self-only teardown,
                // ADR 0145 §12), the lease ends failed, air is untouched.
                self.teardown().await;
                self.fail("rendererExited", wording::CRASHED, Some(status));
                self.announce();
            }
            Event::Console { error: true, text } => {
                self.health.event(
                    crate::health::EventTone::Warn,
                    format!("editor page: {text}"),
                );
            }
            event @ (Event::EditorCaptured { .. } | Event::EditorCaptureFailed { .. }) => {
                self.captured_event(event)
            }
            Event::EditorClosed | Event::Console { error: false, .. } => {}
            other => tracing::debug!(?other, "editor tree event ignored"),
        }
    }

    async fn on_exit(&mut self) {
        self.controls.cancel(PreviewError::LeaseGone);
        if let Some(job) = self.loading.take() {
            job.abort();
        }
        self.tree = None;
        self.events = None;
        self.cap_sent = None;
        if self.lease.as_ref().is_some_and(|l| l.phase.is_live()) {
            // ADR 0145 §12: a crash ends only this tree; drafts live in the store; no
            // auto-restart, the UI's Try again starts a new lease.
            self.fail("rendererExited", wording::CRASHED, None);
        }
        self.announce();
    }

    async fn teardown(&mut self) {
        self.cancel_native_capture();
        self.capture_token = None;
        self.controls.cancel(PreviewError::LeaseGone);
        if let Some(job) = self.loading.take() {
            job.abort();
        }
        if let Some(lease) = &mut self.lease {
            lease.draft = None;
            lease.loaded = None;
        }
        if let Some(lease) = &mut self.lease {
            lease.coded = None;
        }
        self.abort_launch();
        self.events = None;
        self.cap_sent = None;
        if let Some(l) = &self.lease {
            self.sessions.close(&l.id);
            // The relay's cells go with the tree: a frame-route client sees the end.
            self.hub.remove_channel(&l.id);
        }
        if let Some(tree) = self.tree.take() {
            let _ = tree.shutdown().await;
        }
        // Only after this tree exits: a late native writer must not recreate an orphan PNG.
        let cache = self.config.cache_dir.clone();
        if !matches!(
            tokio::task::spawn_blocking(move || capture::actor::cleanup_spool(&cache)).await,
            Ok(Ok(()))
        ) {
            tracing::warn!(
                operation = "editor capture cleanup",
                "editor capture spool could not be removed"
            );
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
        self.publish_identity();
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
        self.captures.prune(now);
        // Lease expiry (ADR 0145 §2): a UI that stopped renewing lost the preview; the tree
        // goes at once and the lease ends.
        if let Some(l) = &self.lease
            && l.phase.is_live()
            && now.duration_since(l.renewed_at) > self.config.lease_ttl
        {
            tracing::info!(lease = %l.id, "editor preview lease expired; tree closed");
            self.teardown().await;
            if let Some(l) = &mut self.lease {
                l.phase = Phase::Stopped;
            }
            self.publish_identity();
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
