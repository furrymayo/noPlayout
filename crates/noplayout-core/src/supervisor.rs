//! The channel supervisor (PLAN §2.13, M1 task 8): an active and a warm standby renderer per
//! channel, the failure kinds K1–K4 (and K2g from the output process), warm promotion, the
//! standby rebuild behind it, cold restore when no standby can take over, and the loop guard.
//!
//! Detection (§2.13.1): K1 the active renderer's process exits; K2 its render subprocess dies
//! (`PageTerminated`); K2g the output reports `PaintStall` for the active incarnation; K3a the
//! active program page has not beaten for 500 ms (2 s while a `load` is pending); K4 the active
//! renderer has not answered the 100 ms control heartbeat for 500 ms.
//!
//! Start-up bound (D-028, ADR 0075): until the active renderer's first `PageLoaded`, K4's
//! UI-latency test and K3a's first-beat test are replaced by one bound, 5 s from configure
//! (K4 if the UI thread is still blocked then, else K3a). K3a's first-beat allowance is timed
//! from that load. After it, nothing changes.
//!
//! Restore (§2.13.3): warm promotion points the output at the standby's ring (`Activate`),
//! gives the standby `Role{active}` and makes its incarnation authoritative on the bus (the
//! bus's `seq` barrier, §2.14); the failed renderer is killed and a replacement standby starts
//! behind it, rebuilt by the bus snapshot. Without a ready standby (`NOPLAYOUT_STANDBY=0`, a
//! second fault during a rebuild, or the loop guard) a fresh renderer is cold-restored as the
//! active; the output holds its last frame throughout.
//!
//! Fidelity (§2.13.3a, E-052, E-058, ADR 0065): eligibility gates promotion; each failure
//! record carries the standby's eligibility and the on-air flags of the copy it promoted.
//!
//! K3b (§2.13.1, ADR 0067, D-030): K3a on the active with an action outstanding that neither
//! page has applied opens a 1 s watch; the ruling falls at its end (the active silent for its
//! beat deadline + 1 s). Active beating again: no failure. Standby past the action, or still
//! beating: K3a. Both still silent before it: K3b, the first outstanding action is quarantined
//! and the channel cold-restores without it. K4 also fires
//! on the renderer's CEF UI-thread latency (> 500 ms) reported in every `Pong`. K6: the output
//! process exits or misses Pongs for 500 ms; K5 stuck: it reports `SenderStuck`. Both recycle
//! the output process (kill, respawn on the old slot phase, re-`Activate` the active ring; no
//! renderer is touched) behind a loop guard (5 s / 15 s / 30 s, red after 3 in 5 min).
//!
//! TODO(M2): K5 slow/stuck against `NdiSink`, S7b timings at a receiver (STATUS.md).

use crate::children::{self, ChildHandle, Kind, Launch};
use crate::health::{ChildHealth, HealthState};
use crate::hostbus::HostBus;
use crate::program::{self, ProgramSpec};
use noplayout_frames::shm::Registry;
use noplayout_proto::{Down, DriveMode, Event, Format};
use serde::Serialize;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// `NOPLAYOUT_STANDBY=0` turns the warm standby off (cold path only; tests and S7a).
pub const ENV_STANDBY: &str = "NOPLAYOUT_STANDBY";
/// `NOPLAYOUT_PREVIEW=0` keeps the standby but never opens its preview browser. A measurement
/// override for measurements, even when Settings enables previews (D-056).
pub const ENV_PREVIEW: &str = "NOPLAYOUT_PREVIEW";
/// The output's one-shot fault (`noplayout-output`'s `fault::ENV`); a respawn never inherits it.
const ENV_FAULT_INJECT: &str = "NOPLAYOUT_FAULT_INJECT";
const BEAT_DEADLINE: Duration = Duration::from_millis(500);
const BEAT_DEADLINE_LOADING: Duration = Duration::from_millis(2000);
const PONG_DEADLINE: Duration = Duration::from_millis(500);
/// K4: CEF UI-thread latency limit (§2.13.1).
const UI_LATENCY_LIMIT: Duration = Duration::from_millis(500);
/// Renderer start-up bound (D-028, ADR 0075): until the active renderer's first `PageLoaded`,
/// K4's UI-latency test and K3a's first-beat test are off; a renderer that has not loaded its
/// page this long after configure fails (K4 if its UI thread is still blocked, else K3a).
pub const STARTUP_BOUND: Duration = Duration::from_secs(5);
/// K2g page-load grace (D-026, ADR 0072): a `PaintStall` reported this soon after any
/// renderer's `PageLoaded` is not acted on. Pages load only at renderer start and standby
/// rebuild, never on a take, and output holds the last frame meanwhile. The output re-reports
/// a continuing stall every 250 ms, so a real stall is still caught by grace + 250 ms.
pub const PAGE_LOAD_GRACE: Duration = Duration::from_millis(1500);
/// K3b: after K3a with an action outstanding, how long both pages are watched before the
/// supervisor rules (D-030, ADR 0067 §1): the verdict falls when the active page has been
/// silent for its beat deadline plus this window (1.5 s at the 500 ms line).
const K3B_WINDOW: Duration = Duration::from_secs(1);
/// Loop guard (§2.13.1): a renderer that took over and fails the same way within this window
/// is not promoted back; it goes cold (2 s / 5 s / 10 s), then red.
const LOOP_WINDOW: Duration = Duration::from_secs(10);
const COLD_BACKOFF: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
];
/// Output loop guard (§5.4): a recycle within 60 s of the last backs off 5 s / 15 s / 30 s;
/// 3 recycles within 5 min turn the channel red and recycling continues every 60 s.
const OUTPUT_REPEAT: Duration = Duration::from_secs(60);
const OUTPUT_WINDOW: Duration = Duration::from_secs(300);
const OUTPUT_BACKOFF: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(30),
    Duration::from_secs(60),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Failure {
    K1,
    K2,
    K2g,
    K3a,
    K3b,
    K4,
    K5,
    K6,
}

/// Plain words for a failure kind (Health's `lastFailover.reason`, the Events ring).
pub fn failure_reason(kind: Failure) -> &'static str {
    match kind {
        Failure::K1 => "the renderer process exited",
        Failure::K2 => "the render process crashed",
        Failure::K2g => "no paint for 250 ms",
        Failure::K3a => "no heartbeat",
        Failure::K3b => "an action froze the graphic",
        Failure::K4 => "the renderer's UI thread stalled",
        Failure::K5 => "a sender stopped responding",
        Failure::K6 => "the output process exited",
    }
}

/// Health Events texts (GAP-H7). `{name}` is the channel's display name, `{reason}` a
/// [`failure_reason`]. UI.md rev 4 §6 gives the restarted / recovered / NDI shapes.
pub mod wording {
    /// UI.md §6 "Main renderer restarted (no heartbeat for 2 s); graphics restored".
    pub const RENDERER_RESTARTED_WARM: &str =
        "{name} renderer restarted ({reason}); graphics restored";
    pub const RENDERER_RESTARTED_COLD: &str =
        "{name} renderer restarted ({reason}); restoring graphics…"; // WORDING: Usopp to confirm
    /// UI.md §2.9 "Renderer can't draw".
    pub const RENDERER_CANT_DRAW: &str = "{name} renderer can't draw ({reason})"; // WORDING: Usopp to confirm
    /// UI.md §6 "Main recovered at 14:31:02. Graphics are back on their last step." (the UI adds
    /// the time from `atUtcMs`).
    pub const RENDERER_RECOVERED: &str = "{name} recovered. Graphics are back on their last step.";
    /// UI.md §2.9 "NDI output restarted: a sender stopped responding".
    pub const OUTPUT_RESTARTED: &str = "{name}: NDI output restarted ({reason})"; // WORDING: Usopp to confirm

    pub fn fill(template: &str, name: &str, reason: &str) -> String {
        template.replace("{name}", name).replace("{reason}", reason)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub kind: Failure,
    /// Wall-clock time of detection (UTC ms), for Health (GAP-H1).
    #[serde(default)]
    pub detected_utc_ms: u64,
    /// Plain words for `kind` ([`failure_reason`]).
    #[serde(default)]
    pub reason: &'static str,
    /// `warm`, `cold`, `red` (the loop guard gave up), or `output` (K5/K6: the output process
    /// was recycled; the renderers were not touched, `failedInc` = `newInc` = the active).
    pub path: &'static str,
    pub failed_inc: u64,
    pub new_inc: Option<u64>,
    /// Engine monotonic time of detection (ns, the shared machine clock).
    pub detected_ns: u64,
    /// Detection → the output pointed at the new ring (ms).
    pub switched_ms: Option<f64>,
    /// The standby's eligibility when the failure was detected (§2.13.3a).
    pub standby: crate::recovery::StandbyEligibility,
    /// The exposed timers of the copy now on air, by name ("Scorebug clock may be up to …").
    /// Empty only when every on-air copy is exact; a `replayed` copy with an exposed timer is
    /// never reported as exact.
    pub flags: Vec<String>,
}

/// What `ctl supervisor` and the S7a harness read.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub active_inc: Option<u64>,
    pub active_pid: Option<u32>,
    pub standby_inc: Option<u64>,
    pub standby_pid: Option<u32>,
    /// The standby page has registered and caught up (its bus snapshot is applied).
    pub standby_ready: bool,
    pub standby_eligibility: crate::recovery::StandbyEligibility,
    pub standby_indicator: String,
    /// Exposed timers of the active renderer's on-air copies (the On-air strip's flags).
    pub onair_flags: Vec<String>,
    pub pages: Vec<crate::hostbus::state::PageView>,
    pub standby_enabled: bool,
    pub promotions: u64,
    pub cold_restores: u64,
    /// "Renderer can't draw": the loop guard gave up; the output holds the last frame.
    pub red: bool,
    /// K3b: actions left out of every replay because they froze every replica (§2.13.3).
    pub quarantined: Vec<crate::hostbus::state::Quarantined>,
    pub output_pid: Option<u32>,
    /// Output respawns (K5 stuck, K6); 0 = the first process.
    pub output_generation: u32,
    pub output_recycles: u64,
    /// "NDI output restarted: a sender stopped responding" loop guard: 3 recycles in 5 min.
    pub output_red: bool,
    pub records: Vec<Record>,
    /// The channel's host-bus counters (`mirrorDivergence`, `replayDivergence`, …; §2.13.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bus: Option<crate::hostbus::state::Counters>,
    /// The newest action seq dispatched on the channel (0 before the first). A standby that
    /// has not applied it yet is eligible inside `STANDBY_APPLY_GRACE` but not past it.
    pub last_seq: u64,
}

pub type SharedView = Arc<Mutex<View>>;

/// Everything a renderer launch needs; cheap to clone into a spawned task.
#[derive(Clone)]
pub struct Env {
    pub channel: String,
    pub run: String,
    pub port: u16,
    pub data: PathBuf,
    pub format: Format,
    pub mode: DriveMode,
    pub epoch_mono_ns: u64,
    pub bus: HostBus,
    pub rings: Registry,
    /// How to (re)start the output process (K5 stuck, K6); `None`: never respawned.
    pub output: Option<Launch>,
    /// Sent to the output process after its `Hello` and after every respawn (M2-D2).
    pub output_config: noplayout_proto::OutputConfig,
    /// Renderer executable selected once by the manager (also enables isolated test children).
    pub renderer_exe: PathBuf,
    /// The channel's monitor socket (ADR 0124): each renderer connects to it for the preview
    /// source; `None` sends no preview frames (unit tests, self-test).
    pub monitor: Option<crate::monitor::Tap>,
    /// The monitor relay, for the preview state (`restarting` / `unavailable`; `ok` comes from
    /// the frames themselves).
    pub hub: Option<crate::monitor::Hub>,
    pub preview: tokio::sync::watch::Receiver<crate::preview_policy::PreviewPolicy>,
}

/// After `PreviewTerminated` the standby is asked for a new preview this much later.
const PREVIEW_RETRY: Duration = Duration::from_secs(2);
/// After `PreviewFailed` (CEF refused, or no URL) the next ask waits this long.
const PREVIEW_RETRY_FAILED: Duration = Duration::from_secs(5);
/// An `OpenPreview` with no `PreviewLoaded` this long after is asked again.
const PREVIEW_OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// D-056 option A (ADR 0124 amendment 2026-12-13): the preview is paused only once no viewer
/// has been connected for this long, so a tab switch or the UI's 1 s reconnect never pauses it.
/// A resume is sent at once.
pub const PREVIEW_PAUSE_AFTER: Duration = Duration::from_secs(2);

/// The preview browser's life in a standby renderer, as the engine drives it (ADR 0124 §3).
#[derive(Debug, Default)]
struct PreviewLife {
    /// `OpenPreview` was sent at this time; `None`: not asked (or asked again later).
    asked: Option<Instant>,
    /// `PreviewLoaded` arrived for the current ask.
    loaded: bool,
    /// Do not ask before this (after a terminated or failed preview).
    retry_at: Option<Instant>,
    /// The last `PreviewVisible` sent for this preview (D-056 option A); `None` once the
    /// preview is closed or the renderer replaced, so the next one gets the current answer.
    visible_sent: Option<bool>,
}

impl PreviewLife {
    /// Whether to send `OpenPreview` now, given the program page is `Synced`.
    fn due(&self, now: Instant) -> bool {
        if self.retry_at.is_some_and(|t| now < t) {
            return false;
        }
        match self.asked {
            None => true,
            Some(at) => !self.loaded && now.duration_since(at) >= PREVIEW_OPEN_TIMEOUT,
        }
    }

    fn asked(&mut self, now: Instant) {
        self.asked = Some(now);
        self.loaded = false;
        self.retry_at = None;
    }

    fn gone(&mut self, now: Instant, wait: Duration) {
        self.asked = None;
        self.loaded = false;
        self.retry_at = Some(now + wait);
    }
}

/// What woke the supervisor; pass it to [`Supervisor::handle`].
pub struct Wake(Woke);

// `Launched` carries a whole `Renderer` (its `ChildHandle` gained `hello_after`, ADR 0078); a
// wake is built once per select-loop turn and consumed at once, so its size doesn't matter.
#[allow(clippy::large_enum_variant)]
enum Woke {
    PreviewPolicy,
    /// The relay's preview viewer count changed (D-056 option A).
    PreviewViewers,
    Tick,
    ActiveExit,
    ActiveEvent(Option<Event>),
    StandbyEvent(Option<Event>),
    Launched(Result<Result<Renderer, RendererStartError>, tokio::task::JoinError>),
    ColdDue,
    OutputExit,
    OutputEvent(Option<Event>),
    OutputDue,
}

/// The channel's output process (§5): one per channel; recycled on K5 stuck and K6.
struct Output {
    handle: ChildHandle,
    events: Option<mpsc::UnboundedReceiver<Event>>,
    since: Instant,
}

struct Renderer {
    handle: ChildHandle,
    health: Arc<RwLock<ChildHealth>>,
    events: Option<mpsc::UnboundedReceiver<Event>>,
    inc: u64,
    ring: String,
    slot: &'static str,
    since: Instant,
    /// D-028: its program page's first `PageLoaded` (or, if that event was lost, the first
    /// tick its page was registered on the bus). `None` = still starting.
    loaded_at: Option<Instant>,
    /// The preview browser (standby only, ADR 0124).
    preview: PreviewLife,
}

/// Display preserves the legacy diagnostic logs; settings callers use plain_reason only.
#[derive(Debug, thiserror::Error)]
pub enum RendererStartError {
    #[error("{0}")]
    Launch(#[from] children::LaunchError),
    #[error("{0}")]
    Program(#[from] program::OpenError),
    #[error("{0}")]
    Task(#[from] tokio::task::JoinError),
}

impl RendererStartError {
    pub(crate) fn plain_reason(&self) -> String {
        match self {
            Self::Launch(e) => e.plain_reason(),
            Self::Program(e) => e.plain_reason(),
            Self::Task(_) => "the renderer startup task stopped unexpectedly".into(),
        }
    }
}

async fn launch(
    env: Env,
    slot: &'static str,
    active: bool,
) -> Result<Renderer, RendererStartError> {
    let health = Arc::new(RwLock::new(ChildHealth::starting()));
    let cache = crate::paths::cef_cache_dir(&env.data, &env.channel, slot);
    let handle = children::launch(
        Launch {
            kind: Kind::Renderer,
            exe: env.renderer_exe.clone(),
            args: vec![
                "--channel".into(),
                env.channel.clone().into(),
                "--slot".into(),
                slot.into(),
                OsString::from("--cache-dir"),
                cache.into_os_string(),
            ],
            output_format: None,
            env_remove: vec![],
            // The channel's monitor socket, for the preview source (ADR 0124).
            monitor: env.monitor.clone(),
        },
        health.clone(),
    )
    .await?;
    let events = handle.take_events();
    let opened = program::open(
        &env.bus,
        &env.rings,
        &handle,
        ProgramSpec {
            channel: &env.channel,
            run: &env.run,
            port: env.port,
            format: env.format,
            mode: env.mode,
            epoch_mono_ns: env.epoch_mono_ns,
            active,
        },
    )
    .await?;
    tracing::info!(
        slot,
        active,
        inc = opened.inc,
        ring = %opened.ring,
        "program page configured"
    );
    Ok(Renderer {
        handle,
        health,
        events,
        inc: opened.inc,
        ring: opened.ring,
        slot,
        since: Instant::now(),
        loaded_at: None,
        preview: PreviewLife::default(),
    })
}

fn other(slot: &'static str) -> &'static str {
    if slot == "a" { "b" } else { "a" }
}

/// A rejected settings change distinguishes a verified undo from an unavailable output.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct ConfigurationError {
    pub message: String,
    pub restored: bool,
}

/// How one `ConfigureOutput` ended (ADR 0120 §5–6). Only `Timeout` and `Lost` leave the
/// output's configuration uncertain; a `Nacked` output is alive and still on its old config.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ConfigureOutcome {
    Acked,
    /// The output refused the change and says why (an NDI runtime or sender error).
    Nacked(String),
    /// No acknowledgement within five seconds.
    Timeout,
    /// No output process to ask, or it exited / was recycled before answering.
    Lost,
}

impl ConfigureOutcome {
    fn message(&self) -> String {
        match self {
            Self::Acked => "the output applied the change".into(),
            Self::Nacked(why) => why.clone(),
            Self::Timeout => "the output did not acknowledge the change within 5 seconds".into(),
            Self::Lost => "the output stopped while applying settings".into(),
        }
    }
}

pub struct Supervisor {
    config_ack: Option<(
        noplayout_proto::OutputConfig,
        tokio::sync::oneshot::Sender<ConfigureOutcome>,
    )>,
    env: Env,
    health: HealthState,
    view: SharedView,
    output: Option<Output>,
    /// Output respawns so far (`--generation`), recent recycles (loop guard), a due respawn.
    output_generation: u32,
    output_recycles: VecDeque<Instant>,
    output_due: Option<tokio::time::Instant>,
    active: Option<Renderer>,
    standby: Option<Renderer>,
    standby_enabled: bool,
    preview_on: bool,
    /// Failed standby launches since the last one that succeeded (Health `failed` with the
    /// count, sticky until a launch succeeds; R-D2 #7). 0: the last launch succeeded or none ran.
    standby_launch_failures: u32,
    /// A renderer being launched: `(slot, as active, task)`.
    pending: Option<(
        bool,
        tokio::task::JoinHandle<Result<Renderer, RendererStartError>>,
    )>,
    /// When the current active took over, and after which failure (the loop guard, §2.13.1).
    last_promotion: Option<(Instant, Failure)>,
    cold_attempts: usize,
    cold_due: Option<tokio::time::Instant>,
    stall_inc: Option<u64>,
    /// D-026: the latest `PageLoaded` from either renderer.
    page_load: PageLoadGrace,
    cold_slot: &'static str,
    /// Standby rebuilds caused by divergence (§2.13.4: rebuilt once, then tolerated).
    diverged_rebuilds: u32,
    /// K3b watch: K3a seen on the active at this time, the unanswered live action `seq`.
    k3b_watch: Option<(Instant, u64)>,
    /// When the active's page was last present in the channel view (by incarnation). A page
    /// whose socket closed is only a K3a stall after the beat deadline: a killed render
    /// subprocess closes its socket before CEF reports `PageTerminated` (K2), and under load
    /// the close won the race and K2 was recorded as K3a (S7a, conformance on the Mac Studio).
    page_seen: Option<(u64, Instant)>,
    /// Per-child resident memory for Health (GAP-H6), sampled about once a second.
    memory: crate::health::MemoryPoller,
    /// When each K3b quarantine happened (journal seq → UTC ms), for Health (GAP-H3).
    quarantined_at: std::collections::HashMap<u64, u64>,
    /// The output's last K5/K6 recycle (GAP-H4): a respawn resets the output's health slot, so
    /// `publish` writes this back every tick.
    output_last_restart: Option<crate::health::LastRestart>,
    /// The relay's count of `/ws/monitor/<ch>/preview` clients (D-056 option A); `None` without
    /// a hub (unit tests, self-test), which reads as watched (fail-visible).
    preview_viewers: Option<tokio::sync::watch::Receiver<usize>>,
    /// When the last preview viewer left (`Some` while the count is 0 after having been > 0);
    /// `None` while watched, and at start: a preview nobody has watched yet starts paused.
    preview_unwatched_since: Option<Instant>,
}

impl Supervisor {
    pub fn new(env: Env, health: HealthState, output: Option<ChildHandle>) -> Self {
        let standby_enabled = std::env::var(ENV_STANDBY).map_or(true, |v| v != "0");
        Self::with_standby(env, health, output, standby_enabled)
    }

    /// [`Supervisor::new`] with the warm standby on or off explicitly (`NOPLAYOUT_STANDBY`
    /// decides for the engine; tests of the no-standby path pass `false`).
    pub fn with_standby(
        env: Env,
        health: HealthState,
        output: Option<ChildHandle>,
        standby_enabled: bool,
    ) -> Self {
        let view = Arc::new(Mutex::new(View {
            standby_enabled,
            ..View::default()
        }));
        let preview_on = env.preview.borrow().effective;
        let preview_viewers = env
            .hub
            .as_ref()
            .and_then(|hub| hub.subscribe_preview_viewers(&env.channel));
        Self {
            config_ack: None,
            preview_viewers,
            preview_unwatched_since: None,
            env,
            health,
            view,
            output: output.map(|handle| Output {
                events: handle.take_events(),
                handle,
                since: Instant::now(),
            }),
            output_generation: 0,
            output_recycles: VecDeque::new(),
            output_due: None,
            active: None,
            standby: None,
            standby_enabled,
            preview_on,
            standby_launch_failures: 0,
            pending: None,
            last_promotion: None,
            cold_attempts: 0,
            cold_due: None,
            stall_inc: None,
            page_load: PageLoadGrace::default(),
            cold_slot: "a",
            diverged_rebuilds: 0,
            k3b_watch: None,
            page_seen: None,
            memory: crate::health::MemoryPoller::default(),
            quarantined_at: std::collections::HashMap::new(),
            output_last_restart: None,
        }
    }

    /// The channel's display name for Health events ("Main"), else its id.
    fn channel_name(&self) -> String {
        self.health
            .channel_name(&self.env.channel)
            .unwrap_or_else(|| self.env.channel.clone())
    }

    pub fn view(&self) -> SharedView {
        self.view.clone()
    }

    /// Start the first active renderer (slot `a`) and, behind it, the standby.
    /// Legacy callers retain M2's cold retry if the initial active cannot start.
    pub async fn start(&mut self) -> Result<(), String> {
        self.start_inner().await.map_err(|e| e.to_string())
    }

    async fn start_inner(&mut self) -> Result<(), RendererStartError> {
        self.configure_output().await;
        // ADR 0124 §3: no preview until a standby hosts one; none at all without a standby.
        self.preview_restarting();
        match launch(self.env.clone(), "a", true).await {
            Ok(r) => {
                self.activate_output(&r).await;
                self.active = Some(r);
                self.start_standby();
                self.publish().await;
                Ok(())
            }
            Err(e) => {
                tracing::error!("cannot start the program renderer: {e}");
                self.cold_due = Some(tokio::time::Instant::now() + COLD_BACKOFF[0]);
                self.publish().await;
                Err(e)
            }
        }
    }

    /// A settings add/restart has a stricter completion point than M2's recoverable boot:
    /// both renderer launches must have succeeded. No receiver or page-sync wait.
    pub async fn start_checked(&mut self) -> Result<(), RendererStartError> {
        self.start_inner().await?;
        if let Some((_, task)) = self.pending.take() {
            self.standby = Some(task.await.map_err(RendererStartError::Task)??);
        }
        self.publish().await;
        Ok(())
    }

    /// Settings completion is a configure acknowledgement, not enqueue success. Continue
    /// driving every recovery detector while waiting; no pacer/renderer behaviour changes.
    pub async fn reconfigure_output(
        &mut self,
        config: noplayout_proto::OutputConfig,
    ) -> Result<(), ConfigurationError> {
        if config == self.env.output_config {
            return Ok(());
        }
        // An output in a K5/K6 loop-guard back-off (ADR 0120 §6): nothing was sent, so nothing
        // needs restoring, and the pending respawn (`output_due`) still carries the old config.
        if self.output.is_none() {
            return Err(ConfigurationError {
                message: "the output is restarting; try again in a moment".into(),
                restored: true,
            });
        }
        let old = self.env.output_config.clone();
        let outcome = self.wait_for_configuration(config.clone()).await;
        if outcome == ConfigureOutcome::Acked {
            self.env.output_config = config;
            return Ok(());
        }
        let message = outcome.message();
        // Close an uncertain wire before restoring: a late ack on it cannot finish a
        // subsequent operation. A nack is an answer, not uncertainty. Keep the K5/K6 loop guard.
        if outcome == ConfigureOutcome::Timeout
            || self.output.as_ref().is_none_or(|o| o.handle.has_exited())
        {
            self.recycle_output(Failure::K6).await;
        }
        match self.wait_for_configuration(old).await {
            ConfigureOutcome::Acked => Err(ConfigurationError {
                message,
                restored: true,
            }),
            ConfigureOutcome::Nacked(why) => {
                // A live output answered: its config is the old one again and its NDI health
                // carries the error (no runtime, a taken name). The channel stays as it was.
                tracing::warn!(
                    reason = %why,
                    "the output refused its previous configuration too; the channel keeps running on it"
                );
                Err(ConfigurationError {
                    message,
                    restored: true,
                })
            }
            undo @ (ConfigureOutcome::Timeout | ConfigureOutcome::Lost) => {
                // Never advertise a partial sender set as the previous config. The manager
                // retires this channel but keeps its host-bus journal.
                if let Some(out) = self.output.take() {
                    let _ = out.handle.kill().await;
                    out.handle.wait_exit().await;
                }
                self.output_due = None;
                Err(ConfigurationError {
                    message: format!(
                        "{message}; the previous output could not be restored: {}",
                        undo.message()
                    ),
                    restored: false,
                })
            }
        }
    }

    async fn wait_for_configuration(
        &mut self,
        config: noplayout_proto::OutputConfig,
    ) -> ConfigureOutcome {
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        if let Err(e) = self
            .send_output(Down::ConfigureOutput(config.clone()))
            .await
        {
            tracing::warn!(error = %e, "ConfigureOutput could not be sent");
            return ConfigureOutcome::Lost;
        }
        self.config_ack = Some((config, tx));
        let timeout = tokio::time::sleep(Duration::from_secs(5));
        tokio::pin!(timeout);
        let outcome = loop {
            tokio::select! {
                r = &mut rx => break r.unwrap_or(ConfigureOutcome::Lost),
                _ = &mut timeout => break ConfigureOutcome::Timeout,
                w = self.wait() => self.handle(w).await,
            }
        };
        self.config_ack = None;
        outcome
    }

    fn start_standby(&mut self) {
        if !self.standby_enabled || self.standby.is_some() || self.pending.is_some() {
            return;
        }
        let Some(a) = &self.active else { return };
        let slot = other(a.slot);
        tracing::info!(slot, "starting the standby renderer");
        let env = self.env.clone();
        self.pending = Some((false, tokio::spawn(launch(env, slot, false))));
    }

    /// The preview monitor's state on the relay (ADR 0124 §3). `Ok` is never set here: the
    /// relay sets it when preview frames arrive.
    fn set_preview_state(&self, state: crate::monitor::PreviewState) {
        if let Some(hub) = &self.env.hub {
            hub.set_preview_state(&self.env.channel, state);
        }
    }

    /// No standby hosts the preview any more (promotion, rebuild, retirement): the relay says
    /// `restarting` and forgets the source, so a frame still in flight from that renderer is
    /// dropped instead of turning the state back to `ok` (review R-D2 finding 2).
    fn preview_restarting(&self) {
        if let Some(hub) = &self.env.hub {
            hub.set_preview_source(&self.env.channel, None);
        }
        self.set_preview_state(if !self.standby_enabled {
            crate::monitor::PreviewState::Unavailable
        } else if !self.preview_on {
            crate::monitor::PreviewState::UnavailableOff
        } else {
            crate::monitor::PreviewState::Restarting
        });
    }

    /// Apply a preference without restarting any channel or touching the active/output.
    pub async fn update_preview_policy(&mut self) {
        let enabled = self.env.preview.borrow_and_update().effective;
        if enabled == self.preview_on {
            return;
        }
        self.preview_on = enabled;
        self.preview_restarting();
        if !enabled && let Some(s) = &mut self.standby {
            if s.preview.asked.is_some()
                && let Err(e) = s.handle.send(Down::ClosePreview).await
            {
                tracing::warn!(error = %e, "ClosePreview to the standby failed");
            }
            s.preview = PreviewLife::default();
        }
    }

    /// D-056 option A: whether the preview should run now. Watched (a preview monitor client
    /// is connected): yes. Unwatched: only inside [`PREVIEW_PAUSE_AFTER`] of the last viewer
    /// leaving; never watched since this supervisor started: no. Without a hub there is no
    /// count and the preview runs as before (fail-visible).
    fn preview_target(&self, now: Instant) -> bool {
        let viewers = self.preview_viewers.as_ref().map_or(1, |rx| *rx.borrow());
        viewers > 0
            || self
                .preview_unwatched_since
                .is_some_and(|t| now.duration_since(t) < PREVIEW_PAUSE_AFTER)
    }

    /// The relay's viewer count changed: start or cancel the pause hysteresis.
    fn preview_viewers_changed(&mut self) {
        let Some(rx) = &mut self.preview_viewers else {
            return;
        };
        if *rx.borrow_and_update() > 0 {
            self.preview_unwatched_since = None;
        } else if self.preview_unwatched_since.is_none() {
            self.preview_unwatched_since = Some(Instant::now());
        }
    }

    /// Send the standby `PreviewVisible` when the answer it holds differs from the target, while
    /// its preview is asked (D-056 option A, (b)). Every wake ends here; the 100 ms tick is
    /// what carries the hysteresis deadline. Never sent to the active.
    async fn sync_preview_visible(&mut self) {
        if !self.preview_on {
            return;
        }
        let target = self.preview_target(Instant::now());
        let Some(s) = &self.standby else { return };
        if s.preview.asked.is_none() || s.preview.visible_sent == Some(target) {
            return;
        }
        self.send_preview_visible(target).await;
    }

    /// `Down::PreviewVisible{visible}` to the standby, recorded as sent. A pause also drops the
    /// relay's cached preview frame, so a viewer arriving later never sees a picture from before
    /// it (the state stays as it is: a pause is not a restart).
    async fn send_preview_visible(&mut self, visible: bool) {
        let Some(s) = &mut self.standby else { return };
        s.preview.visible_sent = Some(visible);
        if let Err(e) = s.handle.send(Down::PreviewVisible { visible }).await {
            tracing::warn!(error = %e, "PreviewVisible to the standby failed");
        }
        if visible {
            tracing::info!(channel = %self.env.channel, "preview resumed: viewer connected");
        } else {
            if let Some(hub) = &self.env.hub {
                hub.clear_preview_frame(&self.env.channel);
            }
            tracing::info!(channel = %self.env.channel, "preview paused: no viewer for 2 s");
        }
    }

    /// `Down::ConfigureOutput` (M2-D2): after the output's `Hello` and after every respawn.
    async fn configure_output(&self) {
        if let Some(out) = &self.output {
            crate::outputs::configure(&out.handle, &self.env.output_config).await;
        }
    }

    /// Forward one control message to the channel's output process (M2: `NdiCheckAgain`).
    pub async fn send_output(&self, msg: Down) -> Result<(), String> {
        match &self.output {
            Some(out) => out.handle.send(msg).await,
            None => Err("no output process".into()),
        }
    }

    async fn activate_output(&self, r: &Renderer) {
        if let Some(out) = &self.output
            && let Err(e) = out
                .handle
                .send(Down::Activate {
                    ring: r.ring.clone(),
                    inc: r.inc,
                    mode: self.env.mode,
                })
                .await
        {
            tracing::error!("cannot point the output at ring {}: {e}", r.ring);
        }
    }

    /// Carry out a dev-control fault (S7a, conformance).
    pub async fn fault(&mut self, f: crate::ctl::Fault) {
        use crate::ctl::Fault;
        let active = self.active.as_ref().map(|r| &r.handle);
        let r = match (&f, active) {
            (Fault::KillOutput { .. }, _) => match &self.output {
                Some(o) => o.handle.kill().await,
                None => Err("no output process".into()),
            },
            (Fault::KillRenderer { .. }, Some(r)) => r.kill().await,
            (Fault::Hang { ms, .. }, Some(r)) => r.send(Down::HangPage { ms: *ms }).await,
            (Fault::HangUi { ms, .. }, Some(r)) => r.send(Down::HangUi { ms: *ms }).await,
            (_, None) => Err("no active renderer".into()),
        };
        if let Err(e) = r {
            tracing::warn!(?f, "fault not carried out: {e}");
        }
    }

    /// Wait for the next thing the supervisor must act on (at most one heartbeat period).
    /// Cancel-safe: it only waits; [`Supervisor::handle`] acts.
    pub async fn wait(&mut self) -> Wake {
        let tick = tokio::time::sleep(children::HEARTBEAT);
        let watch = |h: Option<&ChildHandle>| {
            let exit = h.map(|h| h.exit_watch());
            async move {
                match exit {
                    Some(mut rx) => {
                        let _ = rx.wait_for(|e| *e).await;
                    }
                    None => std::future::pending().await,
                }
            }
        };
        let active_exit = watch(self.active.as_ref().map(|r| &r.handle));
        let output_exit = watch(self.output.as_ref().map(|o| &o.handle));
        let active_ev = recv(self.active.as_mut().and_then(|r| r.events.as_mut()));
        let standby_ev = recv(self.standby.as_mut().and_then(|r| r.events.as_mut()));
        let output_ev = recv(self.output.as_mut().and_then(|o| o.events.as_mut()));
        let pending_ref = &mut self.pending;
        let pending = async move {
            match pending_ref {
                Some((_, t)) => t.await,
                None => std::future::pending().await,
            }
        };
        let at = |due: Option<tokio::time::Instant>| async move {
            match due {
                Some(t) => tokio::time::sleep_until(t).await,
                None => std::future::pending().await,
            }
        };
        let cold_due = at(self.cold_due);
        let output_due = at(self.output_due);
        let viewers = &mut self.preview_viewers;
        Wake(tokio::select! {
            _ = async {
                if self.env.preview.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            } => Woke::PreviewPolicy,
            _ = async {
                match viewers {
                    Some(rx) => if rx.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    },
                    None => std::future::pending::<()>().await,
                }
            } => Woke::PreviewViewers,
            _ = tick => Woke::Tick,
            _ = active_exit => Woke::ActiveExit,
            _ = output_exit => Woke::OutputExit,
            ev = active_ev => Woke::ActiveEvent(ev),
            ev = standby_ev => Woke::StandbyEvent(ev),
            ev = output_ev => Woke::OutputEvent(ev),
            r = pending => Woke::Launched(r),
            _ = cold_due => Woke::ColdDue,
            _ = output_due => Woke::OutputDue,
        })
    }

    /// Act on what [`Supervisor::wait`] returned. Not cancel-safe: run it to completion (in a
    /// `select!` handler, never as a raced future).
    pub async fn handle(&mut self, Wake(woke): Wake) {
        match woke {
            Woke::PreviewPolicy => self.update_preview_policy().await,
            Woke::PreviewViewers => self.preview_viewers_changed(),
            Woke::ActiveExit => self.fail(Failure::K1).await,
            Woke::ActiveEvent(Some(Event::PageTerminated { status })) => {
                tracing::error!("K2: the active page's render process ended ({status})");
                self.fail(Failure::K2).await;
            }
            Woke::ActiveEvent(Some(ev)) => {
                if matches!(ev, Event::PageLoaded { .. }) {
                    let now = Instant::now();
                    self.page_load.loaded(now);
                    if let Some(a) = &mut self.active {
                        a.loaded_at.get_or_insert(now);
                    }
                }
                // A promoted standby's preview closing (the `ClosePreview` sent before its
                // `Role{active}`) arrives here; an active never hosts a preview otherwise.
                if let Some(a) = &mut self.active
                    && matches!(ev, Event::PreviewClosed | Event::PreviewTerminated { .. })
                {
                    a.preview = PreviewLife::default();
                }
                log_event("active", ev);
            }
            Woke::ActiveEvent(None) => {
                if let Some(r) = &mut self.active {
                    r.events = None;
                }
            }
            Woke::StandbyEvent(Some(Event::PageTerminated { status })) => {
                tracing::warn!("the standby page's render process ended ({status}); rebuilding");
                self.drop_standby().await;
            }
            Woke::StandbyEvent(Some(ev)) => {
                let now = Instant::now();
                if matches!(ev, Event::PageLoaded { .. }) {
                    self.page_load.loaded(now);
                    if let Some(s) = &mut self.standby {
                        s.loaded_at.get_or_insert(now);
                    }
                }
                // The preview's life in the standby (ADR 0124 §3). It is not on air: a lost
                // or refused preview is asked for again after a short wait, never a failure.
                if let Some(s) = &mut self.standby {
                    match &ev {
                        // A page that did not load (404, 500) is not a preview: ask again
                        // later; the renderer reopens on the re-ask (R-D2 #6).
                        Event::PreviewLoaded { http_status }
                            if (200..300).contains(http_status) =>
                        {
                            s.preview.loaded = true;
                        }
                        Event::PreviewLoaded { .. } => s.preview.gone(now, PREVIEW_RETRY_FAILED),
                        Event::PreviewTerminated { .. } => {
                            s.preview.gone(now, PREVIEW_RETRY);
                            self.preview_restarting();
                        }
                        Event::PreviewFailed { .. } => s.preview.gone(now, PREVIEW_RETRY_FAILED),
                        Event::PreviewClosed => s.preview = PreviewLife::default(),
                        _ => {}
                    }
                }
                log_event("standby", ev);
            }
            Woke::StandbyEvent(None) => {
                if let Some(r) = &mut self.standby {
                    r.events = None;
                }
            }
            Woke::Launched(r) => self.launched(r).await,
            Woke::ColdDue => {
                self.cold_due = None;
                self.cold_restore();
            }
            Woke::OutputExit => {
                tracing::error!("K6: the output process exited");
                self.recycle_output(Failure::K6).await;
            }
            Woke::OutputEvent(Some(ev)) => self.output_event(ev).await,
            Woke::OutputEvent(None) => {
                if let Some(o) = &mut self.output {
                    o.events = None;
                }
            }
            Woke::OutputDue => {
                self.output_due = None;
                self.respawn_output().await;
            }
            Woke::Tick => self.check().await,
        }
        self.sync_preview_visible().await;
        self.publish().await;
    }

    /// Output events the supervisor acts on: K2g (`PaintStall`), K5 stuck (`SenderStuck`).
    async fn output_event(&mut self, ev: Event) {
        match ev {
            Event::OutputConfigured { config, ok, why } => {
                if self
                    .config_ack
                    .as_ref()
                    .is_some_and(|(expected, _)| expected == &config)
                    && let Some((_, reply)) = self.config_ack.take()
                {
                    let _ = reply.send(if ok {
                        ConfigureOutcome::Acked
                    } else {
                        ConfigureOutcome::Nacked(
                            why.unwrap_or_else(|| "the output could not apply the change".into()),
                        )
                    });
                }
            }
            Event::PaintStall { inc, probe_seq } => {
                if self.active.as_ref().is_some_and(|a| a.inc == inc) && self.stall_inc != Some(inc)
                {
                    if let Some(ago) = self.page_load.covers(Instant::now()) {
                        // Not latched: a stall that persists is re-reported every 250 ms.
                        tracing::warn!(
                            inc,
                            probe_seq,
                            "K2g ignored: within the page-load grace ({} ms after PageLoaded, \
                             D-026)",
                            ago.as_millis()
                        );
                        return;
                    }
                    tracing::error!(inc, probe_seq, "K2g: paints stopped reaching the ring");
                    self.stall_inc = Some(inc);
                    self.fail(Failure::K2g).await;
                }
            }
            Event::SenderStuck {
                plane,
                in_flight_ms,
            } => {
                tracing::error!(
                    plane,
                    in_flight_ms,
                    "K5: an output sender is stuck; recycling the output process"
                );
                self.recycle_output(Failure::K5).await;
            }
            Event::OutputStats(s) => {
                tracing::debug!(?s, "output stats");
                self.health.output_stats(&self.env.channel, s);
            }
            Event::NdiRuntime(r) => {
                tracing::info!(?r, "NDI runtime");
                self.health.ndi_runtime(&self.env.channel, r);
            }
            other => tracing::warn!(?other, "output event"),
        }
    }

    /// A superseded incarnation tried to register (§2.14): make sure that renderer is gone.
    pub async fn kill_incarnation(&mut self, inc: u64) {
        for r in [&self.active, &self.standby].into_iter().flatten() {
            if r.inc == inc {
                let _ = r.handle.kill().await;
            }
        }
    }

    /// Heartbeat checks: K6 (output Pongs), K4 (control heartbeat, UI-thread latency), K3a/K3b
    /// (page beats), and the standby's health.
    async fn check(&mut self) {
        if let Some(o) = &self.output
            && o.since.elapsed() > PONG_DEADLINE
            && o.handle.pong_age() > PONG_DEADLINE
        {
            tracing::error!(
                "K6: the output process has not answered for {:?}",
                o.handle.pong_age()
            );
            return self.recycle_output(Failure::K6).await;
        }
        if self
            .output_recycles
            .back()
            .is_some_and(|t| t.elapsed() > OUTPUT_WINDOW)
        {
            self.view
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .output_red = false;
        }
        let Some(a) = &self.active else { return };
        let ui = a.handle.ui_latency();
        let startup = startup_phase(a.loaded_at.is_some(), a.since.elapsed());
        if a.since.elapsed() > PONG_DEADLINE
            && (a.handle.pong_age() > PONG_DEADLINE
                || (startup == Startup::Done && ui > UI_LATENCY_LIMIT))
        {
            tracing::error!(
                "K4: the active renderer has not answered for {:?} (UI-thread latency {ui:?})",
                a.handle.pong_age()
            );
            self.k3b_watch = None;
            return self.fail(Failure::K4).await;
        }
        if startup == Startup::Overdue {
            // D-028 (ADR 0075): the start-up bound replaces K4's UI-latency and K3a's
            // first-beat tests until the first load; past it, the renderer has failed.
            let kind = startup_failure(ui);
            tracing::error!(
                ?kind,
                inc = a.inc,
                "{kind:?}: the active renderer has not loaded its program page {:?} after \
                 configure (start-up bound {STARTUP_BOUND:?}, UI-thread latency {ui:?})",
                a.since.elapsed()
            );
            self.k3b_watch = None;
            return self.fail(kind).await;
        }
        let Ok(view) = self.channel_view().await else {
            return;
        };
        let a_inc = a.inc;
        let page = |inc: u64| view.pages.iter().find(|p| p.inc == Some(inc));
        // A registered page has loaded, even if its `PageLoaded` event was lost.
        let registered = |inc: u64| page(inc).is_some();
        for r in [&mut self.active, &mut self.standby].into_iter().flatten() {
            if r.loaded_at.is_none() && registered(r.inc) {
                r.loaded_at = Some(Instant::now());
            }
        }
        let Some(a) = &self.active else { return };
        if startup == Startup::Starting {
            self.page_seen = Some((a_inc, Instant::now()));
            return self.check_standby(&view).await;
        }
        let loading = view
            .instances
            .iter()
            .any(|i| matches!(i.phase, crate::hostbus::state::Phase::Loading));
        let deadline = if loading {
            BEAT_DEADLINE_LOADING
        } else {
            BEAT_DEADLINE
        };
        let applied = |inc: u64| page(inc).and_then(|p| p.last_applied_seq).unwrap_or(0);
        // K3a's first-beat allowance runs from configure (or promotion), or from the first
        // load if that came later (D-028).
        let a_since = a.loaded_at.map_or(a.since, |l| l.max(a.since));
        if page(a_inc).is_some() || self.page_seen.is_none_or(|(inc, _)| inc != a_inc) {
            self.page_seen = Some((a_inc, Instant::now()));
        }
        let gone_for = self.page_seen.map_or(Duration::ZERO, |(_, t)| t.elapsed());
        // How long the active page has been silent (no beat, or no page on the bus).
        let silent = match page(a_inc) {
            Some(p) => Duration::from_millis(p.beat_age_ms),
            None => gone_for,
        };
        let stalled = a_since.elapsed() > BEAT_DEADLINE_LOADING && silent > deadline;
        let standby_stopped = |seq: u64| {
            self.standby
                .as_ref()
                .and_then(|s| page(s.inc))
                .map(|p| Standby {
                    before: p.last_applied_seq.unwrap_or(0) < seq,
                    stale: p.beat_age_ms > BEAT_DEADLINE.as_millis() as u64,
                })
        };
        if let Some((seen, seq)) = self.k3b_watch {
            // K3b (§2.13.1, D-030): decided at the end of the 1 s window, not before.
            let step = k3b_step(stalled.then_some(silent), deadline, standby_stopped(seq));
            if step == K3bStep::Wait {
                return;
            }
            self.k3b_watch = None;
            match step {
                K3bStep::K3b => {
                    tracing::warn!(
                        seq,
                        watched_ms = seen.elapsed().as_millis() as u64,
                        silent_ms = silent.as_millis() as u64,
                        "K3b: both pages are still stopped on the action at the end of the window"
                    );
                    return self.poison(seq).await;
                }
                K3bStep::K3a => return self.fail(Failure::K3a).await,
                // The active is within its beat deadline again (it beats, or a load moved the
                // line to 2 s while it is still silent): a slow action, not a poison one.
                K3bStep::Cleared | K3bStep::Wait => {
                    tracing::info!(
                        seq,
                        watched_ms = seen.elapsed().as_millis() as u64,
                        silent_ms = silent.as_millis() as u64,
                        deadline_ms = deadline.as_millis() as u64,
                        "the active page is within its beat deadline again; no failure"
                    );
                }
            }
        } else if stalled {
            tracing::error!(
                inc = a_inc,
                "K3a: the active program page has not beaten for {deadline:?}"
            );
            // A K3b candidate: the oldest live action the active has not answered, which it
            // has not applied either (ADR 0067).
            let candidate = view
                .instances
                .iter()
                .filter_map(|i| i.first_unanswered)
                .min()
                .filter(|s| applied(a_inc) < *s);
            // D-030: never quarantine on the K3a tick; watch for the 1 s window first.
            if let Some(seq) = candidate
                && standby_stopped(seq).is_some_and(|s| s.before)
            {
                tracing::warn!(seq, "K3a with an action outstanding: watching both pages");
                self.k3b_watch = Some((Instant::now(), seq));
                return;
            }
            return self.fail(Failure::K3a).await;
        }
        self.check_standby(&view).await;
    }

    /// The standby's health (rebuilt when unhealthy or diverged once), its preview browser
    /// (opened once its program page is `Synced`, ADR 0124 §3) and the loop guard reset.
    async fn check_standby(&mut self, view: &crate::hostbus::ChannelView) {
        let page = |inc: u64| view.pages.iter().find(|p| p.inc == Some(inc));
        if let Some(s) = &self.standby {
            let stale = s.since.elapsed() > BEAT_DEADLINE_LOADING
                && page(s.inc)
                    .is_none_or(|p| p.beat_age_ms > BEAT_DEADLINE_LOADING.as_millis() as u64);
            if s.handle.has_exited() || stale || s.handle.pong_age() > PONG_DEADLINE * 4 {
                tracing::warn!(
                    inc = s.inc,
                    "the standby renderer is unhealthy; rebuilding it"
                );
                self.drop_standby().await;
            } else if self.diverged_rebuilds == 0 && page(s.inc).is_some_and(|p| p.diverged) {
                // §2.13.4: a diverged standby is rebuilt once; if it diverges again it stays,
                // promotable as Ready, inexact (see `standby_eligibility`).
                tracing::warn!(inc = s.inc, "the standby diverged; rebuilding it");
                self.diverged_rebuilds += 1;
                self.drop_standby().await;
            } else if page(s.inc).is_some_and(|p| p.synced_seq.is_some()) {
                let now = Instant::now();
                let visible = self.preview_target(now);
                let mut opened = false;
                if let Some(s) = &mut self.standby
                    && self.preview_on
                    && s.preview.due(now)
                {
                    // The standby holds the channel's state: open its preview now. The
                    // renderer answers PreviewLoaded (or PreviewFailed); frames turn the
                    // monitor's state to `ok`.
                    s.preview.asked(now);
                    let token = s.handle.hello.token().to_owned();
                    if let Some(hub) = &self.env.hub {
                        hub.set_preview_source(&self.env.channel, Some(token));
                    }
                    let send = s.handle.send(Down::OpenPreview).await;
                    tracing::info!(
                        inc = s.inc,
                        ok = send.is_ok(),
                        "opening the preview browser"
                    );
                    match send {
                        Ok(()) => opened = true,
                        Err(e) => tracing::warn!("OpenPreview to the standby: {e}"),
                    }
                }
                if opened {
                    // D-056 option A (a): the new preview learns at once whether anyone watches.
                    self.send_preview_visible(visible).await;
                }
            }
        }
        // Loop guard reset: a renderer that has been fine for the whole window.
        if self
            .last_promotion
            .is_some_and(|(t, _)| t.elapsed() > LOOP_WINDOW)
        {
            self.cold_attempts = 0;
        }
    }

    async fn channel_view(&self) -> Result<crate::hostbus::ChannelView, String> {
        self.env
            .bus
            .channel(&self.env.channel)
            .ok_or("no channel")?
            .inspect()
            .await
            .map_err(|e| e.to_string())
    }

    async fn drop_standby(&mut self) {
        if let Some(s) = self.standby.take() {
            let _ = s.handle.kill().await;
            self.retire(s).await;
            // Its preview went with it (ADR 0124 §3).
            self.preview_restarting();
        }
        self.start_standby();
    }

    /// Kill a renderer that is out of service and forget its incarnation and ring.
    async fn retire(&self, r: Renderer) {
        let _ = r.handle.kill().await;
        if let Some(ch) = self.env.bus.channel(&self.env.channel) {
            ch.remove_incarnation(r.inc).await;
        }
        // Reap in the background; the ring is unlinked by the registry sweep.
        tokio::spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(5), r.handle.wait_exit()).await;
            let _ = noplayout_frames::shm::unlink(&r.ring);
        });
    }

    async fn fail(&mut self, kind: Failure) {
        // An open K3b watch belongs to the incarnation that is failing now.
        self.k3b_watch = None;
        let Some(failed) = self.active.take() else {
            return;
        };
        let detected_ns = noplayout_frames::clock::mono_ns();
        let detected_utc_ms = crate::outputs::utc_ms();
        let t0 = Instant::now();
        let failed_inc = failed.inc;
        let looping = self
            .last_promotion
            .is_some_and(|(t, k)| k == kind && t.elapsed() < LOOP_WINDOW);
        let channel = self.channel_view().await.ok();
        let standby = channel
            .as_ref()
            .map(|v| self.standby_eligibility(v))
            .unwrap_or_default();
        let ready = promotable(kind, standby);
        if !ready && let (Some(v), Some(s)) = (&channel, &self.standby) {
            // Why the standby was passed over: the operator's first question after a cold path.
            let page = v.pages.iter().find(|p| p.inc == Some(s.inc));
            tracing::warn!(
                ?kind,
                ?standby,
                last_seq = v.last_seq,
                settled_seq = v.settled_seq,
                in_flight = ?v.in_flight,
                page = ?page.map(|p| (p.role, p.diverged, p.synced_seq, p.last_applied_seq, p.accepted_seq, p.outstanding.as_deref(), p.last_beat, p.beat_age_ms, p.recovery.len())),
                instances = ?v.instances.iter().map(|i| (i.generation, i.cued)).collect::<Vec<_>>(),
                exited = s.handle.has_exited(),
                pong_age_ms = s.handle.pong_age().as_millis() as u64,
                "the standby is not promotable"
            );
        }
        let flags = match (&channel, &self.standby) {
            (Some(v), Some(s)) if ready => crate::recovery::onair_flags(
                v.pages.iter().find(|p| p.inc == Some(s.inc)),
                &v.instances,
            ),
            _ => vec![],
        };
        let mut record = Record {
            kind,
            detected_utc_ms,
            reason: failure_reason(kind),
            path: "warm",
            failed_inc,
            new_inc: None,
            detected_ns,
            switched_ms: None,
            standby,
            flags,
        };
        if ready
            && !looping
            && let Some(sb) = self.standby.take()
        {
            // Warm promotion (§2.13.3).
            self.activate_output(&sb).await;
            record.switched_ms = Some(t0.elapsed().as_secs_f64() * 1e3);
            // ADR 0124 §3: the new active closes its preview before its frame rate rises; the
            // preview monitor shows "Preview restarting…" until the replacement standby has one.
            if let Err(e) = sb.handle.send(Down::ClosePreview).await {
                tracing::warn!("ClosePreview to the standby: {e}");
            }
            self.preview_restarting();
            if let Err(e) = sb.handle.send(Down::Role { active: true }).await {
                tracing::warn!("Role{{active}} to the standby: {e}");
            }
            if let Some(ch) = self.env.bus.channel(&self.env.channel) {
                ch.promote(sb.inc).await;
            }
            tracing::warn!(?kind, failed_inc, new_inc = sb.inc, "warm promotion");
            record.new_inc = Some(sb.inc);
            let mut sb = sb;
            sb.since = Instant::now();
            self.active = Some(sb);
            self.last_promotion = Some((Instant::now(), kind));
            self.view
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .promotions += 1;
            self.retire(failed).await;
            self.start_standby();
        } else {
            // Cold restore: no ready standby, or the loop guard (a repeat within 10 s).
            if looping {
                tracing::error!(?kind, "loop guard: the promoted renderer failed again");
            }
            if let Some(sb) = self.standby.take() {
                self.retire(sb).await;
                self.preview_restarting();
            }
            let slot = failed.slot;
            self.retire(failed).await;
            if let Some((_, t)) = self.pending.take() {
                t.abort();
            }
            if self.cold_attempts >= COLD_BACKOFF.len() {
                tracing::error!(
                    "Renderer can't draw: giving up after {} cold restores",
                    self.cold_attempts
                );
                record.path = "red";
                self.view.lock().unwrap_or_else(|p| p.into_inner()).red = true;
            } else {
                record.path = "cold";
                let wait = if looping {
                    COLD_BACKOFF[self.cold_attempts]
                } else {
                    Duration::ZERO
                };
                self.cold_attempts += usize::from(looping);
                self.cold_slot = other(slot);
                self.cold_due = Some(tokio::time::Instant::now() + wait);
            }
        }
        let (path, reason) = (record.path, record.reason);
        self.view
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .records
            .push(record);
        // GAP-H7: the Events ring.
        let name = self.channel_name();
        let (tone, template) = match path {
            "warm" => (
                crate::health::EventTone::Warn,
                wording::RENDERER_RESTARTED_WARM,
            ),
            "red" => (crate::health::EventTone::Error, wording::RENDERER_CANT_DRAW),
            _ => (
                crate::health::EventTone::Warn,
                wording::RENDERER_RESTARTED_COLD,
            ),
        };
        self.health
            .event(tone, wording::fill(template, &name, reason));
    }

    /// K3b (§2.13.3): quarantine the action both replicas hung on, then cold-restore without it.
    async fn poison(&mut self, seq: u64) {
        let q = match self.env.bus.channel(&self.env.channel) {
            Some(ch) => ch.quarantine(seq).await,
            None => None,
        };
        match &q {
            Some(q) => tracing::error!(
                seq = q.seq,
                instance = %q.instance_id,
                "K3b: {}; cold restore without it",
                q.message
            ),
            None => tracing::error!(seq, "K3b: the action is not in the journal"),
        }
        self.fail(Failure::K3b).await;
        if let Some(q) = &q {
            self.quarantined_at.insert(q.seq, crate::outputs::utc_ms());
        }
        let mut v = self.view.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(q) = q {
            if let Some(r) = v.records.last_mut()
                && r.kind == Failure::K3b
            {
                r.flags.push(q.message.clone());
            }
            v.quarantined.push(q);
        }
    }

    /// K5 stuck / K6 (§5.4): take the output process out of service and respawn it, now or
    /// after the loop guard's back-off. The renderers keep painting into their rings.
    async fn recycle_output(&mut self, kind: Failure) {
        if let Some((_, reply)) = self.config_ack.take() {
            tracing::warn!("the output restarted while applying settings");
            let _ = reply.send(ConfigureOutcome::Lost);
        }
        let Some(old) = self.output.take() else {
            return;
        };
        let detected_ns = noplayout_frames::clock::mono_ns();
        let _ = old.handle.kill().await;
        // The old process must be gone before the new one claims the same sender names.
        let _ = tokio::time::timeout(Duration::from_secs(2), old.handle.wait_exit()).await;
        let now = Instant::now();
        while self
            .output_recycles
            .front()
            .is_some_and(|t| now.duration_since(*t) > OUTPUT_WINDOW)
        {
            self.output_recycles.pop_front();
        }
        // The back-off streak: consecutive recycles each within 60 s of the one before.
        let streak = self
            .output_recycles
            .iter()
            .rev()
            .scan(now, |next, t| {
                let close = next.duration_since(*t) <= OUTPUT_REPEAT;
                *next = *t;
                close.then_some(())
            })
            .count();
        self.output_recycles.push_back(now);
        let red = self.output_recycles.len() >= 3;
        let wait = if red {
            OUTPUT_BACKOFF[3]
        } else if streak == 0 {
            Duration::ZERO
        } else {
            OUTPUT_BACKOFF[(streak - 1).min(2)]
        };
        let inc = self.active.as_ref().map_or(0, |a| a.inc);
        {
            let mut v = self.view.lock().unwrap_or_else(|p| p.into_inner());
            v.output_recycles += 1;
            v.output_red |= red;
            v.records.push(Record {
                kind,
                detected_utc_ms: crate::outputs::utc_ms(),
                reason: failure_reason(kind),
                path: "output",
                failed_inc: inc,
                new_inc: None,
                detected_ns,
                switched_ms: None,
                standby: Default::default(),
                flags: vec!["NDI output restarted: a sender stopped responding".into()],
            });
        }
        // GAP-H4: the strip's "NDI output restarted" line reads this; GAP-H7: the Events ring.
        self.output_last_restart = Some(crate::health::LastRestart {
            at_utc_ms: crate::outputs::utc_ms(),
            reason: failure_reason(kind).into(),
        });
        let restart = self.output_last_restart.clone();
        crate::health::update(&self.health.output(), |h| h.last_restart = restart);
        let name = self.channel_name();
        self.health.event(
            if red {
                crate::health::EventTone::Error
            } else {
                crate::health::EventTone::Warn
            },
            wording::fill(wording::OUTPUT_RESTARTED, &name, failure_reason(kind)),
        );
        if red {
            tracing::error!("output loop guard: 3 recycles in 5 min; the channel is red");
        }
        if wait.is_zero() {
            self.respawn_output().await;
        } else {
            tracing::warn!(?wait, "output loop guard: respawn backs off");
            self.output_due = Some(tokio::time::Instant::now() + wait);
        }
    }

    /// Start a new output process on the old slot phase and point it at the active ring.
    async fn respawn_output(&mut self) {
        let Some(mut spec) = self.env.output.clone() else {
            return;
        };
        self.output_generation += 1;
        spec.args.extend([
            OsString::from("--phase-ns"),
            self.env.epoch_mono_ns.to_string().into(),
            OsString::from("--generation"),
            self.output_generation.to_string().into(),
        ]);
        spec.env_remove.push(ENV_FAULT_INJECT);
        let handle = match children::launch(spec, self.health.output()).await {
            Ok(h) => h,
            Err(e) => {
                tracing::error!("output respawn failed: {e}");
                let i = self.output_recycles.len().min(OUTPUT_BACKOFF.len() - 1);
                self.output_due = Some(tokio::time::Instant::now() + OUTPUT_BACKOFF[i]);
                return;
            }
        };
        if let noplayout_proto::Hello::Output(h) = &handle.hello {
            // A new epoch (§5.1): k and the timecode restart; the slot phase is kept.
            tracing::warn!(
                generation = self.output_generation,
                epoch_mono_ns = h.epoch.mono_ns,
                utc_100ns = h.epoch.utc_100ns,
                "output respawned: new timecode epoch"
            );
            if let Some(ch) = self.env.bus.channel(&self.env.channel) {
                ch.set_slot_clock(Some(crate::time::SlotClock {
                    epoch_mono_ns: h.epoch.mono_ns,
                    rate: noplayout_frames::clock::Rate {
                        num: self.env.format.rate_num,
                        den: self.env.format.rate_den,
                    },
                }))
                .await;
            }
        }
        self.output = Some(Output {
            events: handle.take_events(),
            handle,
            since: Instant::now(),
        });
        self.configure_output().await;
        if let Some(a) = &self.active {
            self.activate_output(a).await;
        }
        let mut v = self.view.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(r) = v
            .records
            .iter_mut()
            .rev()
            .find(|r| r.path == "output" && r.switched_ms.is_none())
        {
            r.new_inc = self.active.as_ref().map(|a| a.inc);
            r.switched_ms = Some((noplayout_frames::clock::mono_ns() - r.detected_ns) as f64 / 1e6);
        }
    }

    fn cold_restore(&mut self) {
        tracing::warn!(slot = self.cold_slot, "cold restore onto a fresh renderer");
        self.view
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .cold_restores += 1;
        let env = self.env.clone();
        self.pending = Some((true, tokio::spawn(launch(env, self.cold_slot, true))));
    }

    async fn launched(
        &mut self,
        r: Result<Result<Renderer, RendererStartError>, tokio::task::JoinError>,
    ) {
        let Some((as_active, _)) = self.pending.take() else {
            return;
        };
        match r {
            Ok(Ok(r)) if as_active => {
                self.activate_output(&r).await;
                tracing::warn!(inc = r.inc, "cold restore: the new renderer is active");
                if let Some(rec) = self
                    .view
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .records
                    .last_mut()
                    && rec.path == "cold"
                    && rec.new_inc.is_none()
                {
                    rec.new_inc = Some(r.inc);
                    rec.switched_ms =
                        Some((noplayout_frames::clock::mono_ns() - rec.detected_ns) as f64 / 1e6);
                }
                self.active = Some(r);
                let kind = self
                    .view
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .records
                    .last()
                    .map_or(Failure::K1, |r| r.kind);
                self.last_promotion = Some((Instant::now(), kind));
                let name = self.channel_name();
                self.health.event(
                    crate::health::EventTone::Ok,
                    wording::fill(wording::RENDERER_RECOVERED, &name, ""),
                );
                self.start_standby();
            }
            Ok(Ok(r)) => {
                tracing::info!(
                    inc = r.inc,
                    slot = r.slot,
                    "standby renderer up; rebuilding"
                );
                self.standby_launch_failures = 0;
                self.standby = Some(r);
            }
            Ok(Err(e)) => {
                tracing::error!(as_active, "renderer launch failed: {e}");
                self.after_launch_failure(as_active);
            }
            Err(e) => {
                tracing::error!(as_active, "renderer launch task failed: {e}");
                self.after_launch_failure(as_active);
            }
        }
    }

    fn after_launch_failure(&mut self, as_active: bool) {
        if !as_active {
            self.standby_launch_failures = self.standby_launch_failures.saturating_add(1);
        }
        if as_active {
            if self.cold_attempts >= COLD_BACKOFF.len() {
                self.view.lock().unwrap_or_else(|p| p.into_inner()).red = true;
            } else {
                self.cold_due =
                    Some(tokio::time::Instant::now() + COLD_BACKOFF[self.cold_attempts]);
                self.cold_attempts += 1;
            }
        }
        // A failed standby launch is retried on the next fault-free heartbeat.
    }

    /// Both exact and ready-inexact are promotable; not-ready is never warm-promoted.
    fn standby_eligibility(
        &self,
        view: &crate::hostbus::ChannelView,
    ) -> crate::recovery::StandbyEligibility {
        let Some(s) = &self.standby else {
            return Default::default();
        };
        let page = view
            .pages
            .iter()
            .find(|p| p.inc == Some(s.inc) && p.role == crate::hostbus::wire::Role::Program);
        // A standby that diverged again after one rebuild is still the better recovery
        // option (§2.13.4): promotable, but never exact.
        let tolerated = self.diverged_rebuilds > 0 && page.is_some_and(|p| p.diverged);
        let page = page.map(|p| {
            let mut p = p.clone();
            p.diverged &= !tolerated;
            p
        });
        let e = crate::recovery::eligibility(
            page.as_ref(),
            // An action dispatched within the grace is in flight to a live standby, not a
            // standby that is behind (§2.13.3a lists rebuilding, not Synced, not beating); so is
            // an older action the standby is still running while the active has not finished it
            // either (ADR 0079).
            view.settled_seq,
            !s.handle.has_exited() && s.handle.pong_age() < PONG_DEADLINE,
            &view.instances,
            &view.in_flight,
        );
        if tolerated && e == crate::recovery::StandbyEligibility::Exact {
            crate::recovery::StandbyEligibility::ReadyInexact
        } else {
            e
        }
    }

    async fn publish(&mut self) {
        if self.standby.is_none() && self.pending.is_none() && self.active.is_some() {
            self.start_standby();
        }
        let channel = self.channel_view().await.ok();
        let eligibility = channel
            .as_ref()
            .map(|v| self.standby_eligibility(v))
            .unwrap_or_default();
        let indicator = channel
            .as_ref()
            .map(|v| {
                let page = self
                    .standby
                    .as_ref()
                    .and_then(|s| v.pages.iter().find(|p| p.inc == Some(s.inc)));
                crate::recovery::standby_indicator(eligibility, page, &v.instances)
            })
            .unwrap_or_else(|| "Standby: rebuilding / not ready".into());
        let onair = channel
            .as_ref()
            .map(|v| {
                let page = self
                    .active
                    .as_ref()
                    .and_then(|a| v.pages.iter().find(|p| p.inc == Some(a.inc)));
                crate::recovery::onair_flags(page, &v.instances)
            })
            .unwrap_or_default();
        let bus = channel.as_ref().map(|v| v.counters.clone());
        // GAP-H6: resident memory per child, about once a second (never on the frame path).
        let pids: Vec<u32> = [
            self.active.as_ref().and_then(|r| r.handle.pid),
            self.standby.as_ref().and_then(|r| r.handle.pid),
            self.output.as_ref().and_then(|o| o.handle.pid),
        ]
        .into_iter()
        .flatten()
        .collect();
        if let Some(memory) = self.memory.poll(&pids, Instant::now()) {
            let slots = [
                self.active.as_ref().map(|r| (r.handle.pid, &r.health)),
                self.standby.as_ref().map(|r| (r.handle.pid, &r.health)),
            ];
            for (pid, slot) in slots.into_iter().flatten() {
                let mb = pid.and_then(|p| memory.get(&p).copied());
                crate::health::update(slot, |h| h.memory_mb = mb);
            }
            let out_pid = self.output.as_ref().and_then(|o| o.handle.pid);
            let mb = out_pid.and_then(|p| memory.get(&p).copied());
            crate::health::update(&self.health.output(), |h| h.memory_mb = mb);
        }
        if let Some(restart) = &self.output_last_restart {
            // A respawn starts the slot afresh; the last recycle stays visible (GAP-H4).
            let restart = restart.clone();
            crate::health::update(&self.health.output(), |h| h.last_restart = Some(restart));
        }
        let read = |h: &Arc<RwLock<ChildHealth>>| h.read().map(|g| g.clone()).ok();
        self.health.publish_renderers(
            self.active.as_ref().and_then(|r| read(&r.health)),
            self.standby.as_ref().and_then(|r| read(&r.health)),
        );
        self.health
            .publish_recovery(self.recovery_health(channel.as_ref(), eligibility));
        let mut v = self.view.lock().unwrap_or_else(|p| p.into_inner());
        v.active_inc = self.active.as_ref().map(|r| r.inc);
        v.active_pid = self.active.as_ref().and_then(|r| r.handle.pid);
        v.standby_inc = self.standby.as_ref().map(|r| r.inc);
        v.standby_pid = self.standby.as_ref().and_then(|r| r.handle.pid);
        v.standby_ready = eligibility.promotable();
        v.standby_eligibility = eligibility;
        v.standby_indicator = indicator;
        v.onair_flags = onair;
        v.output_pid = self.output.as_ref().and_then(|o| o.handle.pid);
        v.output_generation = self.output_generation;
        v.last_seq = channel.as_ref().map_or(0, |c| c.last_seq);
        v.pages = channel.map(|v| v.pages).unwrap_or_default();
        v.bus = bus;
        if let Ok(json) = serde_json::to_value(&*v) {
            self.health.publish_supervisor(json);
        }
    }

    /// The Health Recovery block (ADR 0124 §5): standby state, journal lengths and page lag,
    /// read from the `inspect` view (counts only; no journal is cloned).
    fn recovery_health(
        &self,
        view: Option<&crate::hostbus::ChannelView>,
        eligibility: crate::recovery::StandbyEligibility,
    ) -> crate::health::RecoveryHealth {
        use crate::health::{InstanceRecovery, PageKind, PageLag, StandbyHealth, StandbyState};
        let state = if !self.standby_enabled {
            StandbyState::Off
        } else if self.standby.is_some() && eligibility.promotable() {
            StandbyState::Ready
        } else if self.standby_launch_failures > 0 && self.standby.is_none() {
            // Sticky until a launch succeeds (the retry on the next heartbeat does not hide it).
            StandbyState::Failed
        } else {
            StandbyState::Rebuilding
        };
        let active_inc = self.active.as_ref().map(|r| r.inc);
        let standby_inc = self.standby.as_ref().map(|r| r.inc);
        // GAP-H1/H2: counters and the last failover from the records; the cold path in progress.
        let (restarts, failovers, last_failover, last_recovered, red, quarantined) = {
            let v = self.view.lock().unwrap_or_else(|p| p.into_inner());
            let renderer = |r: &&Record| r.path != "output";
            let last = v.records.iter().rev().find(renderer);
            let failover = last.map(|r| crate::health::FailoverHealth {
                at_utc_ms: r.detected_utc_ms,
                duration_ms: r.switched_ms,
                kind: if r.path == "warm" {
                    crate::health::FailoverKind::Warm
                } else {
                    crate::health::FailoverKind::Cold
                },
                reason: r.reason.to_owned(),
            });
            let recovered = v.records.iter().rev().filter(renderer).find_map(|r| {
                r.switched_ms.map(|ms| crate::health::RecoveredHealth {
                    at_utc_ms: r.detected_utc_ms.saturating_add(ms as u64),
                })
            });
            (
                u32::try_from(v.promotions + v.cold_restores).unwrap_or(u32::MAX),
                u32::try_from(v.promotions).unwrap_or(u32::MAX),
                failover,
                recovered,
                v.red,
                v.quarantined.clone(),
            )
        };
        let restoring = !red
            && (self.active.is_none()
                || self.cold_due.is_some()
                || self
                    .pending
                    .as_ref()
                    .is_some_and(|(as_active, _)| *as_active));
        // GAP-H3: each instance's copy in the active and the standby page, structured.
        let page_of = |inc: Option<u64>| {
            view.and_then(|v| {
                v.pages.iter().find(|p| {
                    p.role == crate::hostbus::wire::Role::Program && inc.is_some() && p.inc == inc
                })
            })
        };
        let copy = |page: Option<&crate::hostbus::state::PageView>, id: &str, generation: u64| {
            page.and_then(|p| {
                p.recovery
                    .iter()
                    .find(|r| r.instance_id == id && r.generation == generation)
                    .map(crate::health::CopyHealth::from_record)
            })
        };
        let active_page = page_of(active_inc);
        let standby_page = page_of(standby_inc);
        let inexact = view
            .map(|v| {
                standby_page
                    .into_iter()
                    .flat_map(|p| &p.recovery)
                    .filter(|r| {
                        !r.timers.is_empty()
                            && v.instances.iter().any(|i| {
                                !i.cued
                                    && i.instance_id == r.instance_id
                                    && i.generation == r.generation
                            })
                    })
                    .map(|r| crate::health::InexactCopy {
                        instance_id: r.instance_id.clone(),
                        timers: crate::health::CopyHealth::from_record(r).timers,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let (instances, pages) = match view {
            None => (vec![], vec![]),
            Some(v) => (
                v.instances
                    .iter()
                    .map(|i| InstanceRecovery {
                        instance_id: i.instance_id.clone(),
                        generation: i.generation,
                        layer: i.layer,
                        cued: i.cued,
                        journal_len: i.journal_len,
                        copy_on_air: copy(active_page, &i.instance_id, i.generation),
                        copy_in_standby: copy(standby_page, &i.instance_id, i.generation),
                        quarantined: quarantined
                            .iter()
                            .rev()
                            .find(|q| q.instance_id == i.instance_id)
                            .map(|q| crate::health::QuarantinedHealth {
                                action_id: q.action.clone(),
                                at_utc_ms: self.quarantined_at.get(&q.seq).copied().unwrap_or(0),
                            }),
                    })
                    .collect(),
                v.pages
                    .iter()
                    .filter_map(|p| {
                        let page = match p.role {
                            crate::hostbus::wire::Role::Program if p.inc == active_inc => {
                                PageKind::ProgramActive
                            }
                            crate::hostbus::wire::Role::Program if p.inc == standby_inc => {
                                PageKind::ProgramStandby
                            }
                            crate::hostbus::wire::Role::Preview => PageKind::Preview,
                            // Web mirrors and the editor join in M3/M5 (D-031).
                            _ => return None,
                        };
                        Some(PageLag {
                            page,
                            inc: p.inc,
                            since_last_ms: p.beat_age_ms,
                            lag_ms: p.lag_ms,
                            behind_seq: v.last_seq.saturating_sub(p.last_applied_seq.unwrap_or(0)),
                        })
                    })
                    .collect(),
            ),
        };
        crate::health::RecoveryHealth {
            standby: StandbyHealth {
                state,
                eligibility,
                launch_failures: self.standby_launch_failures,
                inexact,
            },
            instances,
            pages,
            restoring,
            restarts,
            failovers,
            last_failover,
            last_recovered,
            cant_draw: red,
            tries: u32::try_from(self.cold_attempts).unwrap_or(u32::MAX),
        }
    }

    /// Shut every renderer down, then the output process (engine stop).
    pub async fn shutdown(mut self) {
        if let Some((_, t)) = self.pending.take() {
            // Finish a bounded launch before shutting it down. Aborting after its Hello
            // could otherwise detach a child, or leave its incarnation across a restart.
            if let Ok(Ok(r)) = t.await {
                let _ = r.handle.shutdown().await;
                if let Some(ch) = self.env.bus.channel(&self.env.channel) {
                    ch.remove_incarnation(r.inc).await;
                }
                let _ = noplayout_frames::shm::unlink(&r.ring);
            }
        }
        for r in [self.active.take(), self.standby.take()]
            .into_iter()
            .flatten()
        {
            if let Some(ch) = self.env.bus.channel(&self.env.channel) {
                ch.remove_incarnation(r.inc).await;
            }
            let _ = noplayout_frames::shm::unlink(&r.ring);
            match r.handle.shutdown().await {
                Ok(status) => tracing::info!(slot = r.slot, %status, "renderer stopped"),
                Err(e) => tracing::warn!(slot = r.slot, "renderer: {e}"),
            }
        }
        if let Some(o) = self.output.take() {
            match o.handle.shutdown().await {
                Ok(status) => tracing::info!(%status, "output stopped"),
                Err(e) => tracing::warn!("output: {e}"),
            }
        }
    }
}

async fn recv(rx: Option<&mut mpsc::UnboundedReceiver<Event>>) -> Option<Event> {
    match rx {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

fn log_event(role: &str, ev: Event) {
    match ev {
        Event::Console { error: true, text } => {
            tracing::warn!(target: "program_page", role, "console error: {text}");
        }
        Event::Console { text, .. } => tracing::debug!(target: "program_page", role, "{text}"),
        other => tracing::info!(role, ?other, "renderer event"),
    }
}

/// D-026: when the latest renderer `PageLoaded` arrived (active or standby: a standby's load
/// starves the active's paints on a small host, CI data in ADR 0072).
#[derive(Debug, Default, Clone, Copy)]
struct PageLoadGrace {
    last: Option<Instant>,
}

impl PageLoadGrace {
    fn loaded(&mut self, at: Instant) {
        self.last = Some(at);
    }

    /// `Some(time since the load)` while a `PaintStall` at `at` falls inside the grace.
    fn covers(&self, at: Instant) -> Option<Duration> {
        let ago = at.saturating_duration_since(self.last?);
        (ago < PAGE_LOAD_GRACE).then_some(ago)
    }
}

/// D-028 (ADR 0075): where the active renderer stands against the start-up bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Startup {
    /// Its page has loaded: every test applies as before.
    Done,
    /// Configured less than `STARTUP_BOUND` ago and not loaded yet: K4's UI-latency test and
    /// K3a's first-beat test are off (K1, K2 and K4's control heartbeat still apply).
    Starting,
    /// Not loaded `STARTUP_BOUND` after configure: a start-up failure.
    Overdue,
}

fn startup_phase(loaded: bool, configured_for: Duration) -> Startup {
    match (loaded, configured_for > STARTUP_BOUND) {
        (true, _) => Startup::Done,
        (false, false) => Startup::Starting,
        (false, true) => Startup::Overdue,
    }
}

/// The failure a renderer past the start-up bound is recorded as: K4 while its CEF UI thread
/// is still blocked, else K3a (its page never came up).
fn startup_failure(ui_latency: Duration) -> Failure {
    if ui_latency > UI_LATENCY_LIMIT {
        Failure::K4
    } else {
        Failure::K3a
    }
}

/// Whether `kind` takes the warm path onto a standby of eligibility `standby` (the loop guard
/// is judged apart): Exact and Ready-inexact are promotable; Not ready never is; K3b never is,
/// whatever the standby reads, since the action froze every replica (ADR 0067, ADR 0079).
fn promotable(kind: Failure, standby: crate::recovery::StandbyEligibility) -> bool {
    standby.promotable() && kind != Failure::K3b
}

/// The standby page against a K3b candidate action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Standby {
    /// It has not applied the action (`lastAppliedSeq` < the candidate's seq).
    before: bool,
    /// No beat for more than `BEAT_DEADLINE`.
    stale: bool,
}

/// One supervisor tick of an open K3b watch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum K3bStep {
    /// Inside the window: rule later.
    Wait,
    /// The active page is within its beat deadline again: it beats, or a `load` dispatched
    /// mid-watch moved the line to 2 s while it is still silent (the next tick judges it against
    /// that line). A slow action, no failure.
    Cleared,
    /// Fail the active as K3a: the standby got past the action, kept beating through the
    /// window, or has no page.
    K3a,
    /// Both pages still stopped on the action at the end of the window: quarantine it.
    K3b,
}

/// K3b's ruling (§2.13.1, D-030, ADR 0067 §1): the window ends when the active page has been
/// silent for `deadline` + `K3B_WINDOW`. Before that only the active clearing its deadline or
/// the standby getting past the action decides. `active_silent` is `None` once the active is
/// within its deadline again; `standby` is `None` if the standby has no page on the bus.
fn k3b_step(
    active_silent: Option<Duration>,
    deadline: Duration,
    standby: Option<Standby>,
) -> K3bStep {
    let Some(silent) = active_silent else {
        return K3bStep::Cleared;
    };
    match standby {
        None | Some(Standby { before: false, .. }) => K3bStep::K3a,
        Some(_) if silent < deadline + K3B_WINDOW => K3bStep::Wait,
        Some(Standby { stale: true, .. }) => K3bStep::K3b,
        Some(Standby { stale: false, .. }) => K3bStep::K3a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The supervisor's 100 ms tick against a renderer configured at 0 that has loaded at
    /// `loaded` (if ever) and whose UI thread is blocked over `hung` (ms from configure).
    /// Returns the first tick at which K4 (UI latency) or the start-up bound fails it.
    fn first_ui_failure(loaded: Option<u64>, hung: std::ops::Range<u64>) -> Option<(u64, Failure)> {
        (1..=100).map(|i| i * 100).find_map(|t| {
            let ui = if hung.contains(&t) {
                Duration::from_millis(t - hung.start)
            } else {
                Duration::ZERO
            };
            let loaded = loaded.is_some_and(|l| t >= l);
            match startup_phase(loaded, Duration::from_millis(t)) {
                Startup::Done if ui > UI_LATENCY_LIMIT => Some((t, Failure::K4)),
                Startup::Overdue => Some((t, startup_failure(ui))),
                _ => None,
            }
        })
    }

    #[test]
    fn a_slow_first_load_is_not_a_failure_inside_the_start_up_bound() {
        // Windows CI static-scene: UI thread busy ~640 ms about 1 s after configure, page
        // loaded at 2.1 s (K4 at 1.0 s and K3a at 2.0 s before D-028).
        assert_eq!(first_ui_failure(Some(2_100), 400..1_040), None);
        assert_eq!(
            startup_phase(false, Duration::from_millis(4_999)),
            Startup::Starting
        );
        assert_eq!(startup_phase(false, STARTUP_BOUND), Startup::Starting);
    }

    #[test]
    fn a_start_up_hang_past_the_bound_is_still_caught() {
        // UI thread blocked from 300 ms and never loads: K4 at the bound, not later.
        assert_eq!(
            first_ui_failure(None, 300..60_000),
            Some((5_100, Failure::K4))
        );
        // The page never loads with the UI thread free: K3a at the bound.
        assert_eq!(first_ui_failure(None, 0..0), Some((5_100, Failure::K3a)));
        assert_eq!(
            startup_phase(false, STARTUP_BOUND + Duration::from_millis(1)),
            Startup::Overdue
        );
    }

    #[test]
    fn after_the_first_load_the_ui_latency_test_applies_at_once() {
        // Loaded at 800 ms, UI thread blocked from 1 s: K4 as soon as latency passes 500 ms.
        assert_eq!(
            first_ui_failure(Some(800), 1_000..9_000),
            Some((1_600, Failure::K4))
        );
        // A UI block that spans the first load: K4 on the first tick after the load.
        assert_eq!(
            first_ui_failure(Some(3_000), 1_000..9_000),
            Some((3_000, Failure::K4))
        );
        assert_eq!(startup_phase(true, Duration::from_secs(60)), Startup::Done);
    }

    /// The output's judge re-reports a continuing stall every 250 ms (`noplayout-output`'s
    /// `paint_stall_is_timed_from_the_oldest_unanswered_probe`). Returns the first report the
    /// grace lets through, as an offset from the load, for a stall first reported at `first`.
    fn caught_at(grace: &PageLoadGrace, load: Instant, first: Duration) -> Option<Duration> {
        (0..40)
            .map(|i| first + Duration::from_millis(250) * i)
            .find(|t| grace.covers(load + *t).is_none())
    }

    #[test]
    fn a_stall_inside_the_page_load_grace_is_ignored() {
        let load = Instant::now();
        let mut g = PageLoadGrace::default();
        g.loaded(load);
        for ms in [0, 100, 600, 1000, 1499] {
            assert!(
                g.covers(load + Duration::from_millis(ms)).is_some(),
                "{ms} ms after PageLoaded"
            );
        }
        assert_eq!(g.covers(load + PAGE_LOAD_GRACE), None);
    }

    #[test]
    fn a_real_stall_that_persists_past_the_grace_is_still_caught() {
        let load = Instant::now();
        let mut g = PageLoadGrace::default();
        g.loaded(load);
        // A real stall starting at the load: first report 250 ms in, re-reported every 250 ms.
        let caught = caught_at(&g, load, Duration::from_millis(250)).expect("caught");
        assert_eq!(caught, PAGE_LOAD_GRACE);
        assert!(caught <= PAGE_LOAD_GRACE + Duration::from_millis(250));
        // A stall first reported just before the grace ends is caught on its next report.
        let caught = caught_at(&g, load, Duration::from_millis(1400)).expect("caught");
        assert_eq!(caught, Duration::from_millis(1650));
    }

    #[test]
    fn with_no_page_load_or_after_the_grace_a_stall_is_caught_at_once() {
        let now = Instant::now();
        assert_eq!(PageLoadGrace::default().covers(now), None);
        let mut g = PageLoadGrace::default();
        g.loaded(now);
        let at = now + Duration::from_secs(11); // S7a injects ≥ 11 s after a recovery
        assert_eq!(g.covers(at), None);
        // A later load (standby rebuild) opens a new window.
        g.loaded(at);
        assert!(g.covers(at + Duration::from_millis(200)).is_some());
    }

    /// One page in a K3b timeline: silent (no beats) over `silent`, ms from the last beat both
    /// pages sent before the action. `applies`: when it gets past the action, if ever.
    struct Lane {
        silent: std::ops::Range<u64>,
        applies: Option<u64>,
    }

    impl Lane {
        fn beat_age(&self, t: u64) -> u64 {
            if self.silent.contains(&t) {
                t - self.silent.start
            } else {
                0
            }
        }
    }

    /// The supervisor's 100 ms tick over a K3a/K3b timeline (`check`'s K3 branch, with an action
    /// outstanding that the active has not applied, at the beat deadline `deadline_ms`).
    /// Returns the first tick that ends it: the active recovered, K3a or K3b.
    fn k3_outcome(active: &Lane, standby: &Lane, deadline_ms: u64) -> Option<(u64, K3bStep)> {
        let deadline = Duration::from_millis(deadline_ms);
        let mut watching = false;
        (1..=100).map(|i| i * 100).find_map(|t| {
            let silent = Duration::from_millis(active.beat_age(t));
            let stalled = silent > deadline;
            let sb = Standby {
                before: standby.applies.is_none_or(|a| t < a),
                stale: standby.beat_age(t) > BEAT_DEADLINE.as_millis() as u64,
            };
            if watching {
                let step = k3b_step(stalled.then_some(silent), deadline, Some(sb));
                return (step != K3bStep::Wait).then_some((t, step));
            }
            if stalled {
                if !sb.before {
                    return Some((t, K3bStep::K3a));
                }
                watching = true;
            }
            None
        })
    }

    #[test]
    fn a_slow_action_that_silences_both_pages_briefly_is_not_quarantined() {
        // macos-x64 `weather` (rework D, D1): `playAction` outstanding on both pages for the
        // Lottie intro, both pages silent ~0.6 s. Before D-030 this was K3b at the K3a tick.
        let active = Lane {
            silent: 0..650,
            applies: Some(900),
        };
        let standby = Lane {
            silent: 0..620,
            applies: Some(880),
        };
        assert_eq!(
            k3_outcome(&active, &standby, 500),
            Some((700, K3bStep::Cleared))
        );
        // Recovering late in the window is still no failure.
        let active = Lane {
            silent: 0..1_450,
            applies: None,
        };
        let standby = Lane {
            silent: 0..60_000,
            applies: None,
        };
        assert_eq!(
            k3_outcome(&active, &standby, 500),
            Some((1_500, K3bStep::Cleared))
        );
    }

    #[test]
    fn a_real_poison_action_is_still_caught_at_1_5_s() {
        // Both pages hang on the action for good: K3a at 600 ms, then K3b when the active has
        // been silent for 500 ms + the 1 s window, never before.
        let hung = || Lane {
            silent: 0..60_000,
            applies: None,
        };
        let at = k3_outcome(&hung(), &hung(), 500);
        assert_eq!(at, Some((1_500, K3bStep::K3b)));
        assert!(at.unwrap().0 <= (BEAT_DEADLINE + K3B_WINDOW).as_millis() as u64);
        // The standby stopping later than the active (it got the action later) is still K3b.
        let late = Lane {
            silent: 300..60_000,
            applies: None,
        };
        assert_eq!(k3_outcome(&hung(), &late, 500), Some((1_500, K3bStep::K3b)));
        // During a load (2 s line) the window runs from the 2 s deadline.
        assert_eq!(
            k3_outcome(&hung(), &hung(), 2_000),
            Some((3_000, K3bStep::K3b))
        );
        // K3a seen late (local `recovery/poison-action`: the first-beat allowance held it to
        // 1,315 ms of silence): the ruling still waits for 1.5 s of silence.
        let stuck = Some(Standby {
            before: true,
            stale: true,
        });
        let ms = Duration::from_millis;
        assert_eq!(
            k3b_step(Some(ms(1_415)), BEAT_DEADLINE, stuck),
            K3bStep::Wait
        );
        assert_eq!(
            k3b_step(Some(ms(1_519)), BEAT_DEADLINE, stuck),
            K3bStep::K3b
        );
    }

    #[test]
    fn a_standby_that_gets_past_the_action_or_keeps_beating_makes_it_k3a() {
        let hung = Lane {
            silent: 0..60_000,
            applies: None,
        };
        // The standby applies the action inside the window: K3a at once, no quarantine.
        let past = Lane {
            silent: 0..700,
            applies: Some(900),
        };
        assert_eq!(k3_outcome(&hung, &past, 500), Some((900, K3bStep::K3a)));
        // Already past it at the K3a tick.
        let ahead = Lane {
            silent: 0..0,
            applies: Some(100),
        };
        assert_eq!(k3_outcome(&hung, &ahead, 500), Some((600, K3bStep::K3a)));
        // Stuck before the action but beating at the end of the window: K3a, not K3b.
        let beating = Lane {
            silent: 0..300,
            applies: None,
        };
        assert_eq!(
            k3_outcome(&hung, &beating, 500),
            Some((1_500, K3bStep::K3a))
        );
        // No standby page on the bus: K3a at once.
        assert_eq!(
            k3b_step(Some(Duration::from_millis(600)), BEAT_DEADLINE, None),
            K3bStep::K3a
        );
    }

    /// ADR 0079: a poison action still ends in K3b, and K3b never promotes; a standby that keeps
    /// beating through the window with the action still outstanding is K3a, and eligible (the
    /// action is in flight on the channel), so that K3a is a warm promotion.
    #[test]
    fn a_poison_action_is_still_k3b_and_a_beating_standby_at_the_window_end_promotes_warm() {
        use crate::hostbus::state::*;
        use crate::hostbus::wire::*;
        use crate::recovery::{StandbyEligibility, eligibility};
        let hung = || Lane {
            silent: 0..60_000,
            applies: None,
        };
        assert_eq!(
            k3_outcome(&hung(), &hung(), 500),
            Some((1_500, K3bStep::K3b))
        );
        for e in [
            StandbyEligibility::Exact,
            StandbyEligibility::ReadyInexact,
            StandbyEligibility::NotReady,
        ] {
            assert!(!promotable(Failure::K3b, e), "{e:?}");
        }
        assert!(!promotable(Failure::K3a, StandbyEligibility::NotReady));
        let beating = Lane {
            silent: 0..300,
            applies: None,
        };
        assert_eq!(
            k3_outcome(&hung(), &beating, 500),
            Some((1_500, K3bStep::K3a))
        );
        // The channel behind that K3a: both pages hold the graphic live, the play unanswered.
        let mut s = ChannelState::new("1", crate::time::TimeSource::with_run("r".into()));
        let reg = |inc, tok: &str| Register {
            channel: "1".into(),
            role: Role::Program,
            host_version: "t".into(),
            last_seq: None,
            inc: Some(inc),
            token: Some(tok.into()),
        };
        let a = s.new_incarnation("ta".into());
        s.register(1, true, &reg(a, "ta")).unwrap();
        s.promote(a);
        let b = s.new_incarnation("tb".into());
        s.register(2, true, &reg(b, "tb")).unwrap();
        let (d, _) = s
            .dispatch(Command::Load {
                layer: 10,
                graphic_url: "u".into(),
                data: None,
                cued: false,
            })
            .unwrap();
        let ok = |seq| {
            HostUp::Result(PageResult {
                seq,
                instance_id: d.instance_id.clone(),
                generation: d.generation,
                status_code: 200,
                status_message: None,
                current_step: None,
                payload: None,
                replay: false,
            })
        };
        s.page(1, ok(d.seq));
        s.page(2, ok(d.seq));
        s.page(2, HostUp::Synced { seq: d.seq });
        let (p, _) = s
            .dispatch(Command::Play {
                target: Target::Layer(10),
                delta: None,
                goto: None,
                skip_animation: false,
            })
            .unwrap();
        s.page(
            2,
            HostUp::Beat {
                n: 1,
                raf_count: 0,
                lag_ms: 0.,
                last_applied_seq: d.seq,
                accepted_seq: Some(p.seq),
                outstanding: Some(vec![p.seq]),
            },
        );
        let now = Instant::now();
        let page = s.pages().into_iter().find(|x| x.conn_id == 2).unwrap();
        let e = eligibility(Some(&page), p.seq, true, &s.instances(), &s.in_flight(now));
        assert_eq!(e, StandbyEligibility::Exact);
        assert!(
            promotable(Failure::K3a, e),
            "K3a onto the beating standby is warm"
        );
        // The same standby silent on the action (a poison): never eligible.
        let mut stale = page.clone();
        stale.beat_age_ms = 600;
        assert_eq!(
            eligibility(Some(&stale), p.seq, true, &s.instances(), &s.in_flight(now)),
            StandbyEligibility::NotReady
        );
    }

    #[test]
    fn a_load_dispatched_mid_watch_clears_the_watch_against_the_2_s_line_without_a_beat() {
        // The active has been silent 900 ms when a `load` moves its deadline to 2 s: it is
        // within the deadline again although no beat arrived, so the watch closes as Cleared
        // (the log names the silence and the line). The next tick judges it against 2 s.
        let silent = Duration::from_millis(900);
        let stuck = Some(Standby {
            before: true,
            stale: true,
        });
        let stalled = silent > BEAT_DEADLINE_LOADING;
        assert_eq!(
            k3b_step(stalled.then_some(silent), BEAT_DEADLINE_LOADING, stuck),
            K3bStep::Cleared
        );
        assert_eq!(k3b_step(Some(silent), BEAT_DEADLINE, stuck), K3bStep::Wait);
    }
}
