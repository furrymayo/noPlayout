use super::fs::{SettingsFs, atomic_write, optional_read};
use super::{RunningResources, Settings, SettingsResources, Step};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tokio::sync::{broadcast, mpsc, oneshot};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoadedFrom {
    Settings,
    LastGood,
    #[default]
    Defaults,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rejected {
    pub file: String,
    pub reason: String,
    pub at: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Migrated {
    pub from_version: u64,
    pub backup_file: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Degraded {
    /// The affected channel slot; null for listener/RossTalk/storage resources (D16).
    #[serde(default)]
    #[schema(required = true, nullable = true)]
    pub channel_id: Option<String>,
    pub step: String,
    pub error: String,
    pub undo_error: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WarningKind {
    DirFsync,
    LastGood,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Warning {
    pub kind: WarningKind,
    pub message: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsStatus {
    /// The document's channels/server are saved, but environment resources own this run.
    #[serde(default)]
    pub harness_mode: bool,
    pub loaded_from: LoadedFrom,
    pub rejected: Vec<Rejected>,
    pub migrated: Option<Migrated>,
    pub newer_version_held: bool,
    pub degraded: Vec<Degraded>,
    pub warnings: Vec<Warning>,
    /// UI.md §4.1 row 8 "Running now: Main as saved · Video Board with no NDI output · Remote
    /// control as saved": one row per saved resource (and per running one the document no
    /// longer has), from the actual running set (GAP-E9).
    #[serde(default)]
    pub running_now: Vec<RunningNow>,
}
/// One "Running now" row (GAP-E9, ADR 0137 §5). `note` is `None` when `as_saved`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningNow {
    /// The channel's name, "Remote control" or "RossTalk".
    pub resource: String,
    pub as_saved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}
/// The §4.1 row a settings 503 belongs to, so the UI picks it by field, never by text
/// (GAP-E9): `stepFailed` (row 1), `pendingWriteFailed` (row 2), `saveFailedUndone` (row 3),
/// `degraded` (row 8); `saveNotConfirmed` refuses a new apply while the last one's directory
/// sync is still unconfirmed (row 4's warning, retried in the background).
pub mod outcome {
    pub const STEP_FAILED: &str = "stepFailed";
    pub const PENDING_WRITE_FAILED: &str = "pendingWriteFailed";
    pub const SAVE_FAILED_UNDONE: &str = "saveFailedUndone";
    pub const DEGRADED: &str = "degraded";
    pub const SAVE_NOT_CONFIRMED: &str = "saveNotConfirmed";
}
/// "Running now" notes (UI.md §4.1 row 8 gives "as saved" and "with no NDI output").
pub mod running_wording {
    pub const REMOTE_CONTROL: &str = "Remote control";
    pub const ROSSTALK: &str = "RossTalk";
    pub const NO_NDI_OUTPUT: &str = "with no NDI output";
    pub const NOT_RUNNING: &str = "not running"; // WORDING: Usopp to confirm
    pub const PREVIOUS_SETTINGS: &str = "with the previous settings"; // WORDING: Usopp to confirm
    /// `{p}` is the port.
    pub const ON_PORT: &str = "on port {p}"; // WORDING: Usopp to confirm
    pub const NOT_SAVED: &str = "not in the saved settings"; // WORDING: Usopp to confirm
    pub const HARNESS: &str = "set by the test harness for this run"; // WORDING: Usopp to confirm
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SettingsSnapshot {
    pub document: Settings,
    pub rev: u64,
    pub status: SettingsStatus,
}
#[derive(Clone, Debug)]
pub struct StartupReport {
    pub status: SettingsStatus,
    pub running: RunningResources,
}
#[derive(Clone)]
pub struct SettingsHandle {
    tx: mpsc::Sender<Command>,
    snapshot: Arc<RwLock<SettingsSnapshot>>,
    events: broadcast::Sender<SettingsEvent>,
}
#[derive(Clone, Debug, Serialize)]
pub struct SettingsEvent {
    pub rev: u64,
}
type Reply = oneshot::Sender<Result<ApplyResult, Problem>>;
enum Command {
    Put {
        rev: u64,
        value: Value,
        confirm: bool,
        reply: Reply,
    },
    Reapply {
        reply: Reply,
    },
    ReplaceNewer {
        rev: u64,
        reply: Reply,
    },
    Close(oneshot::Sender<()>),
}
#[derive(Clone, Debug, Serialize)]
pub struct ApplyResult {
    pub rev: u64,
    pub warnings: Vec<Warning>,
}
/// RFC 7807, with route-specific fields in `extra`. Never includes a raw I/O error.
#[derive(Clone, Debug, Serialize)]
pub struct Problem {
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub status: u16,
    pub detail: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}
impl Problem {
    pub fn new(status: u16, detail: impl Into<String>, extra: Value) -> Self {
        Self {
            kind: "about:blank".into(),
            title: match status {
                401 => "Access token needed",
                403 => "Not allowed",
                409 => "Settings changed",
                422 => "Check your settings",
                428 => "Restart confirmation needed",
                _ => "Couldn't apply settings",
            }
            .into(),
            status,
            detail: detail.into(),
            extra: extra.as_object().cloned().unwrap_or_default(),
        }
    }
    pub(super) fn stopped() -> Self {
        Self::new(503, "Settings aren't available. Try again.", json!({}))
    }
}
const PENDING_FAILED: &str = "Settings couldn't be saved, so nothing changed. Check free disk space and that the settings folder can be written.";
const SAVE_FAILED: &str = "The new settings worked but couldn't be saved, so noPlayout undid them. Your previous settings are running.";
const DIR_WARNING: &str = "Settings applied. The disk didn't confirm the save: after a power cut the previous settings may come back. noPlayout keeps retrying.";
const LAST_GOOD_WARNING: &str = "Settings applied. The backup copy (last good settings) couldn't be updated; noPlayout tries again next time.";
const RESTART_CONFIRMATION: &str = "Applying restarts the renderer: its outputs go blank briefly, then the graphics come back on their current step.";
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pending {
    candidate: Settings,
    candidate_rev: u64,
    sha256: String,
}
fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn stamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros()
        .to_string()
}
impl SettingsHandle {
    pub fn snapshot(&self) -> SettingsSnapshot {
        self.snapshot.read().expect("settings snapshot").clone()
    }
    /// Health (`settings` block) and the diagnostics bundle read this (M4-E).
    pub fn degraded(&self) -> Vec<Degraded> {
        self.snapshot().status.degraded
    }
    /// Committed revisions; `/ws/events` forwards them as `settings` frames (M4-E).
    pub fn subscribe(&self) -> broadcast::Receiver<SettingsEvent> {
        self.events.subscribe()
    }
    pub async fn put(
        &self,
        rev: u64,
        value: Value,
        confirm_restart: bool,
    ) -> Result<ApplyResult, Problem> {
        let (reply, done) = oneshot::channel();
        self.tx
            .send(Command::Put {
                rev,
                value,
                confirm: confirm_restart,
                reply,
            })
            .await
            .map_err(|_| Problem::stopped())?;
        done.await.map_err(|_| Problem::stopped())?
    }
    pub async fn reapply(&self) -> Result<ApplyResult, Problem> {
        let (reply, done) = oneshot::channel();
        self.tx
            .send(Command::Reapply { reply })
            .await
            .map_err(|_| Problem::stopped())?;
        done.await.map_err(|_| Problem::stopped())?
    }
    pub async fn replace_newer(&self, rev: u64) -> Result<ApplyResult, Problem> {
        let (reply, done) = oneshot::channel();
        self.tx
            .send(Command::ReplaceNewer { rev, reply })
            .await
            .map_err(|_| Problem::stopped())?;
        done.await.map_err(|_| Problem::stopped())?
    }
    pub async fn close(&self) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Command::Close(tx)).await.is_ok() {
            let _ = rx.await;
        }
    }
}
pub type Migration = (u64, fn(Value) -> Result<Value, String>);
const MIGRATIONS: &[Migration] = &[];
pub struct SettingsStore;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsMode {
    #[default]
    Ordinary,
    Harness,
}
struct Actor<R: SettingsResources> {
    mode: SettingsMode,
    dir: PathBuf,
    fs: Arc<dyn SettingsFs>,
    resources: R,
    view: SettingsSnapshot,
    snapshot: Arc<RwLock<SettingsSnapshot>>,
    events: broadcast::Sender<SettingsEvent>,
    migrations: &'static [Migration],
}
impl SettingsStore {
    pub async fn open<R: SettingsResources>(
        dir: PathBuf,
        fs: Arc<dyn SettingsFs>,
        resources: R,
    ) -> anyhow::Result<(SettingsHandle, StartupReport)> {
        Self::open_with_migrations(dir, fs, resources, MIGRATIONS).await
    }
    /// Harness channels and the original listener are managed by engine bootstrap, never by
    /// a settings apply. Recovery and persistence for the remaining sections stay identical.
    pub async fn open_in_mode<R: SettingsResources>(
        dir: PathBuf,
        fs: Arc<dyn SettingsFs>,
        resources: R,
        mode: SettingsMode,
    ) -> anyhow::Result<(SettingsHandle, StartupReport)> {
        Self::open_options(dir, fs, resources, MIGRATIONS, mode).await
    }
    pub async fn open_with_migrations<R: SettingsResources>(
        dir: PathBuf,
        fs: Arc<dyn SettingsFs>,
        resources: R,
        migrations: &'static [Migration],
    ) -> anyhow::Result<(SettingsHandle, StartupReport)> {
        Self::open_options(dir, fs, resources, migrations, SettingsMode::Ordinary).await
    }
    async fn open_options<R: SettingsResources>(
        dir: PathBuf,
        fs: Arc<dyn SettingsFs>,
        resources: R,
        migrations: &'static [Migration],
        mode: SettingsMode,
    ) -> anyhow::Result<(SettingsHandle, StartupReport)> {
        let runtime = tokio::runtime::Handle::current();
        let (ready_tx, ready_rx) = oneshot::channel();
        let (tx, rx) = mpsc::channel(32);
        tokio::task::spawn_blocking(move || {
            runtime.block_on(async move {
                let view = SettingsSnapshot {
                    document: Settings::default(),
                    rev: initial_rev(),
                    status: SettingsStatus {
                        harness_mode: mode == SettingsMode::Harness,
                        ..SettingsStatus::default()
                    },
                };
                let snapshot = Arc::new(RwLock::new(view.clone()));
                let (events, _) = broadcast::channel(64);
                let mut actor = Actor {
                    mode,
                    dir,
                    fs,
                    resources,
                    view,
                    snapshot: snapshot.clone(),
                    events: events.clone(),
                    migrations,
                };
                if let Err(e) = actor.startup().await {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
                actor.publish();
                let report = StartupReport {
                    status: actor.view.status.clone(),
                    running: actor.resources.running(),
                };
                let mut retry = tokio::time::interval(std::time::Duration::from_secs(5));
                retry.tick().await;
                if ready_tx.send(Ok((snapshot, events, report))).is_err() {
                    return;
                }
                actor.run(rx, retry).await;
            })
        });
        let (snapshot, events, report) = ready_rx
            .await
            .map_err(|_| anyhow::anyhow!("settings startup stopped"))??;
        Ok((
            SettingsHandle {
                tx,
                snapshot,
                events,
            },
            report,
        ))
    }
}
fn initial_rev() -> u64 {
    // Fresh epoch after each actor restart prevents a surviving UI's old ETag matching a new
    // actor. Limit to 52 bits so revisions remain exact in JavaScript Numbers.
    (uuid::Uuid::now_v7().as_u128() as u64) & ((1 << 52) - 1)
}
impl<R: SettingsResources> Actor<R> {
    fn plan(&self, doc: &Settings) -> Vec<Step> {
        let mut steps = self.resources.plan(doc);
        if self.mode == SettingsMode::Harness {
            // These resources belong to the unchanged M2 bootstrap in this mode.
            steps.retain(|step| {
                !matches!(
                    step,
                    Step::Listener(_)
                        | Step::ChannelAdd(_)
                        | Step::ChannelRemove(_)
                        | Step::ChannelReconfigure(_)
                        | Step::ChannelRestart(_)
                )
            });
        }
        steps
    }
    async fn run(mut self, mut rx: mpsc::Receiver<Command>, mut retry: tokio::time::Interval) {
        loop {
            // Commands first; a closed handle returns before the interval can tick on a
            // runtime that is shutting down (R1-13).
            let command = tokio::select! {
                biased;
                command = rx.recv() => match command {
                    Some(command) => command,
                    None => return,
                },
                _ = retry.tick() => {
                    self.retry_durability();
                    self.publish();
                    continue;
                }
            };
            let (result, reply) = match command {
                Command::Put {
                    rev,
                    value,
                    confirm,
                    reply,
                } => (self.put(rev, value, confirm).await, reply),
                Command::Reapply { reply } => (self.reapply().await, reply),
                Command::ReplaceNewer { rev, reply } => (self.replace_newer(rev).await, reply),
                Command::Close(done) => {
                    drop(self);
                    let _ = done.send(());
                    return;
                }
            };
            self.publish();
            let _ = reply.send(result);
        }
    }
    /// Retry the saved document from the running set. With nothing to do (empty plan, no
    /// degraded step, no warning) it returns the current revision and writes nothing, so a
    /// UI autosave in flight keeps its ETag (R1-6, ADR 0115).
    async fn reapply(&mut self) -> Result<ApplyResult, Problem> {
        let status = &self.view.status;
        if !status.newer_version_held
            && status.degraded.is_empty()
            && status.warnings.is_empty()
            && self.plan(&self.view.document).is_empty()
        {
            return Ok(ApplyResult {
                rev: self.view.rev,
                warnings: vec![],
            });
        }
        let value = serde_json::to_value(&self.view.document).expect("settings serialize");
        self.put(self.view.rev, value, true).await
    }
    fn publish(&self) {
        let mut view = self.view.clone();
        view.status.running_now = self.running_now();
        *self.snapshot.write().expect("settings snapshot") = view;
    }
    /// UI.md §4.1 row 8's per-resource list, from the running set against the saved document
    /// (GAP-E9): saved channels in slot order, then running channels the document no longer
    /// has, then Remote control and RossTalk. In harness mode the environment owns channels
    /// and the listener (ADR 0121 §8), and the rows say so.
    fn running_now(&self) -> Vec<RunningNow> {
        use running_wording as w;
        let running = self.resources.running();
        let doc = &self.view.document;
        let harness = self.mode == SettingsMode::Harness;
        let row = |resource: &str, as_saved: bool, note: Option<String>| RunningNow {
            resource: resource.to_owned(),
            as_saved,
            note,
        };
        let mut rows = Vec::new();
        let mut saved = super::to_channel_specs(doc);
        saved.sort_by(|a, b| a.id.cmp(&b.id));
        for spec in &saved {
            if harness {
                rows.push(row(&spec.name, false, Some(w::HARNESS.into())));
                continue;
            }
            let (as_saved, note) = match running.channels.get(&spec.id) {
                None => (false, Some(w::NOT_RUNNING.to_owned())),
                Some(r) if *r == *spec => (true, None),
                Some(r) if r.output.ndi.is_none() && spec.output.ndi.is_some() => {
                    (false, Some(w::NO_NDI_OUTPUT.to_owned()))
                }
                Some(_) => (false, Some(w::PREVIOUS_SETTINGS.to_owned())),
            };
            rows.push(row(&spec.name, as_saved, note));
        }
        if !harness {
            for (id, spec) in &running.channels {
                if !saved.iter().any(|s| s.id == *id) {
                    rows.push(row(&spec.name, false, Some(w::NOT_SAVED.into())));
                }
            }
        }
        let listener = if harness {
            (false, Some(w::HARNESS.to_owned()))
        } else {
            match &running.listener {
                None => (false, Some(w::NOT_RUNNING.to_owned())),
                Some(l) if *l == doc.server => (true, None),
                Some(l) if l.port != doc.server.port => {
                    (false, Some(w::ON_PORT.replace("{p}", &l.port.to_string())))
                }
                Some(_) => (false, Some(w::PREVIOUS_SETTINGS.to_owned())),
            }
        };
        rows.push(row(w::REMOTE_CONTROL, listener.0, listener.1));
        let rosstalk = match &running.rosstalk {
            None if !doc.rosstalk.enabled => (true, None),
            None => (false, Some(w::NOT_RUNNING.to_owned())),
            Some(r) if *r == doc.rosstalk => (true, None),
            Some(r) if r.port != doc.rosstalk.port && r.enabled => {
                (false, Some(w::ON_PORT.replace("{p}", &r.port.to_string())))
            }
            Some(_) => (false, Some(w::PREVIOUS_SETTINGS.to_owned())),
        };
        rows.push(row(w::ROSSTALK, rosstalk.0, rosstalk.1));
        rows
    }
    async fn put(&mut self, rev: u64, value: Value, confirm: bool) -> Result<ApplyResult, Problem> {
        if rev != self.view.rev {
            return Err(Problem::new(
                409,
                "These settings were changed somewhere else while you edited (another window or remote control).",
                json!({}),
            ));
        }
        let doc = super::parse_document(value).map_err(|errors| {
            Problem::new(422, "Check your settings.", json!({"errors": errors}))
        })?;
        if self.mode == SettingsMode::Harness {
            let message = if doc.channels != self.view.document.channels {
                Some("Channels are set by the test harness for this run.")
            } else if doc.server != self.view.document.server {
                Some("Remote control is set by the test harness for this run.")
            } else {
                None
            };
            if let Some(message) = message {
                return Err(Problem::new(409, message, json!({})));
            }
        }
        if self.view.status.newer_version_held {
            return Err(Problem::new(
                409,
                "These settings were written by a newer noPlayout. Changes you make aren't saved until you choose to replace them.",
                json!({"newerVersionHeld": true}),
            ));
        }
        // Settle an earlier committed rename before starting another transaction, otherwise
        // the pending write could incidentally fsync it and invalidate its crash contract.
        self.retry_durability();
        if self
            .view
            .status
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::DirFsync)
        {
            return Err(Problem::new(
                503,
                DIR_WARNING,
                json!({"step": "save confirmation", "outcome": outcome::SAVE_NOT_CONFIRMED}),
            ));
        }
        let steps = self.plan(&doc);
        if !confirm && let Some(problem) = self.confirmation_needed(&steps) {
            return Err(problem);
        }
        let candidate_rev = self.view.rev.checked_add(1).ok_or_else(Problem::stopped)?;
        let bytes = serde_json::to_vec_pretty(&doc).expect("settings serialize");
        let pending = Pending {
            candidate: doc.clone(),
            candidate_rev,
            sha256: hash(&bytes),
        };
        if let Err(e) = atomic_write(
            self.fs.as_ref(),
            &self.dir.join("settings.pending.json"),
            &serde_json::to_vec(&pending).expect("pending serialize"),
        ) {
            tracing::error!(error = %e, "settings pending write failed");
            // No resources ran, even if the pending file itself reached its rename.
            self.remove_pending();
            return Err(Problem::new(
                503,
                PENDING_FAILED,
                json!({"step": "saving pending settings", "message": PENDING_FAILED, "outcome": outcome::PENDING_WRITE_FAILED}),
            ));
        }
        let mut applied = Vec::new();
        for step in steps {
            let label = step.label();
            let channel_id = step.channel_id().map(str::to_owned);
            let before = self.resources.running();
            match self.resources.apply(step).await {
                Ok(lease) => applied.push((label, channel_id, lease)),
                Err(error) => {
                    self.note_failed_restore(&before, &label, channel_id, &error.message);
                    let message = format!(
                        "Couldn't apply. Nothing changed: your previous settings are still running. Failed at: {label}. Reason: {}",
                        error.message
                    );
                    return Err(self
                        .rollback(
                            applied,
                            &label,
                            &message,
                            &error.message,
                            outcome::STEP_FAILED,
                        )
                        .await);
                }
            }
        }
        match atomic_write(self.fs.as_ref(), &self.dir.join("settings.json"), &bytes) {
            Err(e) if !e.committed => {
                tracing::error!(error = %e, "settings save failed before commit");
                return Err(self
                    .rollback(
                        applied,
                        "saving settings",
                        SAVE_FAILED,
                        "The new settings couldn't be saved.",
                        outcome::SAVE_FAILED_UNDONE,
                    )
                    .await);
            }
            outcome => {
                // The rename happened. No path after this line rolls back resources.
                self.resources.document_committed(&doc);
                self.view.document = doc;
                self.view.rev = candidate_rev;
                self.view.status.degraded.clear();
                self.view.status.warnings.clear();
                for (_, _, lease) in applied {
                    self.resources.commit(lease);
                }
                self.publish();
                let _ = self.events.send(SettingsEvent { rev: candidate_rev });
                if let Err(e) = outcome {
                    tracing::warn!(error = %e, "settings directory sync failed after commit");
                    self.view.status.warnings.push(Warning {
                        kind: WarningKind::DirFsync,
                        message: DIR_WARNING.into(),
                    });
                    // DO NOT write last-good or delete pending here: a later dir fsync would
                    // accidentally make this rename durable and erase the power-cut evidence.
                } else {
                    self.finish_commit(&bytes);
                }
                Ok(ApplyResult {
                    rev: self.view.rev,
                    warnings: self.view.status.warnings.clone(),
                })
            }
        }
    }
    /// A format/mode restart of a channel with graphics on air needs the operator's
    /// confirmation (428 with `restartNeeded`, `confirmRestart=1`; UI.md §4). Removing such a
    /// channel does not (D-054 (b), 2026-12-07, superseding R1-9): the operator's action is
    /// immediate, as TAKE and CLEAR are.
    fn confirmation_needed(&self, steps: &[Step]) -> Option<Problem> {
        let affected: Vec<Value> = steps
            .iter()
            .filter_map(|step| match step {
                Step::ChannelRestart(c) => Some(c),
                _ => None,
            })
            .filter_map(|c| {
                let onair = self.resources.onair_count(&c.id);
                (onair > 0).then(|| json!({"channel": c.id, "name": c.name, "onAir": onair}))
            })
            .collect();
        (!affected.is_empty()).then(|| {
            Problem::new(
                428,
                RESTART_CONFIRMATION,
                json!({"restartNeeded": affected}),
            )
        })
    }
    /// `outcome` is the §4.1 row when every undo succeeded; a failed undo makes it `degraded`.
    async fn rollback(
        &mut self,
        applied: Vec<(String, Option<String>, R::Applied)>,
        step: &str,
        message: &str,
        cause: &str,
        outcome: &str,
    ) -> Problem {
        let mut degraded = Vec::new();
        for (label, channel_id, lease) in applied.into_iter().rev() {
            if let Err(e) = self.resources.undo(lease).await {
                tracing::error!(step = %label, error = %e.message, "settings rollback failed");
                degraded.push(Degraded {
                    channel_id,
                    step: label,
                    error: format!("{step}: {cause}"),
                    undo_error: e.message,
                });
            }
        }
        // The archived reason names this transaction's failed undos only (R1-14); the status
        // keeps accumulating across transactions until a commit clears it.
        let reason = if degraded.is_empty() {
            format!("{step}: {message}")
        } else {
            format!(
                "{step}: {cause}; rollback: {}",
                degraded
                    .iter()
                    .map(|d| format!("{}: {}", d.step, d.undo_error))
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        };
        for entry in degraded {
            self.view.status.degraded.retain(|d| d.step != entry.step);
            self.view.status.degraded.push(entry);
        }
        match optional_read(self.fs.as_ref(), &self.dir.join("settings.pending.json")) {
            Ok(Some(_)) => {
                if let Err(e) = self.reject("settings.pending.json", &reason) {
                    tracing::error!(error = %e, "settings rejected candidate could not be archived");
                }
            }
            Ok(None) => (), // startup can apply an already-committed file without pending.
            Err(e) => {
                tracing::error!(error = %e, "settings pending candidate could not be read for rejection")
            }
        }
        if self.view.status.degraded.is_empty() {
            Problem::new(
                503,
                message,
                json!({"step": step, "message": message, "outcome": outcome}),
            )
        } else {
            Problem::new(
                503,
                "Settings not fully applied. Your saved settings didn't change.",
                json!({"step": step, "degraded": self.view.status.degraded, "outcome": outcome::DEGRADED}),
            )
        }
    }
    fn note_failed_restore(
        &mut self,
        before: &RunningResources,
        step: &str,
        channel_id: Option<String>,
        error: &str,
    ) {
        if self.resources.running() != *before {
            self.view.status.degraded.retain(|d| d.step != step);
            self.view.status.degraded.push(Degraded {
                channel_id,
                step: step.into(),
                error: error.into(),
                undo_error: "The old setting couldn't be restored.".into(),
            });
        }
    }
    fn remove_pending(&self) {
        if let Err(e) = self.fs.remove(&self.dir.join("settings.pending.json"))
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(error = %e, "settings pending cleanup failed");
        }
    }
    fn finish_commit(&mut self, bytes: &[u8]) {
        if let Err(e) = atomic_write(
            self.fs.as_ref(),
            &self.dir.join("settings.last-good.json"),
            bytes,
        ) {
            tracing::warn!(error = %e, "settings last-good write failed");
            self.view.status.warnings.push(Warning {
                kind: WarningKind::LastGood,
                message: LAST_GOOD_WARNING.into(),
            });
        }
        self.remove_pending();
    }
    fn retry_durability(&mut self) {
        if !self
            .view
            .status
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::DirFsync)
        {
            return;
        }
        match self.fs.sync_dir(&self.dir) {
            Ok(()) => {
                self.view
                    .status
                    .warnings
                    .retain(|w| w.kind != WarningKind::DirFsync);
                let bytes =
                    serde_json::to_vec_pretty(&self.view.document).expect("settings serialize");
                self.finish_commit(&bytes);
            }
            Err(e) => tracing::warn!(error = %e, "settings directory sync retry failed"),
        }
    }
    fn reject(&mut self, file: &str, reason: &str) -> std::io::Result<()> {
        let at = stamp();
        let name = format!("settings-{at}-{}.json", uuid::Uuid::now_v7());
        let dir = self.dir.join("rejected");
        self.fs.mkdir(&dir)?;
        let target = dir.join(&name);
        // Persist the reason before moving the source; a failed archive never destroys it.
        atomic_write(
            self.fs.as_ref(),
            &target.with_extension("reason.txt"),
            reason.as_bytes(),
        )
        .map_err(|e| e.source)?;
        self.fs.rename(&self.dir.join(file), &target)?;
        self.fs.sync_dir(&dir)?;
        self.fs.sync_dir(&self.dir)?;
        self.view.status.rejected.push(Rejected {
            file: name,
            reason: reason.into(),
            at,
        });
        Ok(())
    }
    async fn replace_newer(&mut self, rev: u64) -> Result<ApplyResult, Problem> {
        if rev != self.view.rev {
            return Err(Problem::new(
                409,
                "These settings were changed somewhere else while you edited (another window or remote control).",
                json!({}),
            ));
        }
        if !self.view.status.newer_version_held {
            return Ok(ApplyResult {
                rev,
                warnings: self.view.status.warnings.clone(),
            });
        }
        let bytes = self.fs.read(&self.dir.join("settings.json")).map_err(|e| {
            tracing::error!(error = %e, "newer settings read failed");
            Problem::new(
                503,
                PENDING_FAILED,
                json!({"step": "keeping the newer settings", "outcome": outcome::PENDING_WRITE_FAILED}),
            )
        })?;
        let version = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v["schemaVersion"].as_u64())
            .unwrap_or(0);
        self.backup(version, &bytes).map_err(|e| {
            tracing::error!(error = %e, "newer settings backup failed");
            Problem::new(
                503,
                PENDING_FAILED,
                json!({"step": "keeping the newer settings", "outcome": outcome::PENDING_WRITE_FAILED}),
            )
        })?;
        self.view.status.newer_version_held = false;
        let result = self
            .put(
                rev,
                serde_json::to_value(&self.view.document).expect("settings serialize"),
                true,
            )
            .await;
        if result.is_err() {
            self.view.status.newer_version_held = true;
        }
        result
    }
    fn backup(&self, version: u64, bytes: &[u8]) -> std::io::Result<String> {
        let dir = self.dir.join("backups");
        self.fs.mkdir(&dir)?;
        let name = format!(
            "settings.v{version}.{}-{}.json",
            stamp(),
            uuid::Uuid::now_v7()
        );
        atomic_write(self.fs.as_ref(), &dir.join(&name), bytes).map_err(|e| e.source)?;
        self.fs.sync_dir(&self.dir)?;
        Ok(name)
    }
    fn decode(&self, bytes: &[u8]) -> Result<(Settings, Option<Migrated>), String> {
        let mut v: Value = serde_json::from_slice(bytes)
            .map_err(|_| "The settings file couldn't be read.".to_owned())?;
        let from = v["schemaVersion"].as_u64().ok_or("Check this setting.")?;
        if from > super::SCHEMA_VERSION {
            return Err("These settings were written by a newer noPlayout.".into());
        }
        let migrated = if from < super::SCHEMA_VERSION {
            // Backup is durable BEFORE even invoking a migration function.
            let file = self.backup(from, bytes).map_err(|e| {
                tracing::error!(error = %e, "settings migration backup failed");
                "The backup copy couldn't be saved.".to_owned()
            })?;
            let mut version = from;
            while version < super::SCHEMA_VERSION {
                let (_, migration) = self
                    .migrations
                    .iter()
                    .find(|(n, _)| *n == version)
                    .ok_or("Some settings couldn't be used.")?;
                v = migration(v).map_err(|_| "Some settings couldn't be used.".to_owned())?;
                let next = v["schemaVersion"].as_u64().ok_or("Check this setting.")?;
                if next != version + 1 {
                    return Err("Some settings couldn't be used.".into());
                }
                version = next;
            }
            Some(Migrated {
                from_version: from,
                backup_file: file,
            })
        } else {
            None
        };
        let doc = super::parse_document(v).map_err(|errors| {
            errors
                .iter()
                .map(|e| e.message.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })?;
        Ok((doc, migrated))
    }
    /// Returns `true` when the profile could not be written (the leftover stays), so the
    /// caller runs its fallbacks in memory.
    fn reconcile_pending(&mut self, settings: Option<&[u8]>) -> anyhow::Result<bool> {
        let Some(bytes) = optional_read(self.fs.as_ref(), &self.dir.join("settings.pending.json"))?
        else {
            return Ok(false);
        };
        let recorded = serde_json::from_slice::<Pending>(&bytes).ok();
        if recorded.is_some_and(|p| settings.is_some_and(|b| hash(b) == p.sha256)) {
            tracing::info!("removed settings pending leftover from a committed apply");
            self.remove_pending();
            Ok(false)
        } else {
            Ok(self.reject_or_keep("settings.pending.json", "interrupted apply"))
        }
    }
    async fn startup_apply(&mut self, doc: &Settings, save: bool) -> anyhow::Result<()> {
        let bytes = serde_json::to_vec_pretty(doc)?;
        if save {
            let pending = Pending {
                candidate: doc.clone(),
                candidate_rev: self.view.rev,
                sha256: hash(&bytes),
            };
            atomic_write(
                self.fs.as_ref(),
                &self.dir.join("settings.pending.json"),
                &serde_json::to_vec(&pending)?,
            )?;
        }
        let mut applied = Vec::new();
        for step in self.plan(doc) {
            let label = step.label();
            let channel_id = step.channel_id().map(str::to_owned);
            let before = self.resources.running();
            match self.resources.apply(step).await {
                Ok(lease) => applied.push((label, channel_id, lease)),
                Err(e) => {
                    self.note_failed_restore(&before, &label, channel_id, &e.message);
                    let problem = self
                        .rollback(
                            applied,
                            &label,
                            &e.message,
                            &e.message,
                            outcome::STEP_FAILED,
                        )
                        .await;
                    // The recorded reason names the failed action (ADR 0116).
                    return Err(anyhow::anyhow!("{label}: {}", problem.detail));
                }
            }
        }
        let saved = if save {
            atomic_write(self.fs.as_ref(), &self.dir.join("settings.json"), &bytes)
        } else {
            Ok(())
        };
        if let Err(e) = &saved
            && !e.committed
        {
            self.rollback(
                applied,
                "saving settings",
                SAVE_FAILED,
                "The new settings couldn't be saved.",
                outcome::SAVE_FAILED_UNDONE,
            )
            .await;
            return Err(anyhow::anyhow!(SAVE_FAILED));
        }
        self.resources.document_committed(doc);
        self.view.document = doc.clone();
        self.view.status.degraded.clear();
        for (_, _, lease) in applied {
            self.resources.commit(lease);
        }
        if let Err(e) = saved {
            tracing::warn!(error = %e, "settings startup directory sync failed after commit");
            self.view.status.warnings.push(Warning {
                kind: WarningKind::DirFsync,
                message: DIR_WARNING.into(),
            });
        } else {
            self.finish_commit(&bytes);
        }
        Ok(())
    }
    /// Remove temp files an interrupted `atomic_write` left behind: the three settings
    /// basenames in the profile root, and any `*.tmp-<uuid>` under `rejected/` and
    /// `backups/`, whose files are all ours (R1-15). Unrelated files stay.
    fn cleanup_temps(&self) -> std::io::Result<()> {
        let ours = |base: &str| {
            [
                "settings.json",
                "settings.pending.json",
                "settings.last-good.json",
            ]
            .contains(&base)
        };
        self.sweep_temps(&self.dir, ours)?;
        for sub in ["rejected", "backups"] {
            match self.sweep_temps(&self.dir.join(sub), |_| true) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => tracing::warn!(dir = sub, error = %e, "settings temp sweep failed"),
            }
        }
        Ok(())
    }
    fn sweep_temps(
        &self,
        dir: &std::path::Path,
        ours: impl Fn(&str) -> bool,
    ) -> std::io::Result<()> {
        for path in self.fs.list(dir)? {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some((base, id)) = name.split_once(".tmp-") else {
                continue;
            };
            if ours(base)
                && uuid::Uuid::parse_str(id).is_ok()
                && let Err(e) = self.fs.remove(&path)
            {
                tracing::warn!(error = %e, "abandoned settings temp cleanup failed");
            }
        }
        Ok(())
    }
    /// Record a startup refusal of `settings.json` without moving the file: the fallbacks
    /// then run in memory (`save = false`) so the operator's file is neither moved nor
    /// overwritten. Used for resource failures (R1-1), failed migrations, and when the
    /// archive itself cannot be written (R1-5).
    fn keep_original(&mut self, reason: String) {
        self.view.status.rejected.push(Rejected {
            file: "settings.json".into(),
            reason,
            at: stamp(),
        });
    }
    /// Move a corrupt or invalid file aside. If `rejected/` cannot be written, startup still
    /// continues: the failure is logged and recorded, the file stays where it is (R1-5).
    /// Returns whether the original must be preserved (it was not moved).
    fn reject_or_keep(&mut self, file: &str, reason: &str) -> bool {
        match self.reject(file, reason) {
            Ok(()) => false,
            Err(e) => {
                tracing::error!(file, error = %e, "settings file could not be moved to rejected/");
                self.view.status.rejected.push(Rejected {
                    file: file.into(),
                    reason: format!("{reason} (the file could not be moved aside)"),
                    at: stamp(),
                });
                true
            }
        }
    }
    async fn startup(&mut self) -> anyhow::Result<()> {
        self.fs.mkdir(&self.dir)?;
        self.cleanup_temps()?;
        let bytes = optional_read(self.fs.as_ref(), &self.dir.join("settings.json"))?;
        let mut preserve_original = self.reconcile_pending(bytes.as_deref())?;
        if let Some(bytes) = bytes.as_ref() {
            let version = serde_json::from_slice::<Value>(bytes)
                .ok()
                .and_then(|v| v["schemaVersion"].as_u64());
            if version.is_some_and(|v| v > super::SCHEMA_VERSION) {
                self.view.status.newer_version_held = true;
                preserve_original = true;
            } else {
                let decoded = self.decode(bytes);
                match decoded {
                    Ok((doc, migrated)) => {
                        match self.startup_apply(&doc, migrated.is_some()).await {
                            Ok(()) => {
                                self.view.status.loaded_from = LoadedFrom::Settings;
                                self.view.status.migrated = migrated;
                                return Ok(());
                            }
                            Err(e) => {
                                // A resource that failed to start is not a corrupt file
                                // (PLAN §2.11 reserves rejected/ for parse/validation
                                // failures): keep the operator's file, run the fallbacks in
                                // memory, and try it again next start (R1-1).
                                tracing::error!(error = %e, "saved settings startup apply failed");
                                preserve_original = true;
                                self.keep_original(e.to_string());
                            }
                        }
                    }
                    Err(reason) => {
                        if version.is_some_and(|v| v < super::SCHEMA_VERSION) {
                            // A failed migration must leave BOTH original and backup untouched.
                            preserve_original = true;
                            self.keep_original(reason);
                        } else {
                            preserve_original |= self.reject_or_keep("settings.json", &reason);
                        }
                    }
                }
            }
        }
        if let Some(last) =
            optional_read(self.fs.as_ref(), &self.dir.join("settings.last-good.json"))?
        {
            match self.decode(&last) {
                Ok((doc, migrated)) => match self.startup_apply(&doc, !preserve_original).await {
                    Ok(()) => {
                        self.view.status.loaded_from = LoadedFrom::LastGood;
                        self.view.status.migrated = migrated;
                        return Ok(());
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "last-good settings startup apply failed")
                    }
                },
                Err(e) => tracing::warn!(reason = %e, "last-good settings could not be used"),
            }
        }
        self.startup_apply(&Settings::default(), !preserve_original)
            .await?;
        self.view.status.loaded_from = LoadedFrom::Defaults;
        Ok(())
    }
}
