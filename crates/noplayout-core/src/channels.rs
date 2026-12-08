//! Serialized channel lifecycle (M4-C0, ADR 0119).

use crate::channelspec::{ChannelSpec, DEFAULT_LAYERS};
use noplayout_proto::{MonitorConfig, NdiConfig, NdiLayout, OutputConfig};

/// Every environment input read by `specs_from_env` and its delegated parsers.
/// Keep this list exact: the test records the actual parser reads.
pub const HARNESS_ENV_NAMES: &[&str] = &[
    "NOPLAYOUT_CHANNELS",
    crate::program::ENV_RATE,
    crate::program::ENV_SIZE,
    crate::outputs::ENV_NDI,
    crate::outputs::ENV_NDI_NAME,
    crate::outputs::ENV_NDI_LAYOUT,
    crate::outputs::ENV_NDI_FILL,
];

pub fn harness_mode() -> bool {
    harness_with_env(|key| std::env::var_os(key).is_some())
}
fn harness_with_env(is_set: impl Fn(&str) -> bool) -> bool {
    HARNESS_ENV_NAMES.iter().any(|key| is_set(key))
}

/// The unchanged M2 environment startup parser, used only for harness launches.
pub fn specs_from_env() -> Result<Vec<ChannelSpec>, crate::program::FormatEnvError> {
    specs_with_env(|k| std::env::var(k).ok())
}

fn specs_with_env(
    env: impl Fn(&str) -> Option<String>,
) -> Result<Vec<ChannelSpec>, crate::program::FormatEnvError> {
    let count = match env("NOPLAYOUT_CHANNELS") {
        None => 1,
        Some(v) => match v.parse::<usize>() {
            Ok(n @ 1..=4) => n,
            _ => {
                tracing::warn!("ignoring a bad NOPLAYOUT_CHANNELS={v}; using 1");
                1
            }
        },
    };
    let format = crate::program::format_from_vars(
        env(crate::program::ENV_RATE),
        env(crate::program::ENV_SIZE),
    )?;
    Ok((1..=count)
        .map(|n| ChannelSpec {
            id: n.to_string(),
            name: if n == 1 {
                "Main".into()
            } else {
                format!("Channel {n}")
            },
            format,
            layers: DEFAULT_LAYERS,
            output: if n == 1 {
                crate::outputs::output_config("1", &env)
            } else {
                OutputConfig {
                    ndi: Some(NdiConfig {
                        name: format!("NOPLAYOUT Channel {n}"),
                        layout: NdiLayout::FillAlpha,
                        fill_type: NdiLayout::FillAlpha.default_fill_type(),
                    }),
                    monitor: MonitorConfig::default(),
                }
            },
        })
        .collect())
}

use crate::children::{self, Kind, Launch};
use crate::health::HealthState;
use crate::hostbus::{
    HostBus,
    state::{Command, Target},
};
use crate::monitor::Hub;
use crate::supervisor::{self, Supervisor};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use tokio::sync::{mpsc, oneshot};

type OpResult = Result<(), ChannelOpError>;
type Reply<T> = oneshot::Sender<Result<T, ChannelOpError>>;

/// Why a channel operation did not happen; round 2's API maps it to a status (R3-7):
/// `NotRunning` → 404, `Conflict`/`NeedsRestart` → 409, `Invalid` → 422, `Stopped` → 503.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelOpErrorKind {
    /// No running channel has that id.
    NotRunning,
    /// The spec failed validation (slot, layers, format, names).
    Invalid,
    /// The running set refuses it: the channel exists, the bus slot is taken, or it is the
    /// last channel.
    Conflict,
    /// The change is a restart, not an output reconfiguration.
    NeedsRestart,
    /// A process, bus or output step failed.
    Failed,
    /// The channel manager actor is gone.
    Stopped,
}

/// A resource and operation named in plain words (UI.md §4.1), with a typed kind.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ChannelOpError {
    pub kind: ChannelOpErrorKind,
    pub message: String,
}
impl ChannelOpError {
    fn new(
        kind: ChannelOpErrorKind,
        resource: &str,
        operation: &str,
        reason: impl std::fmt::Display,
    ) -> Self {
        // A refusal is not a failure: validation and state refusals log below error (R3-10).
        match kind {
            ChannelOpErrorKind::Invalid
            | ChannelOpErrorKind::Conflict
            | ChannelOpErrorKind::NeedsRestart => {
                tracing::info!(resource, operation, %reason, "channel operation refused")
            }
            ChannelOpErrorKind::NotRunning => {
                tracing::warn!(resource, operation, %reason, "channel operation refused")
            }
            ChannelOpErrorKind::Failed | ChannelOpErrorKind::Stopped => {
                tracing::error!(resource, operation, %reason, "channel operation failed")
            }
        }
        Self {
            kind,
            message: format!("{resource}, {operation}: {reason}"),
        }
    }
    fn stopped() -> Self {
        Self::new(
            ChannelOpErrorKind::Stopped,
            "Channels",
            "applying settings",
            "the channel manager stopped",
        )
    }
}

/// How an error names a channel that has no running spec: its display name is unknown (R3-5).
fn slot_name(id: &str) -> String {
    format!("Channel {id}")
}

mod settings_ops;
pub use settings_ops::ManagerChannelOps;

/// Engine-wide services, shared by otherwise independent per-channel supervisors.
#[derive(Clone)]
pub struct Context {
    pub bus: HostBus,
    pub health: HealthState,
    pub monitor: Hub,
    pub data: PathBuf,
    pub run: String,
    pub port: u16,
    pub rings: noplayout_frames::shm::Registry,
    pub mode: noplayout_proto::DriveMode,
    pub output_exe: PathBuf,
    pub renderer_exe: PathBuf,
}

enum Msg {
    Add(ChannelSpec, Reply<()>),
    Remove(String, Reply<()>),
    Release(String),
    Reconfigure(ChannelSpec, Reply<()>),
    Restart(ChannelSpec, Reply<()>),
    Count(String, Reply<usize>),
    Specs(Reply<Vec<ChannelSpec>>),
    Shutdown(Reply<()>),
}

/// Channel id → (display name, the running supervisor task's command sender). Written by the
/// actor whenever a supervisor starts or stops; read by the direct paths (R3-6, ADR 0119 §1).
type Senders = std::sync::Arc<std::sync::RwLock<BTreeMap<String, (String, mpsc::Sender<RunCmd>)>>>;

/// One actor serializes settings steps across all channels. Supervisor tasks keep detecting
/// and recovering failures while another channel is starting/stopping/configuring. Faults,
/// superseded-incarnation kills and output messages go straight to the supervisor task.
#[derive(Clone)]
pub struct ChannelManager {
    tx: mpsc::Sender<Msg>,
    held: std::sync::Arc<std::sync::Mutex<BTreeSet<String>>>,
    counts: tokio::sync::watch::Receiver<BTreeMap<String, usize>>,
    senders: Senders,
    preview: crate::preview_policy::Policy,
}
impl ChannelManager {
    pub fn start(context: Context) -> Self {
        Self::start_with_preview(context, crate::preview_policy::Policy::default())
    }
    pub fn start_with_preview(context: Context, preview: crate::preview_policy::Policy) -> Self {
        let counts = context.bus.onair_watch();
        let held = std::sync::Arc::new(std::sync::Mutex::new(BTreeSet::new()));
        let senders = Senders::default();
        let (tx, rx) = mpsc::channel(32);
        tokio::spawn(
            Manager {
                held: held.clone(),
                senders: senders.clone(),
                context,
                preview: preview.clone(),
                running: BTreeMap::new(),
                owned: BTreeSet::new(),
            }
            .run(rx),
        );
        Self {
            tx,
            counts,
            held,
            senders,
            preview,
        }
    }
    pub fn set_preview_monitors(&self, value: Option<bool>) {
        self.preview.set(value);
    }
    pub fn preview_policy(&self) -> crate::preview_policy::PreviewPolicy {
        self.preview.current()
    }
    /// The running supervisor of `id`, if any; bypasses the lifecycle actor.
    fn supervisor(&self, id: &str) -> Option<(String, mpsc::Sender<RunCmd>)> {
        self.senders
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .get(id)
            .cloned()
    }
    fn not_running(id: &str, operation: &str) -> ChannelOpError {
        ChannelOpError::new(
            ChannelOpErrorKind::NotRunning,
            &slot_name(id),
            operation,
            "the channel is not running",
        )
    }
    async fn ask<T>(&self, f: impl FnOnce(Reply<T>) -> Msg) -> Result<T, ChannelOpError> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(f(tx))
            .await
            .map_err(|_| ChannelOpError::stopped())?;
        rx.await.map_err(|_| ChannelOpError::stopped())?
    }
    pub async fn add(&self, spec: ChannelSpec) -> OpResult {
        self.ask(|r| Msg::Add(spec, r)).await
    }
    pub async fn remove(&self, id: &str) -> OpResult {
        self.ask(|r| Msg::Remove(id.into(), r)).await
    }
    pub async fn reconfigure_output(&self, spec: ChannelSpec) -> OpResult {
        self.ask(|r| Msg::Reconfigure(spec, r)).await
    }
    pub async fn restart(&self, spec: ChannelSpec) -> OpResult {
        self.ask(|r| Msg::Restart(spec, r)).await
    }
    pub async fn onair_count(&self, id: &str) -> Result<usize, ChannelOpError> {
        self.ask(|r| Msg::Count(id.into(), r)).await
    }
    pub fn onair_watch(&self) -> tokio::sync::watch::Receiver<BTreeMap<String, usize>> {
        self.counts.clone()
    }
    pub fn is_held(&self, id: &str) -> bool {
        self.held.lock().expect("channel holds").contains(id)
    }
    /// A supervisor runs for `id` (the playout engine's "channel running" test, M4-D1).
    pub fn is_running(&self, id: &str) -> bool {
        self.senders
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .contains_key(id)
    }
    fn hold(&self, id: &str) {
        self.held.lock().expect("channel holds").insert(id.into());
    }
    fn release(&self, id: &str) {
        if !self.held.lock().expect("channel holds").remove(id) {
            return;
        }
        // Synchronous trait, asynchronous destruction. Keep the bounded control queue;
        // a saturated mailbox defers cleanup rather than dropping the release.
        if let Err(mpsc::error::TrySendError::Full(msg)) = self.tx.try_send(Msg::Release(id.into()))
        {
            let tx = self.tx.clone();
            tokio::spawn(async move {
                let _ = tx.send(msg).await;
            });
        }
    }
    pub async fn specs(&self) -> Result<Vec<ChannelSpec>, ChannelOpError> {
        self.ask(Msg::Specs).await
    }
    /// Forward one control message to the channel's output (M2: `NdiCheckAgain`), straight to
    /// its supervisor; the reply is the supervisor's, not a lifecycle step's.
    pub async fn send_output(&self, id: &str, msg: noplayout_proto::Down) -> OpResult {
        const OPERATION: &str = "contacting the output";
        let Some((name, tx)) = self.supervisor(id) else {
            return Err(Self::not_running(id, OPERATION));
        };
        let (reply, rx) = oneshot::channel();
        tx.send(RunCmd::Output(msg, reply))
            .await
            .map_err(|_| Self::not_running(id, OPERATION))?;
        rx.await
            .map_err(|_| Self::not_running(id, OPERATION))?
            .map_err(|e| ChannelOpError::new(ChannelOpErrorKind::Failed, &name, OPERATION, e))
    }
    /// Hand a dev-control fault to its channel's supervisor and return at once.
    pub async fn fault(&self, f: crate::ctl::Fault) -> OpResult {
        use crate::ctl::Fault;
        let id = match &f {
            Fault::KillRenderer { channel }
            | Fault::KillOutput { channel }
            | Fault::Hang { channel, .. }
            | Fault::HangUi { channel, .. } => channel.clone(),
        };
        let Some((_, tx)) = self.supervisor(&id) else {
            return Err(Self::not_running(&id, "injecting a fault"));
        };
        tx.send(RunCmd::Fault(f))
            .await
            .map_err(|_| Self::not_running(&id, "injecting a fault"))
    }
    /// A superseded incarnation tried to register (§2.14): have its supervisor kill it. A
    /// channel that is not running has no renderer to kill.
    pub async fn kill_incarnation(&self, id: &str, inc: u64) -> OpResult {
        let Some((_, tx)) = self.supervisor(id) else {
            tracing::debug!(channel = %id, inc, "superseded incarnation of a channel that is not running");
            return Ok(());
        };
        tx.send(RunCmd::Kill(inc))
            .await
            .map_err(|_| Self::not_running(id, "killing a superseded renderer"))
    }
    pub async fn shutdown(&self) -> OpResult {
        self.ask(Msg::Shutdown).await
    }
}
enum RunCmd {
    Reconfigure(
        OutputConfig,
        oneshot::Sender<Result<(), supervisor::ConfigurationError>>,
    ),
    Output(noplayout_proto::Down, oneshot::Sender<Result<(), String>>),
    Fault(crate::ctl::Fault),
    Kill(u64),
    Stop,
}
struct Running {
    spec: ChannelSpec,
    tx: mpsc::Sender<RunCmd>,
    task: tokio::task::JoinHandle<()>,
}
impl Running {
    async fn stop(self) {
        let _ = self.tx.send(RunCmd::Stop).await;
        if let Err(e) = self.task.await {
            tracing::error!("channel supervisor stopped: {e}");
        }
    }
    async fn configure(&self, config: OutputConfig) -> Result<(), supervisor::ConfigurationError> {
        let stopped = || supervisor::ConfigurationError {
            message: "the supervisor stopped".into(),
            restored: false,
        };
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(RunCmd::Reconfigure(config, tx))
            .await
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }
}
async fn run_supervisor(mut sup: Supervisor, mut rx: mpsc::Receiver<RunCmd>) {
    loop {
        tokio::select! {
            cmd = rx.recv() => match cmd {
                Some(RunCmd::Reconfigure(c,r)) => { let _ = r.send(sup.reconfigure_output(c).await); }
                Some(RunCmd::Output(m,r)) => { let _ = r.send(sup.send_output(m).await); }
                Some(RunCmd::Fault(f)) => sup.fault(f).await,
                Some(RunCmd::Kill(inc)) => sup.kill_incarnation(inc).await,
                Some(RunCmd::Stop) | None => break,
            },
            w = sup.wait() => sup.handle(w).await,
        }
    }
    sup.shutdown().await;
}
struct Manager {
    context: Context,
    preview: crate::preview_policy::Policy,
    held: std::sync::Arc<std::sync::Mutex<BTreeSet<String>>>,
    senders: Senders,
    running: BTreeMap<String, Running>,
    // Includes bus actors retained after failed settings undo, even with no running process.
    owned: BTreeSet<String>,
}
impl Manager {
    /// Publish the running supervisors for the direct paths; call after every change to
    /// `running` (at most four entries).
    fn track(&self) {
        *self.senders.write().unwrap_or_else(|p| p.into_inner()) = self
            .running
            .iter()
            .map(|(id, r)| (id.clone(), (r.spec.name.clone(), r.tx.clone())))
            .collect();
    }
    async fn run(mut self, mut rx: mpsc::Receiver<Msg>) {
        while let Some(msg) = rx.recv().await {
            match msg {
                Msg::Add(s, r) => {
                    let _ = r.send(self.add(s).await);
                }
                Msg::Remove(id, r) => {
                    let _ = r.send(self.remove(&id).await);
                }
                Msg::Release(id) => {
                    let held = self.held.lock().expect("channel holds").contains(&id);
                    if !held && !self.running.contains_key(&id) && self.owned.remove(&id) {
                        // The held removal skipped its dispose so an undo could replay the
                        // graphics; this commit is where they leave the on-air journal (R3-2).
                        if let Err(e) = self.dispose_all(&id, &slot_name(&id)).await {
                            tracing::error!(channel = %id, error = %e, "graphics of a removed channel were not disposed");
                        }
                        self.context.bus.remove_channel(&id).await;
                    }
                }
                Msg::Reconfigure(s, r) => {
                    let _ = r.send(self.reconfigure(s).await);
                }
                Msg::Restart(s, r) => {
                    let _ = r.send(self.restart(s).await);
                }
                Msg::Count(id, r) => {
                    let result = match self
                        .running
                        .get(&id)
                        .and_then(|run| self.context.bus.channel(&id).map(|ch| (ch, run)))
                    {
                        Some((ch, run)) => ch
                            .inspect()
                            .await
                            .map(|v| v.instances.iter().filter(|i| !i.cued).count())
                            .map_err(|e| {
                                ChannelOpError::new(
                                    ChannelOpErrorKind::Failed,
                                    &run.spec.name,
                                    "counting graphics",
                                    e,
                                )
                            }),
                        None => Err(ChannelOpError::new(
                            ChannelOpErrorKind::NotRunning,
                            &slot_name(&id),
                            "counting graphics",
                            "the channel is not running",
                        )),
                    };
                    let _ = r.send(result);
                }
                Msg::Specs(r) => {
                    let _ = r.send(Ok(self.running.values().map(|r| r.spec.clone()).collect()));
                }
                Msg::Shutdown(r) => {
                    self.stop_all().await;
                    let _ = r.send(Ok(()));
                    return;
                }
            }
        }
        self.stop_all().await;
    }
    fn get(&self, id: &str) -> Result<&Running, ChannelOpError> {
        self.running.get(id).ok_or_else(|| {
            ChannelOpError::new(
                ChannelOpErrorKind::NotRunning,
                &slot_name(id),
                "applying settings",
                "the channel is not running",
            )
        })
    }
    fn validate(&self, s: &ChannelSpec) -> OpResult {
        let reason = if !crate::channelspec::CHANNEL_IDS.contains(&s.id.as_str()) {
            Some("choose a channel slot from 1 to 4")
        } else if !(1..=crate::channelspec::MAX_LAYERS).contains(&s.layers) {
            Some("choose between 1 and 998 layers")
        } else if !(1..=3840).contains(&s.format.width)
            || !(1..=2160).contains(&s.format.height)
            || s.format.rate_den == 0
            || s.format.rate_num < s.format.rate_den
            || u64::from(s.format.rate_num) > 240 * u64::from(s.format.rate_den)
        {
            Some("choose a valid video format")
        } else if s.name.trim().is_empty() {
            Some("enter a channel name")
        } else if self
            .running
            .values()
            .any(|r| r.spec.id != s.id && r.spec.name.to_lowercase() == s.name.to_lowercase())
        {
            Some("another channel already uses that name")
        } else if s
            .output
            .ndi
            .as_ref()
            .is_some_and(|n| n.name.trim().is_empty() || n.name.contains('\0'))
        {
            Some("enter a valid NDI source name")
        } else {
            None
        };
        reason.map_or(Ok(()), |why| {
            Err(ChannelOpError::new(
                ChannelOpErrorKind::Invalid,
                &s.name,
                "checking settings",
                why,
            ))
        })
    }
    async fn launch(&self, spec: ChannelSpec) -> Result<Running, ChannelOpError> {
        let c = &self.context;
        // Registration belongs to add; restarts reuse the owned actor and its journal.
        // ADR 0141: future and retained loads use this page's format, including rollback.
        // The bus acknowledges the change and journals it before any child can register.
        if let Some(ch) = c.bus.channel(&spec.id) {
            ch.set_format(spec.format).await.map_err(|e| {
                ChannelOpError::new(
                    ChannelOpErrorKind::Failed,
                    &spec.name,
                    "setting the channel format",
                    e,
                )
            })?;
        }
        let mut outputs =
            crate::outputs::ChannelOutputs::new(&spec.id, spec.format, spec.output.clone());
        outputs.set_name(&spec.name);
        c.health.add_channel(outputs);
        let tap = c.monitor.listen(&spec.id).map_err(|e| {
            tracing::error!(channel = %spec.id, error = %e, "cannot start the program monitor");
            ChannelOpError::new(
                ChannelOpErrorKind::Failed,
                &spec.name,
                "starting the program monitor",
                children::plain_io_reason(e.kind()),
            )
        })?;
        tracing::info!(
            channel = %spec.id,
            width = spec.format.width,
            height = spec.format.height,
            rate = format!("{}/{}", spec.format.rate_num, spec.format.rate_den),
            "channel format"
        );
        // The spec owns both output format variables, including on every cloned respawn.
        // Keep the rate argv explicit too (the existing C0 launch contract).
        let args = vec![
            "--channel".into(),
            spec.id.clone().into(),
            "--rate".into(),
            format!("{}/{}", spec.format.rate_num, spec.format.rate_den).into(),
        ];
        let output_spec = Launch {
            kind: Kind::Output,
            exe: c.output_exe.clone(),
            args,
            output_format: Some(spec.format),
            env_remove: vec![],
            monitor: Some(tap.clone()),
        };
        let health = c.health.channel_scope(&spec.id);
        let output = children::launch(output_spec.clone(), health.output())
            .await
            .map_err(|e| {
                ChannelOpError::new(
                    ChannelOpErrorKind::Failed,
                    &spec.name,
                    "starting the output process",
                    e.plain_reason(),
                )
            })?;
        let noplayout_proto::Hello::Output(h) = &output.hello else {
            let _ = output.shutdown().await;
            return Err(ChannelOpError::new(
                ChannelOpErrorKind::Failed,
                &spec.name,
                "starting the output process",
                "the wrong process connected",
            ));
        };
        let epoch_mono_ns = h.epoch.mono_ns;
        if let Some(ch) = c.bus.channel(&spec.id) {
            ch.set_slot_clock(Some(crate::time::SlotClock {
                epoch_mono_ns,
                rate: noplayout_frames::clock::Rate {
                    num: spec.format.rate_num,
                    den: spec.format.rate_den,
                },
            }))
            .await;
        }
        let mut sup = Supervisor::new(
            supervisor::Env {
                channel: spec.id.clone(),
                run: c.run.clone(),
                port: c.port,
                data: c.data.clone(),
                format: spec.format,
                mode: c.mode,
                epoch_mono_ns,
                bus: c.bus.clone(),
                rings: c.rings.clone(),
                output: Some(output_spec),
                output_config: spec.output.clone(),
                renderer_exe: c.renderer_exe.clone(),
                // ADR 0124: the renderers share the channel's monitor socket for the preview
                // source, and the supervisor sets the preview state on the relay.
                monitor: Some(tap),
                hub: Some(c.monitor.clone()),
                preview: self.preview.subscribe(),
            },
            health,
            Some(output),
        );
        if let Err(e) = sup.start_checked().await {
            tracing::error!(channel = %spec.id, error = %e, "cannot start the program renderer");
            sup.shutdown().await;
            return Err(ChannelOpError::new(
                ChannelOpErrorKind::Failed,
                &spec.name,
                "starting the program renderer",
                e.plain_reason(),
            ));
        }
        let (tx, rx) = mpsc::channel(16);
        let task = tokio::spawn(run_supervisor(sup, rx));
        if let Some(ch) = c.bus.channel(&spec.id) {
            let _ = ch.track_onair().await;
        }
        Ok(Running { spec, tx, task })
    }
    /// Journal a `Dispose` for every instance of the channel (a cut; `Command::Dispose` is
    /// recorded at dispatch, no page needed). Used by an unheld remove and by the release
    /// that commits a held one.
    async fn dispose_all(&self, id: &str, name: &str) -> OpResult {
        let Some(ch) = self.context.bus.channel(id) else {
            return Ok(());
        };
        let failed = |e: crate::hostbus::BusError| {
            ChannelOpError::new(ChannelOpErrorKind::Failed, name, "clearing graphics", e)
        };
        let view = ch.inspect().await.map_err(failed)?;
        for i in view.instances {
            ch.command(Command::Dispose {
                target: if i.cued {
                    Target::Cued
                } else {
                    Target::Layer(i.layer)
                },
            })
            .await
            .map_err(failed)?;
        }
        Ok(())
    }
    fn clean_outputs(&self, id: &str) {
        self.context.bus.track_onair(id, None);
        self.context.monitor.remove_channel(id);
        self.context.health.remove_channel(id);
    }
    async fn add(&mut self, s: ChannelSpec) -> OpResult {
        self.validate(&s)?;
        if self.running.contains_key(&s.id) {
            return Err(ChannelOpError::new(
                ChannelOpErrorKind::Conflict,
                &s.name,
                "adding the channel",
                "the channel already exists",
            ));
        }
        let id = s.id.clone();
        let retained = self.owned.contains(&id);
        if !retained {
            if !self.context.bus.add_channel_with_format(&id, s.format) {
                return Err(ChannelOpError::new(
                    ChannelOpErrorKind::Conflict,
                    &s.name,
                    "adding the channel",
                    "the channel bus is already in use",
                ));
            }
            self.owned.insert(id.clone());
        }
        match self.launch(s).await {
            Ok(r) => {
                self.running.insert(id, r);
                self.track();
                Ok(())
            }
            Err(e) => {
                self.clean_outputs(&id);
                if retained {
                    // A failed retry must not discard graphics preserved by failed undo.
                    if let Some(ch) = self.context.bus.channel(&id) {
                        ch.set_slot_clock(None).await;
                    }
                } else {
                    self.context.bus.remove_channel(&id).await;
                    self.owned.remove(&id);
                }
                Err(e)
            }
        }
    }
    async fn remove(&mut self, id: &str) -> OpResult {
        let name = self.get(id)?.spec.name.clone();
        let held = self.held.lock().expect("channel holds").contains(id);
        // The last channel stays, except for a settings transaction undoing its own first add
        // (held; ADR 0119 §3): startup then falls back to last-good/defaults.
        if self.running.len() == 1 && !held {
            return Err(ChannelOpError::new(
                ChannelOpErrorKind::Conflict,
                &name,
                "removing the channel",
                "the last channel cannot be removed",
            ));
        }
        if !held {
            self.dispose_all(id, &name).await?;
        }
        if let Some(r) = self.running.remove(id) {
            self.track();
            r.stop().await;
        }
        self.context.bus.track_onair(id, None);
        if held {
            if let Some(ch) = self.context.bus.channel(id) {
                ch.set_slot_clock(None).await;
            }
        } else {
            self.context.bus.remove_channel(id).await;
            self.owned.remove(id);
        }
        self.clean_outputs(id);
        Ok(())
    }
    async fn reconfigure(&mut self, s: ChannelSpec) -> OpResult {
        self.validate(&s)?;
        let r = self.get(&s.id)?;
        if r.spec.change_to(&s) == crate::channelspec::ChannelChange::Restart {
            return Err(ChannelOpError::new(
                ChannelOpErrorKind::NeedsRestart,
                &s.name,
                "changing the output",
                "this change needs a channel restart",
            ));
        }
        if let Err(e) = r.configure(s.output.clone()).await {
            if !e.restored {
                if let Some(r) = self.running.remove(&s.id) {
                    self.track();
                    r.stop().await;
                }
                self.clean_outputs(&s.id);
                if let Some(ch) = self.context.bus.channel(&s.id) {
                    ch.set_slot_clock(None).await;
                }
            }
            return Err(ChannelOpError::new(
                ChannelOpErrorKind::Failed,
                &s.name,
                "starting the NDI sender",
                e,
            ));
        }
        self.context
            .health
            .configure_channel(&s.id, &s.name, s.output.clone());
        let running = self.running.get_mut(&s.id).expect("serialized channel");
        running.spec = s;
        self.track();
        Ok(())
    }
    async fn restart(&mut self, s: ChannelSpec) -> OpResult {
        self.validate(&s)?;
        let old = self.get(&s.id)?.spec.clone();
        if let Some(r) = self.running.remove(&s.id) {
            self.track();
            r.stop().await;
        }
        self.clean_outputs(&s.id);
        match self.launch(s).await {
            Ok(r) => {
                self.running.insert(r.spec.id.clone(), r);
                self.track();
                Ok(())
            }
            Err(e) => {
                self.clean_outputs(&old.id);
                match self.launch(old.clone()).await {
                    Ok(r) => {
                        self.running.insert(old.id, r);
                        self.track();
                        Err(e)
                    }
                    Err(undo) => {
                        self.clean_outputs(&old.id);
                        if let Some(ch) = self.context.bus.channel(&old.id) {
                            ch.set_slot_clock(None).await;
                        }
                        Err(ChannelOpError::new(
                            ChannelOpErrorKind::Failed,
                            &old.name,
                            "restarting the channel",
                            format!("{e}; the previous channel could not be restored: {undo}"),
                        ))
                    }
                }
            }
        }
    }
    async fn stop_all(&mut self) {
        let running = std::mem::take(&mut self.running);
        self.track();
        for (_, r) in running {
            r.stop().await;
        }
        for id in std::mem::take(&mut self.owned) {
            self.context.bus.remove_channel(&id).await;
            self.clean_outputs(&id);
        }
    }
}

#[cfg(all(test, unix))]
#[path = "channels_tests.rs"]
mod process_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outputs::*;
    use noplayout_proto::{FillType, Format, MonitorConfig, NdiLayout};

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| {
            pairs
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        }
    }

    #[test]
    fn harness_detection_and_parser_reads_share_one_complete_name_list() {
        assert!(!harness_with_env(|_| false));
        for key in HARNESS_ENV_NAMES {
            assert!(harness_with_env(|read| read == *key), "{key}");
        }
        assert!(!harness_with_env(|key| key == "NOPLAYOUT_UI_TOKEN"));
        let reads = std::cell::RefCell::new(BTreeSet::new());
        specs_with_env(|key| {
            reads.borrow_mut().insert(key.to_owned());
            None
        })
        .unwrap();
        assert_eq!(
            *reads.borrow(),
            HARNESS_ENV_NAMES.iter().map(|k| k.to_string()).collect()
        );
    }

    #[test]
    fn size_only_selects_harness_with_uhd_spec() {
        assert!(harness_with_env(|key| key == crate::program::ENV_SIZE));
        let specs = specs_with_env(env(&[(crate::program::ENV_SIZE, "3840x2160")])).unwrap();
        assert_eq!(specs[0].format, Format::UHD2160P5994);
    }

    #[test]
    fn timing_policy_knobs_do_not_select_harness() {
        let policy = env(&[
            ("NOPLAYOUT_RT_POLICY", "qos"),
            ("NOPLAYOUT_CEF_PIN_FRAMES", "0"),
        ]);
        assert!(!harness_with_env(|key| policy(key).is_some()));
        assert_eq!(
            specs_with_env(policy).unwrap()[0].format,
            Format::HD1080P5994
        );
    }

    #[test]
    fn harness_specs_refuse_bad_size_with_main_message() {
        let err = specs_with_env(env(&[(crate::program::ENV_SIZE, "bad")])).unwrap_err();
        assert_eq!(
            err.to_string(),
            "refusing to start: NOPLAYOUT_SIZE=\"bad\" is not a supported size: use 1920x1080 or 3840x2160"
        );
    }

    #[test]
    fn specs_default_is_m2_and_counts_are_bounded() {
        let specs = specs_with_env(env(&[])).unwrap();
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].id, "1");
        assert_eq!(specs[0].name, "Main");
        assert_eq!(specs[0].format, Format::HD1080P5994);
        assert_eq!(specs[0].layers, DEFAULT_LAYERS);
        assert_eq!(specs[0].output, output_config("1", |_| None));
        for value in ["1", "2", "3", "4"] {
            let specs = specs_with_env(env(&[("NOPLAYOUT_CHANNELS", value)])).unwrap();
            assert_eq!(specs.len(), value.parse::<usize>().unwrap());
            for (i, s) in specs.iter().enumerate().skip(1) {
                assert_eq!(s.id, (i + 1).to_string());
                assert_eq!(s.name, format!("Channel {}", i + 1));
                let ndi = s.output.ndi.as_ref().unwrap();
                assert_eq!(ndi.name, format!("NOPLAYOUT Channel {}", i + 1));
                assert_eq!(
                    (ndi.layout, ndi.fill_type),
                    (NdiLayout::FillAlpha, FillType::Unshaped)
                );
            }
        }
        for value in ["", "0", "5", "-1", "junk", " 2 "] {
            assert_eq!(
                specs_with_env(env(&[("NOPLAYOUT_CHANNELS", value)]))
                    .unwrap()
                    .len(),
                1
            );
        }
    }

    #[test]
    fn specs_preserve_every_m2_env_override_only_for_channel_one() {
        let pairs = [
            ("NOPLAYOUT_CHANNELS", "2"),
            (ENV_NDI_NAME, " Studio A "),
            (ENV_NDI_LAYOUT, "fill-key"),
            (ENV_NDI_FILL, "unshaped"),
            ("NOPLAYOUT_RATE", "50"),
        ];
        let specs = specs_with_env(env(&pairs)).unwrap();
        assert_eq!(specs[0].output, output_config("1", env(&pairs)));
        assert_eq!(
            (specs[0].format.rate_num, specs[0].format.rate_den),
            (50, 1)
        );
        assert_eq!(specs[1].format, specs[0].format);
        assert_eq!(specs[0].output.monitor, MonitorConfig::default());
        for pairs in [
            vec![(ENV_NDI, "0")],
            vec![(ENV_NDI_LAYOUT, "fill_key")],
            vec![(ENV_NDI_LAYOUT, "fillkey")],
            vec![(ENV_NDI_LAYOUT, "fill_alpha")],
            vec![(ENV_NDI_LAYOUT, "fillalpha")],
            vec![(ENV_NDI_FILL, "shaped")],
            vec![(ENV_NDI_NAME, " ")],
            vec![(ENV_NDI_LAYOUT, "junk"), (ENV_NDI_FILL, "junk")],
        ] {
            assert_eq!(
                specs_with_env(env(&pairs)).unwrap()[0].output,
                output_config("1", env(&pairs))
            );
        }
        for (value, n, d) in [
            ("30000/1001", 30000, 1001),
            ("25", 25, 1),
            ("0", 60000, 1001),
            ("50/0", 60000, 1001),
            ("junk", 60000, 1001),
            (" 50", 50, 1), // Main's shared parser trims the rate (ADR 0138).
        ] {
            let s = specs_with_env(env(&[("NOPLAYOUT_RATE", value)])).unwrap();
            assert_eq!((s[0].format.rate_num, s[0].format.rate_den), (n, d));
        }
        let s = specs_with_env(env(&[("NOPLAYOUT_CHANNELS", "2"), (ENV_NDI, "0")])).unwrap();
        assert!(s[0].output.ndi.is_none());
        assert!(s[1].output.ndi.is_some());
    }
}
