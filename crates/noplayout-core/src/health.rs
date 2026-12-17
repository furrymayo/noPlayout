//! The health document served at `GET /api/v1/health` and shown by the app.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Lifecycle of one child process as the engine sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChildState {
    /// Not launched yet, or launched and not yet said `Hello`.
    Starting,
    /// Said a valid `Hello` and answers heartbeats.
    Ok,
    /// Its executable was not found.
    Missing,
    /// Failed to start, refused, or stopped answering.
    Failed,
    /// Exited after a `Shutdown`.
    Exited,
}

/// One child process (renderer or output).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildHealth {
    pub state: ChildState,
    pub pid: Option<u32>,
    /// Package version the child reported.
    pub version: Option<String>,
    /// Renderer only: CEF version, e.g. `156.0.31`.
    pub cef_version: Option<String>,
    /// Renderer only: Chromium version under CEF.
    pub chromium_version: Option<String>,
    /// Renderer only: paints CEF delivered so far (from the last `Pong`).
    pub paints: Option<u64>,
    /// Plain-language reason when `state` is `missing` or `failed`.
    pub detail: Option<String>,
    /// Resident memory of the process in MiB, sampled about once a second by its supervisor
    /// (GAP-H6, ADR 0137 §6); `None` before the first sample or when the OS does not say.
    #[serde(default, rename = "memoryMb", skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    /// Output only: the last K5/K6 recycle (GAP-H4), for the strip's "NDI output restarted" line.
    #[serde(
        default,
        rename = "lastRestart",
        skip_serializing_if = "Option::is_none"
    )]
    pub last_restart: Option<LastRestart>,
}

/// When and why the output process was last recycled (GAP-H4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastRestart {
    pub at_utc_ms: u64,
    /// Plain words ("a sender stopped responding", "the output process exited").
    pub reason: String,
}

impl ChildHealth {
    pub fn starting() -> Self {
        Self {
            state: ChildState::Starting,
            pid: None,
            version: None,
            cef_version: None,
            chromium_version: None,
            paints: None,
            detail: None,
            memory_mb: None,
            last_restart: None,
        }
    }
}

/// Resident memory of the engine's child processes through `sysinfo`, sampled at most once
/// per [`MemorySampler::INTERVAL`] so the supervisor's heartbeat tick never pays for it twice
/// (GAP-H6). Nothing here touches the frame path.
pub struct MemorySampler {
    system: Option<sysinfo::System>,
    last: Option<Instant>,
}

impl Default for MemorySampler {
    fn default() -> Self {
        Self::new()
    }
}

impl MemorySampler {
    pub const INTERVAL: Duration = Duration::from_secs(1);

    pub fn new() -> Self {
        Self {
            system: sysinfo::System::new().ok(),
            last: None,
        }
    }

    /// `Some(pid → MiB)` when a sample was due and taken; `None` otherwise. A pid the OS does not
    /// report (gone, or not ours to read) is absent from the map.
    pub fn sample(
        &mut self,
        pids: &[u32],
        now: Instant,
    ) -> Option<std::collections::HashMap<u32, u64>> {
        if self
            .last
            .is_some_and(|t| now.duration_since(t) < Self::INTERVAL)
        {
            return None;
        }
        self.last = Some(now);
        let system = self.system.as_mut()?;
        let wanted: Vec<sysinfo::Pid> = pids.iter().map(|p| sysinfo::Pid::from_u32(*p)).collect();
        system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&wanted),
            true,
            sysinfo::ProcessRefreshKind::nothing().with_memory(),
        );
        Some(
            pids.iter()
                .filter_map(|p| {
                    let process = system.process(sysinfo::Pid::from_u32(*p))?;
                    Some((*p, process.memory() / (1024 * 1024)))
                })
                .collect(),
        )
    }
}

type MemorySample = std::collections::HashMap<u32, u64>;
type MemoryResult = (MemorySampler, Option<MemorySample>);

/// Nonblocking handoff for the supervisor: at most one blocking OS refresh in flight.
/// The sampler is created and reused on the blocking pool, never on the failure detector.
#[derive(Default)]
pub(crate) struct MemoryPoller {
    sampler: Option<MemorySampler>,
    pending: Option<tokio::sync::oneshot::Receiver<MemoryResult>>,
    last: Option<Instant>,
}

impl MemoryPoller {
    pub fn poll(&mut self, pids: &[u32], now: Instant) -> Option<MemorySample> {
        if let Some(rx) = &mut self.pending {
            match rx.try_recv() {
                Ok((sampler, sample)) => {
                    self.sampler = Some(sampler);
                    self.pending = None;
                    return sample;
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => return None,
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                    self.pending = None;
                }
            }
        }
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < MemorySampler::INTERVAL)
        {
            return None;
        }
        self.last = Some(now);
        let sampler = self.sampler.take();
        let pids = pids.to_vec();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.pending = Some(rx);
        tokio::task::spawn_blocking(move || {
            let mut sampler = sampler.unwrap_or_default();
            let sample = sampler.sample(&pids, now);
            let _ = tx.send((sampler, sample));
        });
        None
    }
}

/// The Health "Recovery" block's data for one channel (UI.md §6, PLAN §7 M4 task 6, ADR 0124
/// §5): the standby's state, each live instance's journal length (the cold-restore cost) and
/// the lag of each CEF page. Built by the channel supervisor from the host-bus `inspect` view
/// (journal lengths are counted there, never cloned) and published once per tick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryHealth {
    pub standby: StandbyHealth,
    pub instances: Vec<InstanceRecovery>,
    pub pages: Vec<PageLag>,
    /// A cold restore is in progress: no active renderer draws yet (the amber "Renderer
    /// restarted, restoring graphics…" overlay, GAP-H1).
    #[serde(default)]
    pub restoring: bool,
    /// Renderer restarts so far: warm promotions plus cold restores.
    #[serde(default)]
    pub restarts: u32,
    /// Warm failovers (standby promoted) so far.
    #[serde(default)]
    pub failovers: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_failover: Option<FailoverHealth>,
    /// When the last restore completed (the output pointed at the new renderer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_recovered: Option<RecoveredHealth>,
    /// "Renderer can't draw": the loop guard gave up (PLAN §2.13.1; GAP-H2).
    #[serde(default)]
    pub cant_draw: bool,
    /// Cold restores the loop guard has counted against the channel (0 after a quiet restore).
    #[serde(default)]
    pub tries: u32,
}

/// The last renderer failure and its recovery path (GAP-H1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailoverHealth {
    pub at_utc_ms: u64,
    /// Detection → the output pointed at the new renderer; `None` while still restoring.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
    pub kind: FailoverKind,
    /// Plain words for the failure ("no heartbeat", "the render process crashed").
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FailoverKind {
    Warm,
    Cold,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveredHealth {
    pub at_utc_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandbyHealth {
    pub state: StandbyState,
    /// §2.13.3a eligibility (`exact`, `ready-inexact`, `not-ready`); the detail behind `ready`.
    pub eligibility: crate::recovery::StandbyEligibility,
    /// Failed standby launches since the last one that succeeded (0 after a success). With
    /// `state: failed` this is the attempt count the UI shows; the supervisor retries on every
    /// heartbeat and the state stays `failed` until a launch succeeds (ADR 0124 §5).
    #[serde(default)]
    pub launch_failures: u32,
    /// The standby's on-air copies whose timers may differ from the active's (why `ready` is
    /// not `exact`; GAP-H3): the light's text, the hover and the tab ▲ derive from this.
    #[serde(default)]
    pub inexact: Vec<InexactCopy>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InexactCopy {
    pub instance_id: String,
    pub timers: Vec<TimerHealth>,
}

/// One copy of an on-air instance (the active's or the standby's; GAP-H3), from the host bus's
/// `CopyRecord`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyHealth {
    pub fidelity: CopyFidelity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebuilt_at_utc_ms: Option<u64>,
    pub timers: Vec<TimerHealth>,
}

/// UI.md §2.9 / §6: `live` (took every action as it happened), `checkpointExact` (rebuilt from
/// the graphic's own checkpoint), `replayed` (rebuilt by replaying the journal), `replayedTimed`
/// (replayed, and the graphic declared timing: its timers were restarted by replay).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CopyFidelity {
    Live,
    CheckpointExact,
    Replayed,
    ReplayedTimed,
}

impl From<crate::recovery::Fidelity> for CopyFidelity {
    fn from(f: crate::recovery::Fidelity) -> Self {
        use crate::recovery::Fidelity as F;
        match f {
            F::Live => Self::Live,
            F::Checkpointed => Self::CheckpointExact,
            F::Replayed => Self::Replayed,
            F::ReplayedTimed => Self::ReplayedTimed,
        }
    }
}

/// One exposed timer of a replayed copy (§2.13.3a): a clock may be `behindMs` (a bound); a
/// timer's `replayAgeMs` is diagnostic only; `declared` says the graphic declared it (manifest
/// or sidecar) rather than noPlayout inferring it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerHealth {
    pub label: String,
    pub kind: TimerKindHealth,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay_age_ms: Option<u64>,
    pub declared: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimerKindHealth {
    Clock,
    Timer,
}

impl TimerHealth {
    pub fn from_flag(flag: &crate::recovery::TimerFlag, declared: bool) -> Self {
        Self {
            label: flag.label.clone(),
            kind: match flag.kind {
                crate::recovery::TimerKind::Clock => TimerKindHealth::Clock,
                crate::recovery::TimerKind::Timer => TimerKindHealth::Timer,
            },
            behind_ms: flag.behind_us.map(|us| us / 1000),
            replay_age_ms: flag.replay_age_us.map(|us| us / 1000),
            declared,
        }
    }
}

impl CopyHealth {
    pub fn from_record(r: &crate::recovery::CopyRecord) -> Self {
        let declared = r.declaration_source != crate::recovery::DeclarationSource::Implicit;
        Self {
            fidelity: r.fidelity.into(),
            rebuilt_at_utc_ms: r
                .rebuilt_at
                .as_ref()
                .and_then(|t| u64::try_from(t.utc_us / 1000).ok()),
            timers: r
                .timers
                .iter()
                .map(|f| TimerHealth::from_flag(f, declared))
                .collect(),
        }
    }
}

/// An action left out of every replay because it froze every replica (K3b; GAP-H3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuarantinedHealth {
    pub action_id: String,
    pub at_utc_ms: u64,
}

/// UI.md §2.9 standby light, as the engine knows it: `ready` (promotable, exact or not),
/// `rebuilding` (starting, replaying, or not yet eligible), `off` (`NOPLAYOUT_STANDBY=0`),
/// `failed` (a standby launch failed and none has succeeded since; sticky, with the count).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StandbyState {
    Ready,
    Rebuilding,
    Off,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRecovery {
    pub instance_id: String,
    pub generation: u64,
    pub layer: u32,
    pub cued: bool,
    /// Journal entries a cold restore replays (UI.md §6 "1,284 actions").
    pub journal_len: usize,
    /// The active renderer's copy (GAP-H3); `None` while its page has not registered it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_on_air: Option<CopyHealth>,
    /// The standby renderer's copy; `None` without a standby page or before it rebuilt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_in_standby: Option<CopyHealth>,
    /// The action quarantined on this instance (K3b), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarantined: Option<QuarantinedHealth>,
}

/// Which CEF page a lag row describes (UI.md §6 "Page lag: program · standby · preview").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageKind {
    ProgramActive,
    ProgramStandby,
    Preview,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageLag {
    pub page: PageKind,
    /// The renderer incarnation hosting the page (program pages; a preview registers without).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inc: Option<u64>,
    /// Milliseconds since the page's last `Beat` (or its registration; §2.13.1 K3a reads it).
    pub since_last_ms: u64,
    /// The page's own `lagMs` from its last beat: receipt time minus the action's `ts`
    /// (§4.3); `None` before the first beat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag_ms: Option<f64>,
    /// How many seqs the page's `lastAppliedSeq` is behind the bus's newest dispatched seq.
    pub behind_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineHealth {
    /// Always `running` when the engine answers.
    pub state: String,
    pub version: String,
    pub pid: u32,
    pub uptime_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Health {
    /// Random process identity, independent of credentials (events contract v2, ADR 0137).
    pub epoch: String,
    pub engine: EngineHealth,
    pub renderer: ChildHealth,
    pub output: ChildHealth,
    /// The warm standby renderer (§2.13.3), when one runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standby: Option<ChildHealth>,
    /// The channel supervisor's state and recovery records (M1 task 8, S7a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supervisor: Option<serde_json::Value>,
    /// NDI runtime verdict (M2-D5).
    #[serde(default)]
    pub ndi: crate::outputs::NdiHealth,
    /// Per-channel format, frame counters, NDI senders and test pattern (M2-D5).
    #[serde(default)]
    pub channels: Vec<crate::outputs::ChannelHealth>,
    /// The playout engine: open show, autosave, restore offer, journal lengths (M4-D1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playout: Option<PlayoutHealth>,
    /// The RossTalk listener (M4-R, ADR 0127 §9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rosstalk: Option<RossTalkHealth>,
    /// The editor preview tree (ADR 0145 §12): its own block, never a channel row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<serde_json::Value>,
    /// Remote-control traffic on the user routes (GAP-H5).
    #[serde(default)]
    pub remote: RemoteHealth,
    /// The last [`HEALTH_EVENTS_KEPT`] engine events, oldest first (GAP-H7): restarts, failovers,
    /// settings applied / rejected, port conflicts, unknown Take IDs, remote actions.
    #[serde(default)]
    pub events: Vec<HealthEvent>,
}

/// Health's "Remote control" block (GAP-H5): counted by the access gate and the events handler.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteHealth {
    /// Open `/ws/events` sockets.
    pub event_clients: usize,
    /// Gated HTTP requests in the last 60 s (every method, every peer).
    pub http_requests_per_min: usize,
    /// The last state-changing request from another computer (method and path; never a query
    /// string or a token).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_command: Option<LastCommand>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastCommand {
    pub at_utc_ms: u64,
    pub text: String,
}

/// Events the ring keeps (GAP-H7).
pub const HEALTH_EVENTS_KEPT: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EventTone {
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthEvent {
    pub at_utc_ms: u64,
    pub tone: EventTone,
    /// Plain words (UI.md where it has them), never paths or tokens.
    pub text: String,
}

/// Remote-control counters shared by the gate, the events handler and Health (GAP-H5).
#[derive(Debug, Default)]
pub struct RemoteStats {
    requests: Mutex<VecDeque<Instant>>,
    last_command: Mutex<Option<LastCommand>>,
    event_clients: AtomicUsize,
}

/// Requests older than this fall out of `httpRequestsPerMin`.
const REQUEST_WINDOW: Duration = Duration::from_secs(60);
/// The request window never holds more stamps than this (a flood is still "many").
const REQUEST_CAP: usize = 10_000;

impl RemoteStats {
    /// A gated HTTP request arrived.
    pub fn note_request(&self, now: Instant) {
        let mut q = self.requests.lock().unwrap_or_else(|p| p.into_inner());
        while q
            .front()
            .is_some_and(|t| now.duration_since(*t) > REQUEST_WINDOW)
        {
            q.pop_front();
        }
        if q.len() >= REQUEST_CAP {
            q.pop_front();
        }
        q.push_back(now);
    }
    /// A state-changing request from another computer: `text` is "METHOD /path".
    pub fn note_command(&self, text: String) {
        *self.last_command.lock().unwrap_or_else(|p| p.into_inner()) = Some(LastCommand {
            at_utc_ms: crate::outputs::utc_ms(),
            text,
        });
    }
    pub fn event_client_opened(&self) {
        self.event_clients.fetch_add(1, Ordering::AcqRel);
    }
    pub fn event_client_closed(&self) {
        let _ = self
            .event_clients
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                Some(n.saturating_sub(1))
            });
    }
    pub fn snapshot(&self, now: Instant) -> RemoteHealth {
        let requests = {
            let q = self.requests.lock().unwrap_or_else(|p| p.into_inner());
            q.iter()
                .filter(|t| now.duration_since(**t) <= REQUEST_WINDOW)
                .count()
        };
        RemoteHealth {
            event_clients: self.event_clients.load(Ordering::Acquire),
            http_requests_per_min: requests,
            last_command: self
                .last_command
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
        }
    }
}

/// The `rosstalk` block (ADR 0127 §9). Unknown Take IDs asked for over RossTalk are in
/// `playout.unknownTakeIds` (D1 logs them); `unknownCount` counts commands not understood.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RossTalkHealth {
    pub enabled: bool,
    pub port: u16,
    /// `off`, `listening` or `failed`.
    pub state: String,
    /// Plain reason when `state` is `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub tcp_clients: usize,
    /// UTC ms of the last command that reached the engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_command_at: Option<u64>,
    pub unknown_count: u64,
}

/// The `playout` block (ADR 0122 §2/§5, ADR 0123 §14). Recovery presentation (standby state,
/// per-page lag) is the supervisor's, not here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayoutHealth {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<PlayoutShowHealth>,
    #[serde(default)]
    pub autosave: PlayoutAutosaveHealth,
    #[serde(default)]
    pub restore_offer_pending: bool,
    /// The last show could not be opened at start; the file was left untouched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused_show_file: Option<RefusedShowFile>,
    /// On-air instances with their journal length and the §2.13.2 warning above 50,000.
    #[serde(default)]
    pub instances: Vec<PlayoutInstanceHealth>,
    /// Take IDs asked for that no item has (UI.md §2.7), newest last.
    #[serde(default)]
    pub unknown_take_ids: Vec<UnknownTakeId>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayoutShowHealth {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayoutAutosaveHealth {
    /// `saved`, `saving` or `failing`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefusedShowFile {
    /// The file name only, never a path.
    pub file: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayoutInstanceHealth {
    pub channel: String,
    pub layer: u32,
    pub name: String,
    pub journal_len: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnknownTakeId {
    pub take_id: u16,
    pub at_utc_ms: u64,
}

#[derive(Debug, Clone)]
struct ProcessScope {
    renderer: Arc<RwLock<ChildHealth>>,
    output: Arc<RwLock<ChildHealth>>,
    standby: Arc<RwLock<Option<ChildHealth>>>,
    supervisor: Arc<RwLock<Option<serde_json::Value>>>,
    recovery: Arc<RwLock<Option<RecoveryHealth>>>,
}

/// One process-wide, non-credential identity. Hash fresh UUID randomness to a 128-bit hex
/// identifier; unlike the persistent launch token this is never stored or reused at restart.
/// Multiple UUIDs avoid the timestamp/version bits limiting the input to one UUID's entropy.
pub fn process_epoch() -> &'static str {
    static EPOCH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    EPOCH.get_or_init(|| {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        for _ in 0..3 {
            hash.update(
                uuid::Uuid::new_v7(uuid::Timestamp::from_unix(uuid::NoContext, 0, 0)).as_bytes(),
            );
        }
        hash.finalize()[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    })
}

/// Shared, cheaply cloned health state. Writers hold the lock only to copy small values.
#[derive(Debug, Clone)]
pub struct HealthState {
    started: Instant,
    renderer: Arc<RwLock<ChildHealth>>,
    output: Arc<RwLock<ChildHealth>>,
    standby: Arc<RwLock<Option<ChildHealth>>>,
    supervisor: Arc<RwLock<Option<serde_json::Value>>>,
    /// The channel's Recovery block (ADR 0124 §5), published by its supervisor.
    recovery: Arc<RwLock<Option<RecoveryHealth>>>,
    outputs: Arc<RwLock<crate::outputs::OutputsHealth>>,
    scopes: Arc<RwLock<std::collections::BTreeMap<String, ProcessScope>>>,
    playout: Arc<RwLock<Option<PlayoutHealth>>>,
    rosstalk: Arc<RwLock<Option<RossTalkHealth>>>,
    /// The editor preview supervisor's block (ADR 0145 §12).
    editor: Arc<RwLock<Option<serde_json::Value>>>,
    /// Remote-control counters (GAP-H5), one per engine.
    remote: Arc<RemoteStats>,
    /// The event ring (GAP-H7), one per engine.
    events: Arc<Mutex<VecDeque<HealthEvent>>>,
}

impl Default for HealthState {
    fn default() -> Self {
        Self::new()
    }
}

impl HealthState {
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
            renderer: Arc::new(RwLock::new(ChildHealth::starting())),
            output: Arc::new(RwLock::new(ChildHealth::starting())),
            standby: Arc::new(RwLock::new(None)),
            supervisor: Arc::new(RwLock::new(None)),
            recovery: Arc::new(RwLock::new(None)),
            outputs: Arc::new(RwLock::new(Default::default())),
            scopes: Arc::new(RwLock::new(Default::default())),
            playout: Arc::new(RwLock::new(None)),
            rosstalk: Arc::new(RwLock::new(None)),
            editor: Arc::new(RwLock::new(None)),
            remote: Arc::default(),
            events: Arc::default(),
        }
    }

    pub fn renderer(&self) -> Arc<RwLock<ChildHealth>> {
        self.renderer.clone()
    }

    /// The remote-control counters the gate and the events handler feed (GAP-H5).
    pub fn remote(&self) -> Arc<RemoteStats> {
        self.remote.clone()
    }

    /// Record an engine event for Health's Events block (GAP-H7); the ring keeps the last
    /// [`HEALTH_EVENTS_KEPT`].
    pub fn event(&self, tone: EventTone, text: impl Into<String>) {
        let home = crate::diagnostics::home_dir();
        let text = crate::diagnostics::redact_text(&text.into(), &[], home.as_deref());
        match tone {
            EventTone::Ok => tracing::info!(event = %text, "health event"),
            EventTone::Warn => tracing::warn!(event = %text, "health event"),
            EventTone::Error => tracing::error!(event = %text, "health event"),
        }
        let mut ring = self.events.lock().unwrap_or_else(|p| p.into_inner());
        while ring.len() >= HEALTH_EVENTS_KEPT {
            ring.pop_front();
        }
        ring.push_back(HealthEvent {
            at_utc_ms: crate::outputs::utc_ms(),
            tone,
            text,
        });
    }

    fn outputs_mut(&self, f: impl FnOnce(&mut crate::outputs::OutputsHealth)) {
        match self.outputs.write() {
            Ok(mut o) => f(&mut o),
            Err(p) => f(&mut p.into_inner()),
        }
    }

    fn outputs<T>(&self, f: impl FnOnce(&crate::outputs::OutputsHealth) -> T) -> T {
        match self.outputs.read() {
            Ok(o) => f(&o),
            Err(p) => f(&p.into_inner()),
        }
    }

    /// Register a channel's outputs (M2): its format and `OutputConfig`, before its output
    /// process reports anything.
    pub fn add_channel(&self, c: crate::outputs::ChannelOutputs) {
        self.outputs_mut(|o| o.add_channel(c));
    }

    /// Legacy top-level process fields belong to channel 1. Other supervisors share the
    /// channel output table, but never overwrite channel 1's recovery view.
    pub fn channel_scope(&self, id: &str) -> Self {
        let scoped = if id == "1" {
            self.clone()
        } else {
            Self {
                outputs: self.outputs.clone(),
                scopes: self.scopes.clone(),
                playout: self.playout.clone(),
                rosstalk: self.rosstalk.clone(),
                editor: self.editor.clone(),
                remote: self.remote.clone(),
                events: self.events.clone(),
                ..Self::new()
            }
        };
        self.scopes
            .write()
            .unwrap_or_else(|p| p.into_inner())
            .insert(
                id.into(),
                ProcessScope {
                    renderer: scoped.renderer.clone(),
                    output: scoped.output.clone(),
                    standby: scoped.standby.clone(),
                    supervisor: scoped.supervisor.clone(),
                    recovery: scoped.recovery.clone(),
                },
            );
        scoped
    }

    pub fn remove_channel(&self, id: &str) {
        self.outputs_mut(|o| o.remove_channel(id));
        self.scopes
            .write()
            .unwrap_or_else(|p| p.into_inner())
            .remove(id);
        if id == "1" {
            update(&self.renderer, |h| *h = ChildHealth::starting());
            update(&self.output, |h| *h = ChildHealth::starting());
            *self.standby.write().unwrap_or_else(|p| p.into_inner()) = None;
            *self.supervisor.write().unwrap_or_else(|p| p.into_inner()) = None;
            *self.recovery.write().unwrap_or_else(|p| p.into_inner()) = None;
        }
    }

    /// The supervisor publishes its channel's Recovery block here (ADR 0124 §5).
    pub fn publish_recovery(&self, r: RecoveryHealth) {
        match self.recovery.write() {
            Ok(mut s) => *s = Some(r),
            Err(p) => *p.into_inner() = Some(r),
        }
    }

    pub fn configure_channel(&self, id: &str, name: &str, config: noplayout_proto::OutputConfig) {
        self.outputs_mut(|o| {
            if let Some(c) = o.channel_mut(id) {
                c.set_name(name);
                c.set_config(config);
            }
        });
    }

    /// The output process's `Event::NdiRuntime` (M2-D4).
    pub fn ndi_runtime(&self, channel: &str, r: noplayout_proto::NdiRuntime) {
        self.outputs_mut(|o| o.ndi_runtime(channel, r));
    }

    /// The output process's 1 Hz `Event::OutputStats` (M2-D5).
    pub fn output_stats(&self, channel: &str, s: noplayout_proto::OutputStats) {
        let (now, utc) = (Instant::now(), crate::outputs::utc_ms());
        self.outputs_mut(|o| o.output_stats(channel, s, now, utc));
    }

    /// The channel's test-pattern flag (M2-D7); `None` for an unknown channel.
    pub fn test_pattern(&self, channel: &str) -> Option<bool> {
        self.outputs(|o| o.channel(channel).map(|c| c.test_pattern()))
    }

    pub fn set_test_pattern(&self, channel: &str, on: bool) {
        self.outputs_mut(|o| {
            if let Some(c) = o.channel_mut(channel) {
                c.set_test_pattern(on);
            }
        });
    }

    /// The channel's display name (health `channels[].name`); `None` for an unknown channel.
    pub fn channel_name(&self, channel: &str) -> Option<String> {
        self.outputs(|o| o.channel(channel).map(|c| c.name().to_owned()))
    }

    /// The supervisor publishes its active and standby renderers here (§2.13.3).
    pub fn publish_supervisor(&self, v: serde_json::Value) {
        match self.supervisor.write() {
            Ok(mut s) => *s = Some(v),
            Err(p) => *p.into_inner() = Some(v),
        }
    }

    pub fn publish_renderers(&self, active: Option<ChildHealth>, standby: Option<ChildHealth>) {
        if let Some(a) = active {
            update(&self.renderer, |h| *h = a);
        }
        match self.standby.write() {
            Ok(mut s) => *s = standby,
            Err(p) => *p.into_inner() = standby,
        }
    }

    pub fn output(&self) -> Arc<RwLock<ChildHealth>> {
        self.output.clone()
    }

    /// The playout actor publishes its block here on every change (M4-D1).
    pub fn publish_playout(&self, v: PlayoutHealth) {
        match self.playout.write() {
            Ok(mut p) => *p = Some(v),
            Err(p) => *p.into_inner() = Some(v),
        }
    }

    /// The RossTalk listener publishes its block here on every change (M4-R).
    pub fn publish_rosstalk(&self, v: RossTalkHealth) {
        match self.rosstalk.write() {
            Ok(mut p) => *p = Some(v),
            Err(p) => *p.into_inner() = Some(v),
        }
    }

    /// The editor preview supervisor publishes its block here (ADR 0145 §12).
    pub fn publish_editor(&self, v: impl serde::Serialize) {
        let v = serde_json::to_value(v).ok();
        match self.editor.write() {
            Ok(mut p) => *p = v,
            Err(p) => *p.into_inner() = v,
        }
    }

    pub fn snapshot(&self) -> Health {
        let read = |slot: &Arc<RwLock<ChildHealth>>| match slot.read() {
            Ok(h) => h.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        let mut channels = self.outputs(|o| o.channels(Instant::now()));
        let scopes = self.scopes.read().unwrap_or_else(|p| p.into_inner());
        for ch in &mut channels {
            if let Some(s) = scopes.get(&ch.id) {
                ch.renderer = Some(read(&s.renderer));
                ch.output = Some(read(&s.output));
                ch.standby = s.standby.read().unwrap_or_else(|p| p.into_inner()).clone();
                ch.supervisor = s
                    .supervisor
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                ch.recovery = s.recovery.read().unwrap_or_else(|p| p.into_inner()).clone();
            }
        }
        Health {
            epoch: process_epoch().to_owned(),
            engine: EngineHealth {
                state: "running".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                pid: std::process::id(),
                uptime_ms: u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            },
            renderer: read(&self.renderer),
            output: read(&self.output),
            standby: match self.standby.read() {
                Ok(h) => h.clone(),
                Err(p) => p.into_inner().clone(),
            },
            supervisor: match self.supervisor.read() {
                Ok(h) => h.clone(),
                Err(p) => p.into_inner().clone(),
            },
            ndi: self.outputs(|o| o.ndi()),
            channels,
            playout: self
                .playout
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            rosstalk: self
                .rosstalk
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            editor: self
                .editor
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            remote: self.remote.snapshot(Instant::now()),
            events: self
                .events
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .cloned()
                .collect(),
        }
    }
}

/// Apply `f` to a shared child-health slot, tolerating a poisoned lock.
pub fn update(slot: &Arc<RwLock<ChildHealth>>, f: impl FnOnce(&mut ChildHealth)) {
    match slot.write() {
        Ok(mut h) => f(&mut h),
        Err(poisoned) => f(&mut poisoned.into_inner()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_health_names_order_and_removal_follow_specs() {
        let h = HealthState::new();
        let mut c = crate::outputs::ChannelOutputs::new(
            "2",
            noplayout_proto::Format::HD1080P5994,
            crate::outputs::output_config("2", |_| None),
        );
        c.set_name("Video Board");
        h.add_channel(c);
        h.add_channel(crate::outputs::ChannelOutputs::new(
            "1",
            noplayout_proto::Format::HD1080P5994,
            crate::outputs::output_config("1", |_| None),
        ));
        assert_eq!(
            h.snapshot()
                .channels
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            vec!["1", "2"]
        );
        assert_eq!(h.channel_name("2").as_deref(), Some("Video Board"));
        let other = h.channel_scope("2");
        update(&other.output(), |v| v.pid = Some(42));
        assert_eq!(h.snapshot().output.pid, None);
        h.remove_channel("2");
        assert_eq!(h.snapshot().channels.len(), 1);
        assert_eq!(h.channel_name("2"), None);
    }

    #[tokio::test]
    async fn memory_poller_never_waits_for_an_inflight_sample_and_returns_real_memory() {
        // An intentionally incomplete worker result must never delay a supervisor poll.
        let (held, rx) = tokio::sync::oneshot::channel();
        let mut poller = MemoryPoller {
            pending: Some(rx),
            ..Default::default()
        };
        for _ in 0..100 {
            assert!(poller.poll(&[std::process::id()], Instant::now()).is_none());
        }
        drop(held);
        let pids = [std::process::id()];
        let sample = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Some(sample) = poller.poll(&pids, Instant::now()) {
                    break sample;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert!(sample.get(&pids[0]).is_some_and(|mb| *mb > 0));
        assert!(poller.poll(&pids, Instant::now()).is_none());
        assert!(poller.pending.is_none(), "no resample inside one second");
    }

    #[test]
    fn supervisor_has_no_synchronous_memory_sampling() {
        let supervisor = include_str!("supervisor.rs");
        assert!(
            !supervisor.contains(".sample("),
            "the failure detector must never sample memory synchronously"
        );
        assert!(
            !supervisor.contains("MemorySampler::new()"),
            "OS sampler initialization is blocking too"
        );
    }

    #[test]
    fn health_events_redact_home_paths_in_rejected_reasons() {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .unwrap();
        let home = std::path::PathBuf::from(home);
        let rejected = crate::settings::Rejected {
            file: "settings.json".into(),
            reason: format!("Cannot apply {}/noPlayout/settings.json", home.display()),
            at: "2026-12-07T00:00:00Z".into(),
        };
        let h = HealthState::new();
        h.event(EventTone::Warn, rejected.reason);
        let snap = h.snapshot();
        assert!(snap.events[0].text == "Cannot apply ~/noPlayout/settings.json");
        assert!(
            !serde_json::to_string(&snap)
                .unwrap()
                .contains(home.to_str().unwrap())
        );
    }

    #[test]
    fn snapshot_serialises_with_snake_case_states() {
        let state = HealthState::new();
        update(&state.renderer(), |h| {
            h.state = ChildState::Ok;
            h.cef_version = Some("156.0.31".into());
        });
        let json = serde_json::to_value(state.snapshot()).unwrap();
        assert_eq!(json["engine"]["state"], "running");
        assert_eq!(json["renderer"]["state"], "ok");
        assert_eq!(json["renderer"]["cef_version"], "156.0.31");
        assert_eq!(json["output"]["state"], "starting");
        let back: Health = serde_json::from_value(json).unwrap();
        assert_eq!(back.renderer.state, ChildState::Ok);
    }

    /// GAP-H5/H7: the remote counters and the event ring, shared across channel scopes; the
    /// ring keeps the last 50; the request window is a minute.
    #[test]
    fn remote_stats_and_the_event_ring_are_engine_wide_and_bounded() {
        let h = HealthState::new();
        let scoped = h.channel_scope("2");
        for i in 0..(HEALTH_EVENTS_KEPT + 5) {
            scoped.event(EventTone::Warn, format!("event {i}"));
        }
        let snap = h.snapshot();
        assert_eq!(snap.events.len(), HEALTH_EVENTS_KEPT);
        assert_eq!(snap.events[0].text, "event 5");
        assert_eq!(
            snap.events.last().unwrap().text,
            format!("event {}", HEALTH_EVENTS_KEPT + 4)
        );
        assert_eq!(snap.events[0].tone, EventTone::Warn);
        let t0 = Instant::now();
        let remote = h.remote();
        remote.note_request(t0);
        remote.note_request(t0 + Duration::from_secs(30));
        remote.note_request(t0 + Duration::from_secs(70));
        remote.note_command("POST /api/v1/takeid/10/take".into());
        remote.event_client_opened();
        remote.event_client_opened();
        remote.event_client_closed();
        let r = remote.snapshot(t0 + Duration::from_secs(70));
        assert_eq!(r.http_requests_per_min, 2, "the first stamp aged out");
        assert_eq!(r.event_clients, 1);
        assert_eq!(
            r.last_command.as_ref().map(|c| c.text.as_str()),
            Some("POST /api/v1/takeid/10/take")
        );
        remote.event_client_closed();
        remote.event_client_closed();
        assert_eq!(remote.snapshot(t0).event_clients, 0, "never below zero");
        let json = serde_json::to_value(h.snapshot()).unwrap();
        assert_eq!(json["remote"]["eventClients"], 0);
        assert!(json["remote"]["lastCommand"]["atUtcMs"].is_u64());
        assert_eq!(json["events"][0]["tone"], "warn");
        // GAP-H6: our own process has memory; a pid nobody has does not; a second sample inside
        // the interval is skipped.
        let mut sampler = MemorySampler::new();
        let me = std::process::id();
        let now = Instant::now();
        let m = sampler
            .sample(&[me, u32::MAX - 7], now)
            .expect("first sample is due");
        assert!(m.get(&me).is_some_and(|mb| *mb > 0), "{m:?}");
        assert!(!m.contains_key(&(u32::MAX - 7)));
        assert!(
            sampler
                .sample(&[me], now + Duration::from_millis(500))
                .is_none()
        );
        assert!(
            sampler
                .sample(&[me], now + MemorySampler::INTERVAL)
                .is_some()
        );
    }

    #[test]
    fn m2_fields_are_additive_and_absent_fields_still_parse() {
        use crate::outputs::{ChannelOutputs, RuntimeState, output_config};
        use noplayout_proto::{Format, NdiRuntime, OutputStats};
        let state = HealthState::new();
        let json = serde_json::to_value(state.snapshot()).unwrap();
        assert_eq!(json["ndi"]["runtime"]["state"], "unknown");
        assert_eq!(json["channels"], serde_json::json!([]));
        // Events for an unregistered channel are harmless.
        state.output_stats("9", OutputStats::default());
        state.add_channel(ChannelOutputs::new(
            "1",
            Format::HD1080P5994,
            output_config("1", |_| None),
        ));
        state.ndi_runtime(
            "1",
            NdiRuntime::Found {
                version: "6.3.2.0".into(),
            },
        );
        state.output_stats(
            "1",
            OutputStats {
                slots: 10,
                held: 1,
                ..Default::default()
            },
        );
        state.set_test_pattern("1", true);
        assert_eq!(state.test_pattern("1"), Some(true));
        assert_eq!(state.test_pattern("2"), None);
        assert_eq!(state.channel_name("1").as_deref(), Some("Main"));
        let h = state.snapshot();
        assert_eq!(h.ndi.runtime.state, RuntimeState::Ok);
        assert_eq!(h.channels.len(), 1);
        assert_eq!(h.channels[0].frames.duplicated, 1);
        assert!(h.channels[0].test_pattern);
        // The M0/M1 shape (no `ndi`, no `channels`) still deserialises (an older app).
        let mut old = serde_json::to_value(&h).unwrap();
        old.as_object_mut().unwrap().remove("ndi");
        old.as_object_mut().unwrap().remove("channels");
        let back: Health = serde_json::from_value(old).unwrap();
        assert_eq!(back.ndi.runtime.state, RuntimeState::Unknown);
        assert!(back.channels.is_empty());
    }
}
