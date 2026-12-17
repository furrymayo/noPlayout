//! The channel state machine behind the host bus (PLAN §2.13.2 journal, §2.14 ordering and
//! authority, §4.3 snapshots). Pure and single-threaded: the actor in `mod.rs` owns one per
//! channel, which makes registration atomic with respect to new actions (snapshot at `S`,
//! subscribed from `S + 1` in the same step).

use super::wire::*;
use crate::recovery::{CopyRecord, Fidelity, ResolvedDeclaration};
use crate::time::{SlotClock, TimeSource, Ts};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub type ConnId = u64;

/// What an engine caller asks the channel to do (the dev CLI now, the rundown from M4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "cmd",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum Command {
    Load {
        layer: u32,
        graphic_url: String,
        #[serde(default)]
        data: Option<Value>,
        #[serde(default)]
        cued: bool,
    },
    Play {
        target: Target,
        #[serde(default)]
        delta: Option<i64>,
        #[serde(default)]
        goto: Option<u64>,
        #[serde(default)]
        skip_animation: bool,
    },
    Update {
        target: Target,
        data: Value,
        #[serde(default)]
        skip_animation: bool,
    },
    Stop {
        target: Target,
        #[serde(default)]
        skip_animation: bool,
    },
    Custom {
        target: Target,
        id: String,
        #[serde(default)]
        payload: Option<Value>,
        #[serde(default)]
        skip_animation: bool,
    },
    Dispose {
        target: Target,
    },
}

/// A layer's on-air instance, or the cue slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    Layer(u32),
    Cued,
}

/// The rundown item a load came from (PLAN §2.7 `Instance.itemId`; ADR 0122 §5): journalled
/// with the load so the cold-start restore offer can name "10 Scorebug" instead of the graphic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadOrigin {
    pub item_id: uuid::Uuid,
    pub take_id: u16,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dispatched {
    pub seq: u64,
    pub instance_id: String,
    pub generation: u64,
    /// The action's `ts.slot`: the first slot after the engine issued it (§4.3), when the
    /// output clock is known. A client times what it asked for from here, not from its own
    /// send (ADR 0074).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<crate::time::SlotRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CmdError {
    #[error("nothing is loaded on {0:?}")]
    NoInstance(Target),
    #[error("layer {0} is outside 1..=999")]
    BadLayer(u32),
    #[error("goto and delta are mutually exclusive")]
    BadPlay,
    #[error("invalid recovery metadata: {0}")]
    Recovery(String),
}

/// Instance phase as committed from the authoritative page's results (seq order).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Loading,
    Loaded,
    LoadFailed,
}

#[derive(Debug, Clone)]
struct Entry {
    entry: JournalEntry,
    result: Option<PageResult>,
    /// The committed result was made by the engine (renderer lost, deadline), not the graphic.
    synthetic: bool,
}

#[derive(Debug, Clone)]
struct Inst {
    id: String,
    generation: u64,
    layer: u32,
    cued: bool,
    graphic_url: String,
    data_at_load: Value,
    data: Value,
    render_characteristics: Value,
    load_seq: u64,
    load_ts: Ts,
    journal: Vec<Entry>,
    /// Dispatched seqs (load included) not yet committed, with any result already received.
    pending: BTreeMap<u64, Option<PageResult>>,
    phase: Phase,
    current_step: Option<u64>,
    at_end: bool,
    checkpoint: Option<CheckpointRec>,
    /// Older valid cuts, newest first (ADR 0149 §4); with `checkpoint` at most
    /// [`CHECKPOINT_HISTORY`] records. Compaction here never touches the journal head.
    older_checkpoints: Vec<CheckpointRec>,
    /// ADR 0149 §2 scheduling: actions journaled since the last cut or request, when the last
    /// cut/request happened, and when the current request started waiting (overdue warning).
    actions_since_cut: u32,
    cut_clock: std::time::Instant,
    awaiting_cut_since: Option<std::time::Instant>,
    overdue_warned: bool,
    recovery: ResolvedDeclaration,
    origin: Option<LoadOrigin>,
}

/// ADR 0149 §4: how many cuts (newest plus older) the engine keeps per instance.
pub const CHECKPOINT_HISTORY: usize = 2;
/// ADR 0149 §3: the largest serialized checkpoint state accepted from a page.
pub const CHECKPOINT_STATE_MAX_BYTES: usize = 256 * 1024;
/// ADR 0149 §2: a cut is asked every this long or every this many actions, warned overdue after.
pub const CHECKPOINT_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);
pub const CHECKPOINT_ACTIONS: u32 = 100;
pub const CHECKPOINT_OVERDUE: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Debug)]
struct Conn {
    role: Role,
    inc: Option<u64>,
    synced: Option<u64>,
    last_beat: Option<(u64, f64, u64)>,
    /// The last beat's `(acceptedSeq, outstanding)` when it carried them (ADR 0079).
    progress: Option<(u64, Vec<u64>)>,
    /// When the last beat (or the registration) arrived: K3a detection (§2.13.1).
    beat_at: std::time::Instant,
    /// A standby program page's results for still-pending seqs, used at promotion (§2.14).
    held: BTreeMap<u64, PageResult>,
    /// The `Snapshot` cut this connection was fed: every `seq ≤ replay_upto` reached it as
    /// replay (snapshot journal or checkpoint tail), every later one as a live `Action`.
    replay_upto: u64,
    copies: BTreeMap<(String, u64), CopyRecord>,
    diverged: bool,
    /// Cuts this page reported it could not restore (ADR 0149 §5/§6): `(instance, generation,
    /// frontier)`. Excluded from this page's snapshots only; the stored records stay.
    refused: BTreeSet<(String, u64, u64)>,
    /// The checkpoint frontier each layer of this page's LAST snapshot carried, by `(instance,
    /// generation)`; a refusal is validated against this, not against free-form text.
    fed: BTreeMap<(String, u64), u64>,
}

#[derive(Debug)]
struct Incarnation {
    token: String,
    program_conn: Option<ConnId>,
}

/// Engine-side deadline for one action sent to the authoritative page (§2.14): the page's own
/// timeout (load 10 s, other methods 5 s) plus 2 s.
#[derive(Debug, Clone)]
struct Deadline {
    at: std::time::Instant,
    instance_id: String,
    generation: u64,
}

pub const DEADLINE_LOAD: std::time::Duration = std::time::Duration::from_secs(12);
pub const DEADLINE_ACTION: std::time::Duration = std::time::Duration::from_secs(7);
/// Status of an action the authoritative renderer will never answer live (ADR 0062).
pub const LOST_STATUS: u16 = 504;
pub const LOST_MESSAGE: &str = "renderer lost before result";

/// ADR 0079: the most `outstanding` seqs a beat carries (the page's `OUTSTANDING_MAX`).
pub const OUTSTANDING_MAX: usize = 16;

/// Whether a beat's `(acceptedSeq, outstanding)` pair is consistent with its `lastAppliedSeq`
/// (review S3 of PR #9): `acceptedSeq ≥ lastAppliedSeq`, at most [`OUTSTANDING_MAX`] seqs,
/// strictly ascending, each in `(lastAppliedSeq, acceptedSeq]`. An inconsistent pair is stored
/// as neither, which gives the applied-seq rule (the same as an older page).
fn valid_progress(last_applied: u64, accepted: u64, outstanding: &[u64]) -> bool {
    accepted >= last_applied
        && outstanding.len() <= OUTSTANDING_MAX
        && outstanding.windows(2).all(|w| w[0] < w[1])
        && outstanding
            .iter()
            .all(|&s| last_applied < s && s <= accepted)
}

/// Side effects the actor performs after a state step.
#[derive(Debug, Default)]
pub struct Out {
    pub sends: Vec<(ConnId, HostDown)>,
    pub close: Vec<(ConnId, u16, String)>,
    pub log: Vec<OnAirRecord>,
    /// Results as they arrive from the authoritative page (API callers wait on these).
    pub results: Vec<PageResult>,
    /// Renderer incarnations whose process the engine must kill (superseded, §2.14).
    pub kill: Vec<u64>,
}

/// One line of `shows/<show-id>.onair.jsonl` (§2.13.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum OnAirRecord {
    Load {
        channel: String,
        instance_id: String,
        generation: u64,
        layer: u32,
        cued: bool,
        graphic_url: String,
        data_at_load: Value,
        render_characteristics: Value,
        seq: u64,
        ts: Ts,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<LoadOrigin>,
    },
    /// A channel restart rebinds every retained load to the page's new format (ADR 0141).
    /// Separate from Load so action history, checkpoints and identity are not reset on disk.
    Format {
        channel: String,
        render_characteristics: Value,
    },
    Action {
        channel: String,
        instance_id: String,
        generation: u64,
        entry: JournalEntry,
    },
    Result {
        channel: String,
        result: PageResult,
    },
    Checkpoint {
        channel: String,
        instance_id: String,
        generation: u64,
        checkpoint: CheckpointRec,
    },
    Dispose {
        channel: String,
        instance_id: String,
        generation: u64,
    },
    /// K3b: the action `seq` froze every replica and is left out of every replay (§2.13.3).
    Quarantine {
        channel: String,
        instance_id: String,
        generation: u64,
        seq: u64,
    },
}

/// Health counters for the channel.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counters {
    pub mirror_divergence: u64,
    /// A replay result whose status class differs from the committed original (§2.13.2).
    pub replay_divergence: u64,
    pub dropped_results: u64,
    pub refused_registrations: u64,
    /// ADR 0149 §5: a page's validated report that a fed checkpoint could not be restored,
    /// counted once per target restore attempt.
    #[serde(default)]
    pub checkpoint_discarded: u64,
    /// Test-only observations, enabled by the build-time M5 opt-in and harness mode.
    #[serde(skip_serializing_if = "m5_observation_disabled")]
    pub checkpoint_requested: u64,
    #[serde(skip_serializing_if = "m5_observation_disabled")]
    pub checkpoint_deferred: u64,
    #[serde(skip_serializing_if = "m5_observation_disabled")]
    pub checkpoint_recorded: u64,
}

/// A read-only view for Health and tests.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceView {
    pub instance_id: String,
    pub generation: u64,
    pub layer: u32,
    pub cued: bool,
    pub phase: Phase,
    pub current_step: Option<u64>,
    pub at_end: bool,
    pub journal_len: usize,
    pub pending: usize,
    /// The oldest live action the authoritative page has not answered (K3b's candidate).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_unanswered: Option<u64>,
    pub data: Value,
    /// Journal seqs left out of every replay: they froze every replica (K3b, §2.13.3).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub quarantined: Vec<u64>,
    /// ADR 0149 §4: the stored cuts' frontiers, newest first (at most [`CHECKPOINT_HISTORY`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checkpoint_frontiers: Vec<u64>,
}

/// What the playout engine mirrors per channel (M4-D1, ADR 0123 §13): every occupancy with its
/// committed step and phase, published through a `watch` on every committed change. Small on
/// purpose: no data, no journal, no pages.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayersView {
    pub revision: u64,
    pub last_seq: u64,
    /// An authoritative renderer is active (a program page may still be registering).
    pub active: bool,
    /// Actor-local recovery signal only; not part of the mirror's wire contract.
    #[serde(skip)]
    pub active_incarnation: Option<u64>,
    pub instances: Vec<LayerView>,
}

/// One occupancy: a layer's instance or the cue slot (`cued`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerView {
    pub layer: u32,
    pub cued: bool,
    pub instance_id: String,
    pub generation: u64,
    pub graphic_url: String,
    pub phase: Phase,
    pub current_step: Option<u64>,
    pub at_end: bool,
    pub journal_len: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<LoadOrigin>,
}

/// An action quarantined by K3b (§2.13.3): named on the On-air strip and in Health.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quarantined {
    pub instance_id: String,
    pub generation: u64,
    pub layer: u32,
    pub seq: u64,
    pub method: Method,
    /// `customAction`'s id, else the method.
    pub action: String,
    /// PLAN §2.13.3's message, e.g. "‘showMessage’ froze this graphic and was skipped".
    pub message: String,
}

pub struct ChannelState {
    channel: String,
    time: TimeSource,
    render_characteristics: Value,
    revision: u64,
    last_seq: u64,
    next_generation: u64,
    instances: BTreeMap<String, Inst>,
    conns: BTreeMap<ConnId, Conn>,
    incarnations: BTreeMap<u64, Incarnation>,
    max_inc: u64,
    active_inc: Option<u64>,
    barrier: u64,
    /// The active incarnation has no registered program page: seqs from here on are held in
    /// `backlog` and delivered to that page live, after its snapshot at `live_from − 1` (§2.14).
    live_from: Option<u64>,
    backlog: Vec<Action>,
    deadlines: BTreeMap<u64, Deadline>,
    slot_clock: Option<SlotClock>,
    /// Dispatch times of the seqs from the last [`STANDBY_APPLY_GRACE`], oldest first, and the
    /// newest seq that fell out of that window: what a live standby must have applied.
    recent: std::collections::VecDeque<(u64, std::time::Instant)>,
    settled_floor: u64,
    /// Commit times of the seqs from the last [`STANDBY_APPLY_GRACE`], oldest first (ADR 0079): a
    /// live standby may still be running one of these without being behind.
    committed: std::collections::VecDeque<(u64, std::time::Instant)>,
    pub counters: Counters,
    /// ADR 0149 §2 periodic request interval: [`CHECKPOINT_INTERVAL`] on air; the harness-only
    /// [`test_checkpoint_interval`] setting changes it for the load-frontier edge tests.
    checkpoint_interval: std::time::Duration,
}

/// Build-time opt-in for M5's integration executables. An ordinary release is built without
/// `NOPLAYOUT_M5_TEST_HOOKS=1`; setting runtime environment variables cannot enable its hooks.
/// Even an explicitly instrumented binary requires harness mode. No detector/recovery deadline
/// is affected: the sole control is the periodic checkpoint request interval.
fn m5_hooks_allowed(build: Option<&str>, harness: bool) -> bool {
    build == Some("1") && harness
}

pub fn m5_test_hooks_enabled() -> bool {
    m5_hooks_allowed(
        option_env!("NOPLAYOUT_M5_TEST_HOOKS"),
        crate::channels::harness_mode(),
    )
}

fn m5_observation_disabled(_: &u64) -> bool {
    !m5_test_hooks_enabled()
}

fn observed_checkpoint_feeds(
    enabled: bool,
    fed: &BTreeMap<(String, u64), u64>,
) -> Vec<CheckpointFeedView> {
    if !enabled {
        return Vec::new();
    }
    fed.iter()
        .map(
            |((instance_id, generation), frontier_seq)| CheckpointFeedView {
                instance_id: instance_id.clone(),
                generation: *generation,
                frontier_seq: *frontier_seq,
            },
        )
        .collect()
}

/// Test-only periodic checkpoint interval. Ignored unless the binary was explicitly compiled
/// with `NOPLAYOUT_M5_TEST_HOOKS=1` AND launched in harness mode. Zero/invalid input is ignored.
pub const ENV_CHECKPOINT_INTERVAL_MS: &str = "NOPLAYOUT_CHECKPOINT_INTERVAL_MS";
pub fn test_checkpoint_interval() -> Option<std::time::Duration> {
    if !m5_test_hooks_enabled() {
        return None;
    }
    std::env::var(ENV_CHECKPOINT_INTERVAL_MS)
        .ok()?
        .parse::<u64>()
        .ok()
        .filter(|ms| *ms > 0)
        .map(std::time::Duration::from_millis)
}

#[cfg(test)]
mod m5_hook_tests {
    #[test]
    fn checkpoint_feed_observation_is_exact_and_absent_without_opt_in() {
        let fed = std::collections::BTreeMap::from([(("probe".into(), 2), 7)]);
        assert!(super::observed_checkpoint_feeds(false, &fed).is_empty());
        let observed = super::observed_checkpoint_feeds(true, &fed);
        assert_eq!(
            serde_json::to_value(observed).unwrap(),
            serde_json::json!([
                {"instanceId":"probe", "generation":2, "frontierSeq":7}
            ])
        );
        assert_eq!(
            fed[&("probe".into(), 2)],
            7,
            "observation never changes selection state"
        );
    }
    #[test]
    fn checkpoint_hooks_require_build_time_opt_in_and_harness_mode() {
        assert!(!super::m5_hooks_allowed(None, true));
        assert!(!super::m5_hooks_allowed(Some("0"), true));
        assert!(!super::m5_hooks_allowed(Some("1"), false));
        assert!(super::m5_hooks_allowed(Some("1"), true));
    }
}

/// How long a live standby has to report a dispatched seq applied before it counts as behind
/// (§2.13.3a eligibility): the beat deadline. Pages beat `lastAppliedSeq` every 100 ms, so a
/// kill one beat after an action found a standby that had it queued "Not ready" and went
/// cold (S7a case 6 on the Mac Studio). A standby still behind after this is Not ready.
pub const STANDBY_APPLY_GRACE: std::time::Duration = std::time::Duration::from_millis(500);

/// The OGraf `renderCharacteristics` for a channel format (ADR 0111 amendment, D-050): the
/// resolution and frame rate every `load` tells the graphic. The host sizes the graphic's slot
/// from `resolution`, so a channel whose page is 3840×2160 must say 3840×2160 here.
pub fn render_characteristics(format: &noplayout_proto::Format) -> Value {
    json!({
        "resolution": {"width": format.width, "height": format.height},
        "frameRate": f64::from(format.rate_num) / f64::from(format.rate_den),
    })
}

/// 1080p59.94: the characteristics of a channel built without a format ([`ChannelState::new`]).
/// Dynamic channels start with their spec format; `set_format` covers restart/rollback (ADR 0138/0141).
pub fn default_render_characteristics() -> Value {
    render_characteristics(&noplayout_proto::Format::HD1080P5994)
}

/// Constant-time equality for launch tokens.
pub fn token_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl ChannelState {
    /// A channel whose pages render `format` (the engine's channel format, ADR 0111): every
    /// `load` carries its resolution and rate as `renderCharacteristics`.
    pub fn with_format(
        channel: impl Into<String>,
        time: TimeSource,
        format: &noplayout_proto::Format,
    ) -> Self {
        Self {
            render_characteristics: render_characteristics(format),
            ..Self::new(channel, time)
        }
    }

    pub fn new(channel: impl Into<String>, time: TimeSource) -> Self {
        Self {
            channel: channel.into(),
            time,
            render_characteristics: default_render_characteristics(),
            revision: 0,
            last_seq: 0,
            next_generation: 1,
            instances: BTreeMap::new(),
            conns: BTreeMap::new(),
            incarnations: BTreeMap::new(),
            max_inc: 0,
            active_inc: None,
            barrier: 0,
            live_from: None,
            backlog: Vec::new(),
            deadlines: BTreeMap::new(),
            slot_clock: None,
            recent: std::collections::VecDeque::new(),
            settled_floor: 0,
            committed: std::collections::VecDeque::new(),
            counters: Counters::default(),
            checkpoint_interval: test_checkpoint_interval().unwrap_or(CHECKPOINT_INTERVAL),
        }
    }

    /// The periodic checkpoint request interval this channel runs with (tests).
    pub fn checkpoint_interval(&self) -> std::time::Duration {
        self.checkpoint_interval
    }

    /// Before children start, rebind every retained load to the page's current format.
    /// Replay still issues Load with the same identity/history; rollback rebinds again (ADR 0141).
    pub(crate) fn set_format(&mut self, format: &noplayout_proto::Format) -> Out {
        let characteristics = render_characteristics(format);
        let mut out = Out::default();
        if self.render_characteristics == characteristics
            && self
                .instances
                .values()
                .all(|i| i.render_characteristics == characteristics)
        {
            return out;
        }
        self.render_characteristics = characteristics.clone();
        for inst in self.instances.values_mut() {
            inst.render_characteristics = characteristics.clone();
        }
        // A load queued behind the promotion barrier must not restore the failed format.
        for action in &mut self.backlog {
            if action.method == Method::Load {
                action.params["renderCharacteristics"] = characteristics.clone();
            }
        }
        out.log.push(OnAirRecord::Format {
            channel: self.channel.clone(),
            render_characteristics: characteristics,
        });
        out
    }

    pub fn channel(&self) -> &str {
        &self.channel
    }
    pub fn last_seq(&self) -> u64 {
        self.last_seq
    }
    /// The newest seq dispatched at least [`STANDBY_APPLY_GRACE`] before `now`.
    pub fn settled_seq(&self, now: std::time::Instant) -> u64 {
        self.recent
            .iter()
            .filter(|(_, at)| now.saturating_duration_since(*at) >= STANDBY_APPLY_GRACE)
            .map(|(s, _)| *s)
            .max()
            .unwrap_or(self.settled_floor)
    }
    pub(crate) fn note_dispatch(&mut self, seq: u64, now: std::time::Instant) {
        while let Some(&(s, at)) = self.recent.front()
            && now.saturating_duration_since(at) >= STANDBY_APPLY_GRACE
        {
            self.settled_floor = s;
            self.recent.pop_front();
        }
        self.recent.push_back((seq, now));
    }
    /// A result for `seq` was recorded at `now` (the page's, or an engine-made 504).
    pub(crate) fn note_commit(&mut self, seq: u64, now: std::time::Instant) {
        while let Some(&(_, at)) = self.committed.front()
            && now.saturating_duration_since(at) >= STANDBY_APPLY_GRACE
        {
            self.committed.pop_front();
        }
        self.committed.push_back((seq, now));
    }
    /// The seqs a live standby may still have outstanding without being behind (ADR 0079,
    /// §2.13.3a): every pending seq the authoritative page has not answered, plus every seq whose
    /// result committed less than [`STANDBY_APPLY_GRACE`] before `now`. Ascending.
    pub fn in_flight(&self, now: std::time::Instant) -> Vec<u64> {
        let mut v: Vec<u64> = self.unanswered().into_iter().map(|(seq, ..)| seq).collect();
        v.extend(
            self.committed
                .iter()
                .filter(|(_, at)| now.saturating_duration_since(*at) < STANDBY_APPLY_GRACE)
                .map(|(seq, _)| *seq),
        );
        v.sort_unstable();
        v.dedup();
        v
    }
    pub fn active_inc(&self) -> Option<u64> {
        self.active_inc
    }
    pub fn barrier(&self) -> u64 {
        self.barrier
    }
    pub fn now(&self) -> Ts {
        self.time.now()
    }

    /// The channel's output clock (from the output process's `Hello`); `None` while no output
    /// process is up, and then actions carry no `ts.slot` (§4.3).
    pub fn set_slot_clock(&mut self, clock: Option<SlotClock>) {
        self.slot_clock = clock;
    }

    /// An action's `ts`: engine time plus, with an output clock, the next slot after issue.
    fn stamp(&self) -> Ts {
        let mut ts = self.time.now();
        ts.slot = self.slot_clock.map(|c| c.slot_now());
        ts
    }

    pub fn onair_count(&self) -> usize {
        self.instances.values().filter(|i| !i.cued).count()
    }

    pub fn instances(&self) -> Vec<InstanceView> {
        self.instances
            .values()
            .map(|i| InstanceView {
                instance_id: i.id.clone(),
                generation: i.generation,
                layer: i.layer,
                cued: i.cued,
                phase: i.phase,
                current_step: i.current_step,
                at_end: i.at_end,
                journal_len: i.journal.len(),
                pending: i.pending.len(),
                first_unanswered: i.pending.iter().find(|(_, r)| r.is_none()).map(|(s, _)| *s),
                data: i.data.clone(),
                quarantined: i
                    .journal
                    .iter()
                    .filter(|e| e.entry.quarantined)
                    .map(|e| e.entry.seq)
                    .collect(),
                checkpoint_frontiers: if m5_test_hooks_enabled() {
                    i.checkpoint
                        .iter()
                        .chain(i.older_checkpoints.iter())
                        .map(|c| c.frontier_seq)
                        .collect()
                } else {
                    Vec::new()
                },
            })
            .collect()
    }

    /// The playout mirror (ADR 0123 §13): one entry per occupancy, in layer order.
    pub fn layers_view(&self) -> LayersView {
        let mut instances: Vec<LayerView> = self
            .instances
            .values()
            .map(|i| LayerView {
                layer: i.layer,
                cued: i.cued,
                instance_id: i.id.clone(),
                generation: i.generation,
                graphic_url: i.graphic_url.clone(),
                phase: i.phase,
                current_step: i.current_step,
                at_end: i.at_end,
                journal_len: i.journal.len(),
                origin: i.origin.clone(),
            })
            .collect();
        instances.sort_by_key(|i| (i.cued, i.layer));
        LayersView {
            revision: self.revision,
            last_seq: self.last_seq,
            active: self.active_inc.is_some(),
            active_incarnation: self.active_inc,
            instances,
        }
    }

    /// Cold-start restore (ADR 0122 §5): rebuild the instances a journal file holds as if their
    /// loads and actions had been dispatched here, with every committed result, then feed every
    /// registered page a fresh `Snapshot` so it rebuilds exactly as after a renderer failure
    /// (§2.13.3). Nothing is journalled: the records are already in the file being restored.
    /// An instance already holding a seeded layer (or the cue slot) is retired, as a load would.
    /// A 504 the engine made at a clean stop (R3-9) stays in the journal and is replayed.
    pub fn seed(
        &mut self,
        instances: Vec<(super::onair::RestoredInstance, ResolvedDeclaration)>,
    ) -> Out {
        let mut out = Out::default();
        if instances.is_empty() {
            return out;
        }
        for (r, recovery) in instances {
            let replaced: Vec<String> = self
                .instances
                .values()
                .filter(|i| {
                    if r.cued {
                        i.cued
                    } else {
                        !i.cued && i.layer == r.layer
                    }
                })
                .map(|i| i.id.clone())
                .collect();
            for id in replaced {
                self.drop_instance(&id, &mut out);
            }
            let mut data = r.data_at_load.clone();
            let mut current_step = None;
            let mut at_end = false;
            let mut max_seq = r.load_seq;
            let journal: Vec<Entry> = r
                .journal
                .into_iter()
                .map(|(entry, result)| {
                    max_seq = max_seq.max(entry.seq);
                    if !entry.quarantined {
                        merge_update(&mut data, entry.method, &entry.params);
                    }
                    if let Some(res) = &result
                        && res.ok()
                    {
                        match entry.method {
                            Method::PlayAction => {
                                current_step = res.current_step;
                                at_end = res.current_step.is_none();
                            }
                            Method::StopAction => {
                                current_step = None;
                                at_end = true;
                            }
                            _ => {}
                        }
                    }
                    let synthetic = result.as_ref().is_some_and(|res| {
                        res.status_code == LOST_STATUS
                            && res.status_message.as_deref() == Some(LOST_MESSAGE)
                    });
                    Entry {
                        entry,
                        result,
                        synthetic,
                    }
                })
                .collect();
            self.last_seq = self.last_seq.max(max_seq);
            self.next_generation = self.next_generation.max(r.generation + 1);
            self.instances.insert(
                r.instance_id.clone(),
                Inst {
                    id: r.instance_id,
                    generation: r.generation,
                    layer: r.layer,
                    cued: r.cued,
                    graphic_url: r.graphic_url,
                    data_at_load: r.data_at_load,
                    data,
                    render_characteristics: r.render_characteristics,
                    load_seq: r.load_seq,
                    load_ts: r.load_ts,
                    journal,
                    pending: BTreeMap::new(),
                    phase: Phase::Loaded,
                    current_step,
                    at_end,
                    checkpoint: r.checkpoint,
                    older_checkpoints: r.older_checkpoints,
                    actions_since_cut: 0,
                    cut_clock: std::time::Instant::now(),
                    awaiting_cut_since: None,
                    overdue_warned: false,
                    recovery,
                    origin: r.origin,
                },
            );
        }
        self.revision += 1;
        // Everything seeded is settled: a standby is behind only if it misses what comes next.
        self.settled_floor = self.last_seq;
        self.recent.clear();
        let cut = self.last_seq;
        // A page the backlog is still waiting for registers later and snapshots then.
        let conns: Vec<ConnId> = self.conns.keys().copied().collect();
        for conn in conns {
            let snapshot = self.snapshot_upto(cut);
            let copies = self.copies_for(&snapshot);
            let fed = Self::fed_for(&snapshot);
            if let Some(c) = self.conns.get_mut(&conn) {
                c.replay_upto = cut;
                c.synced = None;
                c.held.clear();
                c.copies = copies;
                c.fed = fed;
            }
            out.sends
                .push((conn, HostDown::Snapshot(Box::new(snapshot))));
        }
        out
    }

    /// Full journal of an instance (tests, cold restore).
    pub fn journal(&self, instance_id: &str) -> Option<Vec<JournalEntry>> {
        self.instances
            .get(instance_id)
            .map(|i| i.journal.iter().map(|e| e.entry.clone()).collect())
    }

    // ---- renderer incarnations (§2.14) ----

    /// Register a new renderer spawn; returns its `inc` (strictly increasing within the run).
    pub fn new_incarnation(&mut self, token: String) -> u64 {
        self.max_inc += 1;
        self.incarnations.insert(
            self.max_inc,
            Incarnation {
                token,
                program_conn: None,
            },
        );
        self.max_inc
    }

    /// The renderer process is gone or replaced: its pages are superseded. If it was the
    /// authoritative one, every pending seq it will never answer commits as a 504 (ADR 0062).
    pub fn remove_incarnation(&mut self, inc: u64) -> Out {
        let mut out = Out::default();
        self.incarnations.remove(&inc);
        if self.active_inc == Some(inc) {
            self.active_inc = None;
            self.live_from = None;
            self.backlog.clear();
            self.lose(|_| true, &mut out);
        }
        let gone: Vec<ConnId> = self
            .conns
            .iter()
            .filter(|(_, c)| c.inc == Some(inc))
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.conns.remove(&id);
            out.close
                .push((id, close::SUPERSEDED, "renderer superseded".into()));
        }
        out
    }

    /// Make `inc` the authoritative renderer. Records barrier `B` = last dispatched seq and
    /// takes the new active's results for still-pending `seq ≤ B` (§2.14). Pending seqs the new
    /// active only saw as replay (or not at all) can never commit from it: they commit as 504.
    pub fn promote(&mut self, inc: u64) -> Out {
        let mut out = Out::default();
        if !self.incarnations.contains_key(&inc) {
            return out;
        }
        self.active_inc = Some(inc);
        self.barrier = self.last_seq;
        self.backlog.clear();
        let conn = self.incarnations.get(&inc).and_then(|i| i.program_conn);
        let Some(conn) = conn else {
            // No program page yet (first start, cold path): it gets a snapshot at `B` and every
            // later seq live. Nothing pending before it can reach it live.
            self.lose(|_| true, &mut out);
            self.live_from = Some(self.last_seq + 1);
            return out;
        };
        self.live_from = None;
        let (held, upto) = self
            .conns
            .get_mut(&conn)
            .map(|c| (std::mem::take(&mut c.held), c.replay_upto))
            .unwrap_or_default();
        for r in held.into_values() {
            self.commit(r, false, &mut out);
        }
        self.lose(|seq| seq <= upto, &mut out);
        let now = std::time::Instant::now();
        for (seq, id, generation, method) in self.unanswered() {
            self.arm(seq, id, generation, method, now);
        }
        out
    }

    /// Pending seqs with no result yet, in seq order: `(seq, instance, generation, method)`.
    fn unanswered(&self) -> Vec<(u64, String, u64, Method)> {
        let mut v: Vec<_> = self
            .instances
            .values()
            .flat_map(|i| {
                i.pending
                    .iter()
                    .filter(|(_, r)| r.is_none())
                    .map(|(seq, _)| (*seq, i.id.clone(), i.generation, i.method_of(*seq)))
            })
            .collect();
        v.sort_by_key(|e| e.0);
        v
    }

    /// Commit a 504 "renderer lost before result" for every unanswered pending seq matching
    /// `which`, in seq order (§2.14 commit order must not depend on a result that never comes).
    fn lose(&mut self, which: impl Fn(u64) -> bool, out: &mut Out) {
        for (seq, instance_id, generation, _) in self.unanswered() {
            if which(seq) {
                self.commit(lost(seq, instance_id, generation), true, out);
            }
        }
    }

    fn arm(
        &mut self,
        seq: u64,
        instance_id: String,
        generation: u64,
        method: Method,
        now: std::time::Instant,
    ) {
        let wait = if method == Method::Load {
            DEADLINE_LOAD
        } else {
            DEADLINE_ACTION
        };
        self.deadlines.insert(
            seq,
            Deadline {
                at: now + wait,
                instance_id,
                generation,
            },
        );
    }

    /// Commit a 504 for every action the authoritative page has not answered by its deadline.
    pub fn expire(&mut self, now: std::time::Instant) -> Out {
        let mut out = Out::default();
        let due: Vec<(u64, Deadline)> = self
            .deadlines
            .iter()
            .filter(|(_, d)| d.at <= now)
            .map(|(s, d)| (*s, d.clone()))
            .collect();
        for (seq, d) in due {
            self.deadlines.remove(&seq);
            let unanswered = self
                .instances
                .get(&d.instance_id)
                .filter(|i| i.generation == d.generation)
                .is_some_and(|i| matches!(i.pending.get(&seq), Some(None)));
            if unanswered {
                tracing::warn!(seq, "no result from the authoritative page by its deadline");
                self.commit(lost(seq, d.instance_id, d.generation), true, &mut out);
            }
        }
        out
    }

    fn authoritative_conn(&self) -> Option<ConnId> {
        self.active_inc
            .and_then(|i| self.incarnations.get(&i))
            .and_then(|i| i.program_conn)
    }

    // ---- registration ----

    pub fn register(
        &mut self,
        conn: ConnId,
        loopback: bool,
        reg: &Register,
    ) -> Result<Snapshot, (u16, String)> {
        let refused = |s: &mut Self, code: u16, why: &str| {
            s.counters.refused_registrations += 1;
            Err((code, why.to_string()))
        };
        if reg.channel != self.channel {
            return refused(self, close::NO_CHANNEL, "unknown channel");
        }
        let mut inc = None;
        if reg.role == Role::Program {
            if !loopback {
                return refused(self, close::FORBIDDEN, "program role requires loopback");
            }
            let (Some(i), Some(token)) = (reg.inc, reg.token.as_deref()) else {
                return refused(
                    self,
                    close::FORBIDDEN,
                    "program role requires a launch token",
                );
            };
            let verdict = match self.incarnations.get(&i) {
                None if i <= self.max_inc => Some((close::SUPERSEDED, "superseded")),
                None => Some((close::FORBIDDEN, "unknown incarnation")),
                Some(n) if !token_eq(&n.token, token) => {
                    Some((close::FORBIDDEN, "bad launch token"))
                }
                Some(n) if n.program_conn.is_some() => {
                    Some((close::FORBIDDEN, "program already registered"))
                }
                Some(_) => None,
            };
            if let Some((code, why)) = verdict {
                return refused(self, code, why);
            }
            if let Some(n) = self.incarnations.get_mut(&i) {
                n.program_conn = Some(conn);
            }
            inc = Some(i);
        }
        // The active renderer's program page registering late: snapshot at `live_from − 1`;
        // every later seq follows live from the backlog ([`Self::flush_backlog`]).
        let cut = match (inc, self.live_from) {
            (Some(i), Some(lf)) if self.active_inc == Some(i) => lf - 1,
            _ => self.last_seq,
        };
        let snapshot = self.snapshot_upto(cut);
        let copies = self.copies_for(&snapshot);
        let fed = Self::fed_for(&snapshot);
        self.conns.insert(
            conn,
            Conn {
                role: reg.role,
                inc,
                synced: None,
                last_beat: None,
                progress: None,
                beat_at: std::time::Instant::now(),
                held: BTreeMap::new(),
                replay_upto: snapshot.last_seq,
                copies,
                diverged: false,
                refused: BTreeSet::new(),
                fed,
            },
        );
        Ok(snapshot)
    }

    /// Which checkpoint frontier each layer of `snapshot` carries (ADR 0149 §5: the only cuts a
    /// page fed it may later refuse).
    fn fed_for(snapshot: &Snapshot) -> BTreeMap<(String, u64), u64> {
        snapshot
            .layers
            .iter()
            .chain(snapshot.cued.iter())
            .filter_map(|l| {
                l.checkpoint
                    .as_ref()
                    .map(|c| ((l.instance_id.clone(), l.generation), c.frontier_seq))
            })
            .collect()
    }

    /// The per-copy fidelity records a page fed `snapshot` starts with (§2.13.3a): what it
    /// replays and which declared timers that exposes.
    fn copies_for(&self, snapshot: &Snapshot) -> BTreeMap<(String, u64), CopyRecord> {
        let mut copies = BTreeMap::new();
        for layer in snapshot.layers.iter().chain(snapshot.cued.iter()) {
            let inst = &self.instances[&layer.instance_id];
            let fidelity = if inst.recovery.declaration.checkpoint() {
                if layer.checkpoint.is_some() {
                    Fidelity::Checkpointed
                } else {
                    Fidelity::ReplayedTimed
                }
            } else {
                Fidelity::Replayed
            };
            let mut record = CopyRecord::new(
                inst.id.clone(),
                inst.generation,
                &inst.recovery,
                fidelity,
                Some(snapshot.server_now.clone()),
            );
            let mut data = layer.data_at_load.clone();
            for timer in inst.recovery.declaration.timers() {
                if timer.matches(Method::Load, &json!({}), &data) {
                    record.expose(&timer, &layer.load_ts);
                }
            }
            for entry in &layer.journal {
                if entry.quarantined {
                    continue;
                }
                merge_update(&mut data, entry.method, &entry.params);
                for timer in inst.recovery.declaration.timers() {
                    if timer.matches(entry.method, &entry.params, &data) {
                        record.expose(&timer, &entry.ts);
                    }
                }
            }
            copies.insert((inst.id.clone(), inst.generation), record);
        }
        copies
    }

    /// Right after the authoritative page's registration (same actor step): send it every seq
    /// from `live_from` on as a live `Action`, in seq order, and start their deadlines.
    pub fn flush_backlog(&mut self, conn: ConnId) -> Out {
        let mut out = Out::default();
        if self.live_from.is_none() || self.authoritative_conn() != Some(conn) {
            return out;
        }
        self.live_from = None;
        let now = std::time::Instant::now();
        for a in std::mem::take(&mut self.backlog) {
            let pending = self
                .instances
                .get(&a.instance_id)
                .filter(|i| i.generation == a.generation)
                .is_some_and(|i| i.pending.contains_key(&a.seq));
            if pending {
                self.arm(a.seq, a.instance_id.clone(), a.generation, a.method, now);
            }
            self.record_delivery(conn, &a);
            out.sends.push((conn, HostDown::Action(a)));
        }
        out
    }

    /// A refused superseded program page: the engine kills that process if it is alive.
    pub fn superseded_kill(&self, reg: &Register) -> Option<u64> {
        (reg.role == Role::Program).then_some(reg.inc).flatten()
    }

    pub fn unregister(&mut self, conn: ConnId) {
        if self.authoritative_conn() == Some(conn) && self.live_from.is_none() {
            // The active page went away but its renderer lives: a re-registration gets the
            // snapshot up to here and everything after live. Seqs it had live and never
            // answered resolve by their deadlines.
            self.live_from = Some(self.last_seq + 1);
        }
        if let Some(c) = self.conns.remove(&conn)
            && let Some(n) = c.inc.and_then(|i| self.incarnations.get_mut(&i))
            && n.program_conn == Some(conn)
        {
            n.program_conn = None;
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_upto(self.last_seq)
    }

    fn snapshot_upto(&self, cut: u64) -> Snapshot {
        self.snapshot_for(cut, &BTreeSet::new())
    }

    /// The newest stored cut of `i` that `refused` does not name (ADR 0149 §6): the newest,
    /// then the older ones, then none (the load frontier: a timed full replay).
    fn checkpoint_for<'a>(
        &self,
        i: &'a Inst,
        refused: &BTreeSet<(String, u64, u64)>,
    ) -> Option<&'a CheckpointRec> {
        i.checkpoint
            .iter()
            .chain(i.older_checkpoints.iter())
            .find(|c| !refused.contains(&(i.id.clone(), i.generation, c.frontier_seq)))
    }

    /// The channel as of `cut`: instances loaded at or before it and journal entries up to it,
    /// each layer carrying its newest cut not in `refused` (one page's refusals, ADR 0149 §6).
    fn snapshot_for(&self, cut: u64, refused: &BTreeSet<(String, u64, u64)>) -> Snapshot {
        let layer = |i: &Inst| {
            let checkpoint = self.checkpoint_for(i, refused).cloned();
            let frontier = checkpoint.as_ref().map_or(0, |c| c.frontier_seq);
            SnapshotLayer {
                layer: i.layer,
                instance_id: i.id.clone(),
                generation: i.generation,
                graphic_url: i.graphic_url.clone(),
                data_at_load: i.data_at_load.clone(),
                render_characteristics: {
                    let value = i.render_characteristics.clone();
                    #[cfg(noplayout_m5_identity)]
                    let value = crate::m5_identity::wire::characteristics(
                        value,
                        i.load_seq,
                        checkpoint.as_ref().map(|entry| entry.frontier_seq),
                    );
                    value
                },
                load_ts: i.load_ts.clone(),
                journal: i
                    .journal
                    .iter()
                    .filter(|e| e.entry.seq > frontier && e.entry.seq <= cut)
                    .map(|e| JournalEntry {
                        replay: Some(true),
                        ..e.entry.clone()
                    })
                    .collect(),
                checkpoint,
            }
        };
        let upto = |i: &&Inst| i.load_seq <= cut;
        let mut layers: Vec<_> = self
            .instances
            .values()
            .filter(upto)
            .filter(|i| !i.cued)
            .map(layer)
            .collect();
        layers.sort_by_key(|l| l.layer);
        Snapshot {
            revision: self.revision,
            last_seq: cut,
            server_now: self.time.now(),
            layers,
            cued: self
                .instances
                .values()
                .filter(upto)
                .find(|i| i.cued)
                .map(layer),
            flags: vec![],
        }
    }

    pub fn time_sync(&self) -> Out {
        let now = self.time.now();
        Out {
            sends: self
                .conns
                .keys()
                .map(|c| {
                    (
                        *c,
                        HostDown::TimeSync {
                            server_now: now.clone(),
                        },
                    )
                })
                .collect(),
            ..Out::default()
        }
    }

    // ---- commands ----

    fn target(&self, t: Target) -> Result<String, CmdError> {
        self.instances
            .values()
            .find(|i| match t {
                Target::Cued => i.cued,
                Target::Layer(l) => !i.cued && i.layer == l,
            })
            .map(|i| i.id.clone())
            .ok_or(CmdError::NoInstance(t))
    }

    fn drop_instance(&mut self, id: &str, out: &mut Out) {
        if let Some(i) = self.instances.remove(id) {
            for c in self.conns.values_mut() {
                c.copies.remove(&(i.id.clone(), i.generation));
            }
            // Its pending seqs can never commit: forget their deadlines and held copies.
            for seq in i.pending.keys() {
                self.deadlines.remove(seq);
                for c in self.conns.values_mut() {
                    c.held.remove(seq);
                }
            }
            out.log.push(OnAirRecord::Dispose {
                channel: self.channel.clone(),
                instance_id: i.id,
                generation: i.generation,
            });
        }
    }

    pub fn dispatch(&mut self, cmd: Command) -> Result<(Dispatched, Out), CmdError> {
        self.dispatch_with_recovery(cmd, ResolvedDeclaration::default())
    }

    /// Metadata comes from the engine's Library resolver, NEVER from deserialised Command.
    pub fn dispatch_with_recovery(
        &mut self,
        cmd: Command,
        recovery: ResolvedDeclaration,
    ) -> Result<(Dispatched, Out), CmdError> {
        self.dispatch_from(cmd, recovery, None)
    }

    /// `origin` names the rundown item a `Load` came from (ignored for other commands).
    pub fn dispatch_from(
        &mut self,
        cmd: Command,
        recovery: ResolvedDeclaration,
        origin: Option<LoadOrigin>,
    ) -> Result<(Dispatched, Out), CmdError> {
        let mut out = Out::default();
        let skip = |p: &mut Value, s: bool| {
            if s {
                p["skipAnimation"] = Value::Bool(true);
            }
        };
        let (id, method, params) = match cmd {
            Command::Load {
                layer,
                graphic_url,
                data,
                cued,
            } => {
                if !(1..=999).contains(&layer) {
                    return Err(CmdError::BadLayer(layer));
                }
                // The page retires what this load replaces (runtime `make`); so does the engine.
                let replaced: Vec<String> = self
                    .instances
                    .values()
                    .filter(|i| {
                        if cued {
                            i.cued
                        } else {
                            !i.cued && i.layer == layer
                        }
                    })
                    .map(|i| i.id.clone())
                    .collect();
                for r in replaced {
                    self.drop_instance(&r, &mut out);
                }
                let id = uuid::Uuid::now_v7().to_string();
                let generation = self.next_generation;
                self.next_generation += 1;
                let data = data.unwrap_or_else(|| json!({}));
                let seq = self.last_seq + 1;
                let ts = self.stamp();
                self.instances.insert(
                    id.clone(),
                    Inst {
                        id: id.clone(),
                        generation,
                        layer,
                        cued,
                        graphic_url: graphic_url.clone(),
                        data_at_load: data.clone(),
                        data: data.clone(),
                        render_characteristics: self.render_characteristics.clone(),
                        load_seq: seq,
                        load_ts: ts,
                        journal: vec![],
                        pending: BTreeMap::new(),
                        phase: Phase::Loading,
                        current_step: None,
                        at_end: false,
                        checkpoint: None,
                        older_checkpoints: vec![],
                        actions_since_cut: 0,
                        cut_clock: std::time::Instant::now(),
                        awaiting_cut_since: None,
                        overdue_warned: false,
                        recovery,
                        origin,
                    },
                );
                let params = json!({
                    "graphicUrl": graphic_url, "layer": layer, "data": data,
                    "renderCharacteristics": self.render_characteristics, "cued": cued,
                });
                (id, Method::Load, params)
            }
            Command::Play {
                target,
                delta,
                goto,
                skip_animation,
            } => {
                if delta.is_some() && goto.is_some() {
                    return Err(CmdError::BadPlay);
                }
                let id = self.target(target)?;
                let mut p = match goto {
                    Some(g) => json!({"goto": g}),
                    None => json!({"delta": delta.unwrap_or(1)}),
                };
                skip(&mut p, skip_animation);
                // A cued instance goes on air at its layer: retire whatever holds that layer.
                if target == Target::Cued {
                    let layer = self.instances[&id].layer;
                    p["layer"] = json!(layer);
                    let others: Vec<String> = self
                        .instances
                        .values()
                        .filter(|i| !i.cued && i.layer == layer)
                        .map(|i| i.id.clone())
                        .collect();
                    for o in others {
                        self.drop_instance(&o, &mut out);
                    }
                    if let Some(i) = self.instances.get_mut(&id) {
                        i.cued = false;
                    }
                }
                (id, Method::PlayAction, p)
            }
            Command::Update {
                target,
                data,
                skip_animation,
            } => {
                let id = self.target(target)?;
                if let (Some(i), Value::Object(d)) = (self.instances.get_mut(&id), &data) {
                    if !i.data.is_object() {
                        i.data = json!({});
                    }
                    for (k, v) in d {
                        i.data[k] = v.clone();
                    }
                }
                let mut p = json!({"data": data});
                skip(&mut p, skip_animation);
                (id, Method::UpdateAction, p)
            }
            Command::Stop {
                target,
                skip_animation,
            } => {
                let id = self.target(target)?;
                let mut p = json!({});
                skip(&mut p, skip_animation);
                (id, Method::StopAction, p)
            }
            Command::Custom {
                target,
                id: action,
                payload,
                skip_animation,
            } => {
                let id = self.target(target)?;
                let mut p = json!({"id": action, "payload": payload.unwrap_or_else(|| json!({}))});
                skip(&mut p, skip_animation);
                (id, Method::CustomAction, p)
            }
            Command::Dispose { target } => (self.target(target)?, Method::Dispose, json!({})),
        };
        self.last_seq += 1;
        self.revision += 1;
        let seq = self.last_seq;
        self.note_dispatch(seq, std::time::Instant::now());
        let ts = if method == Method::Load {
            self.instances[&id].load_ts.clone()
        } else {
            self.stamp()
        };
        let inst = self.instances.get_mut(&id).expect("target resolved above");
        let generation = inst.generation;
        let entry = JournalEntry {
            seq,
            ts: ts.clone(),
            method,
            params: params.clone(),
            quarantined: false,
            replay: None,
        };
        inst.pending.insert(seq, None);
        match method {
            Method::Load => out.log.push(OnAirRecord::Load {
                channel: self.channel.clone(),
                instance_id: id.clone(),
                generation,
                layer: inst.layer,
                cued: inst.cued,
                graphic_url: inst.graphic_url.clone(),
                data_at_load: inst.data_at_load.clone(),
                render_characteristics: inst.render_characteristics.clone(),
                seq,
                ts: ts.clone(),
                origin: inst.origin.clone(),
            }),
            Method::Dispose => {}
            _ => {
                inst.journal.push(Entry {
                    entry: entry.clone(),
                    result: None,
                    synthetic: false,
                });
                inst.actions_since_cut = inst.actions_since_cut.saturating_add(1);
                out.log.push(OnAirRecord::Action {
                    channel: self.channel.clone(),
                    instance_id: id.clone(),
                    generation,
                    entry,
                });
            }
        }
        let slot = ts.slot.clone();
        let action = HostDown::Action(Action {
            revision: self.revision,
            seq,
            ts,
            instance_id: id.clone(),
            generation,
            method,
            params,
        });
        if let HostDown::Action(a) = &action {
            for conn in self.conns.keys().copied().collect::<Vec<_>>() {
                self.record_delivery(conn, a);
            }
        }
        out.sends
            .extend(self.conns.keys().map(|c| (*c, action.clone())));
        if self.live_from.is_some()
            && let HostDown::Action(a) = &action
        {
            // The active renderer's program page has not registered yet: deliver it live then.
            self.backlog.push(a.clone());
        } else if self.authoritative_conn().is_some() {
            self.arm(
                seq,
                id.clone(),
                generation,
                method,
                std::time::Instant::now(),
            );
        }
        if method == Method::Dispose {
            self.drop_instance(&id, &mut out);
        }
        Ok((
            Dispatched {
                seq,
                instance_id: id,
                generation,
                slot,
            },
            out,
        ))
    }

    /// A page fed an action live holds it in real time. Only a live `load` creates a `live`
    /// record; exposure is computed once, from the replayed part, at registration (§2.13.3a):
    /// a timer first started by a live action after the rebuild runs in real time in this
    /// copy too, so it is not exposed.
    fn record_delivery(&mut self, conn: ConnId, a: &Action) {
        if a.method != Method::Load {
            return;
        }
        let Some(i) = self
            .instances
            .get(&a.instance_id)
            .filter(|i| i.generation == a.generation)
        else {
            return;
        };
        let Some(c) = self.conns.get_mut(&conn) else {
            return;
        };
        c.copies.insert(
            (i.id.clone(), i.generation),
            CopyRecord::new(
                i.id.clone(),
                i.generation,
                &i.recovery,
                Fidelity::Live,
                None,
            ),
        );
    }

    /// K3b (§2.13.1, §2.13.3): the live action `seq` froze every replica. Mark it
    /// `quarantined` (journal and on-air log): every later snapshot, cold restore included,
    /// leaves it out. `None` when `seq` is no journalled, unquarantined action.
    pub fn quarantine(&mut self, seq: u64) -> (Option<Quarantined>, Out) {
        let mut out = Out::default();
        let Some(inst) = self
            .instances
            .values_mut()
            .find(|i| i.journal.iter().any(|e| e.entry.seq == seq))
        else {
            return (None, out);
        };
        let Some(e) = inst
            .journal
            .iter_mut()
            .find(|e| e.entry.seq == seq && !e.entry.quarantined)
        else {
            return (None, out);
        };
        e.entry.quarantined = true;
        let action = match e.entry.method {
            Method::CustomAction => e.entry.params["id"]
                .as_str()
                .unwrap_or("customAction")
                .to_owned(),
            m => serde_json::to_value(m)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default(),
        };
        out.log.push(OnAirRecord::Quarantine {
            channel: self.channel.clone(),
            instance_id: inst.id.clone(),
            generation: inst.generation,
            seq,
        });
        let q = Quarantined {
            instance_id: inst.id.clone(),
            generation: inst.generation,
            layer: inst.layer,
            seq,
            method: e.entry.method,
            message: format!("‘{action}’ froze this graphic and was skipped"),
            action,
        };
        (Some(q), out)
    }

    /// Ask the authoritative page for a quiescent checkpoint (declared instances only, §2.13.4).
    pub fn request_checkpoint(&mut self, instance_id: &str) -> Out {
        self.request_checkpoint_at(instance_id, std::time::Instant::now())
    }

    fn request_checkpoint_at(&mut self, instance_id: &str, now: std::time::Instant) -> Out {
        let mut out = Out::default();
        if let (Some(c), Some(i)) = (
            self.authoritative_conn(),
            self.instances.get_mut(instance_id),
        ) {
            if !i.recovery.declaration.checkpoint() {
                return out;
            }
            i.actions_since_cut = 0;
            i.cut_clock = now;
            i.awaiting_cut_since.get_or_insert(now);
            if m5_test_hooks_enabled() {
                self.counters.checkpoint_requested += 1;
            }
            out.sends.push((
                c,
                HostDown::Checkpoint {
                    instance_id: i.id.clone(),
                    generation: i.generation,
                },
            ));
        }
        out
    }

    /// ADR 0149 §2: ask each declared, loaded instance for a cut every [`CHECKPOINT_INTERVAL`]
    /// since its last request or [`CHECKPOINT_ACTIONS`] since its last cut; one request is
    /// outstanding at a time (the page retries at its own quiescent boundary), re-asked at the
    /// next interval; a request unanswered for [`CHECKPOINT_OVERDUE`] is warned once. Never
    /// holds a live action.
    pub fn schedule_checkpoints(&mut self, now: std::time::Instant) -> Out {
        let mut out = Out::default();
        if self.authoritative_conn().is_none() {
            return out;
        }
        let due: Vec<String> = self
            .instances
            .values()
            .filter(|i| i.recovery.declaration.checkpoint() && i.phase == Phase::Loaded)
            .filter(|i| {
                i.actions_since_cut >= CHECKPOINT_ACTIONS
                    || now.saturating_duration_since(i.cut_clock) >= self.checkpoint_interval
            })
            .map(|i| i.id.clone())
            .collect();
        for id in due {
            let o = self.request_checkpoint_at(&id, now);
            out.sends.extend(o.sends);
        }
        for i in self.instances.values_mut() {
            if let Some(since) = i.awaiting_cut_since
                && !i.overdue_warned
                && now.saturating_duration_since(since) >= CHECKPOINT_OVERDUE
            {
                i.overdue_warned = true;
                tracing::warn!(
                    channel = %self.channel, instance = %i.id, generation = i.generation,
                    "checkpoint overdue: no cut for {} s", CHECKPOINT_OVERDUE.as_secs()
                );
            }
        }
        out
    }

    /// ADR 0149 §3: a cut is recorded only when it is the authoritative page's, for a declared
    /// loaded instance, its frontier is that instance's load or one of its own journaled actions
    /// with every action of the instance up to it committed, its timestamp lies in the instance's
    /// life, and its state is bounded. Returns whether it was recorded.
    fn record_checkpoint(
        &mut self,
        instance_id: &str,
        generation: u64,
        frontier_seq: u64,
        cut_ts: Ts,
        state: Value,
        out: &mut Out,
    ) -> bool {
        let now_us = self.time.now().utc_us;
        let Some(i) = self
            .instances
            .get_mut(instance_id)
            .filter(|i| i.generation == generation)
        else {
            return false;
        };
        // ADR 0149 §3: every action of this instance dispatched BEFORE the frontier has a settled
        // result here (a lower pending call would duplicate or lose effects). The frontier action
        // itself is attested by the page: on its ordered socket its result precedes the cut.
        let settled_before = |i: &Inst, seq: u64| {
            i.journal
                .iter()
                .filter(|e| e.entry.seq < seq)
                .all(|e| e.result.is_some() || e.entry.quarantined)
        };
        let own_frontier =
            frontier_seq == i.load_seq || i.journal.iter().any(|e| e.entry.seq == frontier_seq);
        let bounded = serde_json::to_vec(&state)
            .map(|b| b.len() <= CHECKPOINT_STATE_MAX_BYTES)
            .unwrap_or(false);
        if !(i.recovery.declaration.checkpoint()
            && i.phase != Phase::LoadFailed
            && own_frontier
            && settled_before(i, frontier_seq)
            && cut_ts.utc_us >= i.load_ts.utc_us
            && cut_ts.utc_us <= now_us + 5_000_000
            && bounded)
        {
            tracing::warn!(
                channel = %self.channel, instance = %instance_id, generation, frontier_seq,
                "checkpoint refused: not a settled cut of this instance"
            );
            return false;
        }
        let cp = CheckpointRec {
            state,
            frontier_seq,
            cut_ts,
        };
        if let Some(newest) = i.checkpoint.replace(cp.clone()) {
            i.older_checkpoints.insert(0, newest);
            i.older_checkpoints.truncate(CHECKPOINT_HISTORY - 1);
        }
        // The interval runs from the last REQUEST (a cut only follows one, so this asks at least
        // every CHECKPOINT_INTERVAL after a cut); the action count runs from the cut itself.
        i.actions_since_cut = 0;
        i.awaiting_cut_since = None;
        i.overdue_warned = false;
        if m5_test_hooks_enabled() {
            self.counters.checkpoint_recorded += 1;
        }
        out.log.push(OnAirRecord::Checkpoint {
            channel: self.channel.clone(),
            instance_id: instance_id.to_owned(),
            generation,
            checkpoint: cp,
        });
        true
    }

    /// ADR 0149 §5/§6: a page's report that it could not restore a fed cut. Valid only when it
    /// names exactly the cut this connection's snapshot carried; then that cut is excluded for
    /// THIS page, counted once, and the page gets the same snapshot cut again with the next older
    /// checkpoint, or none (the load frontier). Stored records and other pages are untouched.
    fn refuse_checkpoint(
        &mut self,
        conn: ConnId,
        instance_id: &str,
        generation: u64,
        frontier_seq: u64,
        reason_code: &str,
        out: &mut Out,
    ) {
        let fed = self
            .conns
            .get(&conn)
            .and_then(|c| c.fed.get(&(instance_id.to_owned(), generation)).copied());
        if fed != Some(frontier_seq) {
            tracing::warn!(
                channel = %self.channel, conn, instance = %instance_id, generation, frontier_seq,
                reason_code, "checkpoint refusal ignored: not the cut this page was fed"
            );
            return;
        }
        self.counters.checkpoint_discarded += 1;
        tracing::warn!(
            channel = %self.channel, conn, instance = %instance_id, generation, frontier_seq,
            reason_code, "checkpoint discarded for this page; sending the next older cut"
        );
        let Some(c) = self.conns.get_mut(&conn) else {
            return;
        };
        c.refused
            .insert((instance_id.to_owned(), generation, frontier_seq));
        let cut = c.replay_upto;
        let refused = c.refused.clone();
        let snapshot = self.snapshot_for(cut, &refused);
        let copies = self.copies_for(&snapshot);
        let fed = Self::fed_for(&snapshot);
        if let Some(c) = self.conns.get_mut(&conn) {
            c.copies = copies;
            c.fed = fed;
            c.synced = None;
        }
        out.sends
            .push((conn, HostDown::Snapshot(Box::new(snapshot))));
    }

    // ---- page messages ----

    pub fn page(&mut self, conn: ConnId, msg: HostUp) -> Out {
        let mut out = Out::default();
        let authoritative = self.authoritative_conn() == Some(conn);
        let Some(role) = self.conns.get(&conn).map(|c| c.role) else {
            return out;
        };
        match msg {
            HostUp::Register(_) => {}
            HostUp::Beat {
                n,
                lag_ms,
                last_applied_seq,
                accepted_seq,
                outstanding,
                ..
            } => {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.last_beat = Some((n, lag_ms, last_applied_seq));
                    // Both fields or neither (ADR 0079); a beat with one of them is an older rule,
                    // and an inconsistent pair is treated as neither too (`valid_progress`).
                    c.progress = accepted_seq
                        .zip(outstanding)
                        .filter(|(a, o)| valid_progress(last_applied_seq, *a, o));
                    c.beat_at = std::time::Instant::now();
                }
            }
            HostUp::Synced { seq } => {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.synced = Some(seq);
                }
            }
            HostUp::PageError { text } => {
                tracing::warn!(channel = %self.channel, ?role, "page error: {text}");
            }
            HostUp::CheckpointDeferred { .. } => {
                if authoritative && m5_test_hooks_enabled() {
                    self.counters.checkpoint_deferred += 1;
                }
            }
            HostUp::CheckpointResult {
                instance_id,
                generation,
                frontier_seq,
                cut_ts,
                state,
            } => {
                if !authoritative {
                    return out;
                }
                self.record_checkpoint(
                    &instance_id,
                    generation,
                    frontier_seq,
                    cut_ts,
                    state,
                    &mut out,
                );
            }
            HostUp::CheckpointRefused {
                instance_id,
                generation,
                frontier_seq,
                reason_code,
            } => {
                self.refuse_checkpoint(
                    conn,
                    &instance_id,
                    generation,
                    frontier_seq,
                    &reason_code,
                    &mut out,
                );
            }
            HostUp::Result(r) => {
                let before = (
                    self.counters.replay_divergence,
                    self.counters.mirror_divergence,
                );
                // Replay if the page says so or if the engine fed it this seq as replay.
                let replay = r.replay
                    || self
                        .conns
                        .get(&conn)
                        .is_some_and(|c| r.seq <= c.replay_upto);
                if replay {
                    // Replay results never commit; they are only compared (§2.14, §2.13.2).
                    self.compare_replay(&r);
                } else if authoritative && self.is_committed(&r) {
                    // A promoted standby answering a seq the old active already committed:
                    // compare, don't count it as dropped (A4).
                    self.compare_mirror(&r);
                } else if authoritative {
                    self.commit(r, false, &mut out);
                } else if role == Role::Program {
                    // Standby: keep results for pending seqs, for promotion; compare otherwise.
                    let pending = self
                        .instances
                        .get(&r.instance_id)
                        .filter(|i| i.generation == r.generation)
                        .is_some_and(|i| i.pending.contains_key(&r.seq));
                    if pending {
                        if let Some(c) = self.conns.get_mut(&conn) {
                            c.held.insert(r.seq, r);
                        }
                    } else {
                        self.compare_mirror(&r);
                    }
                } else {
                    self.compare_mirror(&r);
                }
                if before
                    != (
                        self.counters.replay_divergence,
                        self.counters.mirror_divergence,
                    )
                    && let Some(c) = self.conns.get_mut(&conn)
                {
                    c.diverged = true;
                }
            }
        }
        out
    }

    /// The seq already left `pending` with a real (not engine-synthesised) committed result in
    /// this live generation. A late answer after a synthesised 504 stays a dropped result.
    fn is_committed(&self, r: &PageResult) -> bool {
        self.instances
            .get(&r.instance_id)
            .filter(|i| i.generation == r.generation && !i.pending.contains_key(&r.seq))
            .is_some_and(|_| {
                self.committed(r)
                    .is_some_and(|e| e.result.is_some() && !e.synthetic)
            })
    }

    fn committed(&self, r: &PageResult) -> Option<&Entry> {
        self.instances
            .get(&r.instance_id)
            .filter(|i| i.generation == r.generation)
            .and_then(|i| i.journal.iter().find(|e| e.entry.seq == r.seq))
            .filter(|e| e.result.is_some())
    }

    /// A replay result against the journal's committed result: a status-class mismatch is a
    /// `replay_divergence`. An engine-synthesised result (renderer lost, deadline) is not the
    /// graphic's answer, so there is nothing to compare it with.
    fn compare_replay(&mut self, r: &PageResult) {
        if let Some(e) = self.committed(r)
            && !e.synthetic
            && e.result.as_ref().is_some_and(|c| c.class() != r.class())
        {
            self.counters.replay_divergence += 1;
        }
    }

    /// A mirror's (standby, preview, web page) result against the committed one (§4.3
    /// `mirror_divergence`). An engine-synthesised commit (renderer lost, deadline) is not the
    /// graphic's answer, so there is nothing to compare it with (as `compare_replay`). The
    /// status class always counts. `currentStep` counts for a step result (play/stop) only when
    /// no later step action on the same instance overlaps it: OGraf graphics report the step
    /// that was set last before their animation finished, so with two steps in flight the active
    /// and a slower mirror legitimately answer the earlier seq with different steps (review
    /// R-D2 #4). "Overlaps" is read at compare time: a later step entry in the instance's
    /// journal, which covers every step dispatched before this seq committed and, conservatively,
    /// one dispatched between the commit and the mirror's answer.
    fn compare_mirror(&mut self, r: &PageResult) {
        let Some(e) = self.committed(r) else {
            return;
        };
        if e.synthetic {
            return;
        }
        let Some(c) = e.result.as_ref() else {
            return;
        };
        let is_step = |m: Method| matches!(m, Method::PlayAction | Method::StopAction);
        let step_result = is_step(e.entry.method);
        let overlapped = step_result
            && self
                .instances
                .get(&r.instance_id)
                .filter(|i| i.generation == r.generation)
                .is_some_and(|i| {
                    i.journal
                        .iter()
                        .any(|x| x.entry.seq > r.seq && is_step(x.entry.method))
                });
        if c.class() != r.class() || (!overlapped && c.current_step != r.current_step) {
            self.counters.mirror_divergence += 1;
        }
    }

    /// Record an authoritative (or engine-synthesised) result; update engine state only in seq
    /// order per instance. A committed seq is pruned from every standby's `held` map.
    fn commit(&mut self, r: PageResult, synthetic: bool, out: &mut Out) {
        let seq = r.seq;
        self.deadlines.remove(&seq);
        let Some(i) = self
            .instances
            .get_mut(&r.instance_id)
            .filter(|i| i.generation == r.generation)
        else {
            tracing::debug!(seq = r.seq, "result for a gone generation: discarded");
            self.counters.dropped_results += 1;
            return;
        };
        match i.pending.get_mut(&r.seq) {
            Some(slot @ None) => *slot = Some(r.clone()),
            _ => {
                self.counters.dropped_results += 1;
                return;
            }
        }
        if let Some(e) = i.journal.iter_mut().find(|e| e.entry.seq == r.seq) {
            e.result = Some(r.clone());
            e.synthetic = synthetic;
        }
        self.note_commit(seq, std::time::Instant::now());
        let i = self
            .instances
            .get_mut(&r.instance_id)
            .expect("checked above");
        out.results.push(r.clone());
        out.log.push(OnAirRecord::Result {
            channel: self.channel.clone(),
            result: r,
        });
        while let Some(entry) = i.pending.first_entry() {
            let Some(res) = entry.get().clone() else {
                break;
            };
            let seq = *entry.key();
            entry.remove();
            let method = i.method_of(seq);
            match method {
                Method::Load => {
                    i.phase = if res.ok() {
                        Phase::Loaded
                    } else {
                        Phase::LoadFailed
                    }
                }
                Method::PlayAction if res.ok() => {
                    i.current_step = res.current_step;
                    // O7: `currentStep: undefined` means "at end".
                    i.at_end = res.current_step.is_none();
                }
                Method::StopAction if res.ok() => {
                    i.current_step = None;
                    i.at_end = true;
                }
                _ => {}
            }
        }
        // A4: the active committed `seq`; a standby's copy is no longer needed for promotion.
        for c in self.conns.values_mut() {
            c.held.remove(&seq);
        }
    }

    /// Pages registered on this channel, with their last beat, for Health.
    pub fn pages(&self) -> Vec<PageView> {
        self.conns
            .iter()
            .map(|(conn_id, c)| PageView {
                conn_id: *conn_id,
                diverged: c.diverged,
                recovery: c.copies.values().cloned().collect(),
                role: c.role,
                inc: c.inc,
                synced_seq: c.synced,
                last_beat: c.last_beat.map(|b| b.0),
                lag_ms: c.last_beat.map(|b| b.1),
                last_applied_seq: c.last_beat.map(|b| b.2),
                accepted_seq: c.progress.as_ref().map(|p| p.0),
                outstanding: c.progress.as_ref().map(|p| p.1.clone()),
                beat_age_ms: c.beat_at.elapsed().as_millis() as u64,
                held: c.held.len(),
                checkpoint_feeds: observed_checkpoint_feeds(m5_test_hooks_enabled(), &c.fed),
            })
            .collect()
    }
}

fn merge_update(data: &mut Value, method: Method, params: &Value) {
    if method == Method::UpdateAction
        && let Some(update) = params["data"].as_object()
    {
        if !data.is_object() {
            *data = json!({});
        }
        for (key, value) in update {
            data[key] = value.clone();
        }
    }
}

impl Inst {
    fn method_of(&self, seq: u64) -> Method {
        if seq == self.load_seq {
            Method::Load
        } else {
            self.journal
                .iter()
                .find(|e| e.entry.seq == seq)
                .map_or(Method::Dispose, |e| e.entry.method)
        }
    }
}

/// The committed failure for an action the authoritative renderer will never answer live.
fn lost(seq: u64, instance_id: String, generation: u64) -> PageResult {
    PageResult {
        seq,
        instance_id,
        generation,
        status_code: LOST_STATUS,
        status_message: Some(LOST_MESSAGE.into()),
        current_step: None,
        payload: None,
        replay: false,
    }
}

/// Read-only observation of the existing refusal-validation map, not a new recovery record.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointFeedView {
    pub instance_id: String,
    pub generation: u64,
    pub frontier_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageView {
    pub conn_id: ConnId,
    pub diverged: bool,
    pub recovery: Vec<CopyRecord>,
    pub role: Role,
    pub inc: Option<u64>,
    pub synced_seq: Option<u64>,
    pub last_beat: Option<u64>,
    pub lag_ms: Option<f64>,
    pub last_applied_seq: Option<u64>,
    /// ADR 0079: the last beat's `acceptedSeq` and `outstanding` seqs, when it carried them (both
    /// or neither). `acceptedSeq` is the contiguous seq the page has accepted live; `outstanding`
    /// the ones in `(lastAppliedSeq, acceptedSeq]` whose method has not resolved. An inconsistent
    /// pair (more than 16, not ascending, a seq outside `(lastAppliedSeq, acceptedSeq]`, or
    /// `acceptedSeq < lastAppliedSeq`) is stored as neither.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accepted_seq: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outstanding: Option<Vec<u64>>,
    /// Milliseconds since this page last beat (or registered).
    pub beat_age_ms: u64,
    /// A standby program page's results kept for promotion (pruned as the active commits).
    pub held: usize,
    /// LAST snapshot's actual checkpoint identities. Omitted without the build/harness opt-in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checkpoint_feeds: Vec<CheckpointFeedView>,
}
