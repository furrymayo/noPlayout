//! The one `Playout` actor (ADR 0122, ADR 0123): owns the open show, its files, the per-channel
//! cue state, the instance → item map and the event stream. It serializes edits and ops, awaits
//! host-bus *dispatch* only (never a page result or a channel lifecycle step inside its loop),
//! and learns instance phase and step from the bus's `LayersView` watch, the single source of
//! truth (§2.14). Show file I/O runs on blocking threads; the autosave write posts its outcome
//! back as a message.

#[path = "link_edits.rs"]
mod link_edits;
#[path = "link_runtime.rs"]
mod link_runtime;
#[path = "media_runtime.rs"]
pub(super) mod media_runtime;
#[path = "variables.rs"]
pub(super) mod variables;
use super::effective::{NoMedia, effective_data};
use super::error::{ErrorKind, FieldError, PlayoutError, wording};
use super::events::*;
use super::files::{ShowFiles, ShowSummary};
use super::graphics::{GraphicError, GraphicSource, ResolvedGraphic};
use super::restore::RestoreOffer;
use super::{ActionTarget, ChannelGate, Config, CueOverride, Direction, PlayoutOptions, Selector};
use crate::health::{
    PlayoutAutosaveHealth, PlayoutHealth, PlayoutInstanceHealth, PlayoutShowHealth,
    PlayoutWarningTone, RefusedShowFile, UnknownTakeId,
};
use crate::hostbus::onair::{self, OnAirLog, RestoredInstance};
use crate::hostbus::state::{
    CmdError, Command, Dispatched, LayerView, LayersView, LoadOrigin, OnAirRecord, Phase,
    Target as BusTarget,
};
use crate::hostbus::wire::PageResult;
use crate::hostbus::{BusError, HostBus};
use crate::show::{Change, ChangeKind, Edit, GraphicRef, Rundown, RundownItem, Show};
use media_runtime::{FetchKind, FetchResult, MediaEntry, MediaList, MediaRefreshOutcome};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;
// The actor's timers run on tokio's clock: identical to the system clock at runtime, and
// controllable in paused-time tests (a std `Instant` would let real load fire a debounce early).
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::time::Instant;
use uuid::Uuid;

/// Autosave: this long after the last committed edit (ADR 0122 §2).
pub const AUTOSAVE_DEBOUNCE: Duration = Duration::from_secs(1);
/// A failed save is retried this often; the edit is never lost.
pub const AUTOSAVE_RETRY: Duration = Duration::from_secs(5);
/// Live update: changed keys are merged and sent this long after the last edit (PLAN §2.7).
pub const LIVE_UPDATE_DEBOUNCE: Duration = Duration::from_millis(150);
/// OUT: `dispose` follows the stop's result, or this long after it (PLAN §2.7).
pub const OUT_DISPOSE_FALLBACK: Duration = Duration::from_secs(5);
/// Health warns above this many journal entries for one instance (PLAN §2.13.2).
pub const JOURNAL_WARN_ENTRIES: usize = 50_000;
/// Provisional replay rate for the §2.13.2 warning. TODO(M6): take the measured S7 replay
/// rate (STATUS.md).
const REPLAY_ENTRIES_PER_SECOND: usize = 5_500;
/// A host-bus dispatch (mailbox + reply) that takes longer than this is reported, not waited.
const BUS_TIMEOUT: Duration = Duration::from_secs(5);
/// Seeding a channel from its journal resolves recovery metadata per instance; bounded too.
const SEED_TIMEOUT: Duration = Duration::from_secs(30);
/// Unknown Take IDs kept for Health (UI.md §2.7 "listed in Health").
const UNKNOWN_TAKE_IDS_KEPT: usize = 20;
/// The reserved test-pattern layer (ADR 0092, ADR 0108).
const RESERVED_LAYER: u32 = crate::testpattern::LAYER;

pub(super) type Reply<T> = oneshot::Sender<Result<T, PlayoutError>>;

/// What a dispatched action answers with: its identity on the bus and the page's result when
/// it arrives (E decides whether to await it, with a timeout).
#[derive(Debug)]
pub struct ActionOutcome {
    pub channel: String,
    pub dispatched: Dispatched,
    pub renderer: RendererState,
    pub result: oneshot::Receiver<PageResult>,
}

#[derive(Debug)]
pub struct CueOutcome {
    pub item_id: Uuid,
    pub take_id: u16,
    pub channel: String,
    pub layer: u32,
    /// A fresh preload was dispatched (`false`: the same item was already cued unchanged).
    pub preloaded: bool,
    pub load: Option<ActionOutcome>,
}

#[derive(Debug)]
pub struct TakeOutcome {
    pub item_id: Uuid,
    pub take_id: u16,
    pub channel: String,
    pub layer: u32,
    /// The preload was used (`false`: loaded then played).
    pub from_preload: bool,
    pub play: ActionOutcome,
    /// The selection after the take (D-007: unchanged unless `afterTakeSelectNext`).
    pub selected: Option<Uuid>,
}

/// A Take ID key (`takeIdKeys[]`, UI.md §2.7): the cue, plus the take for `cueAndTake`.
#[derive(Debug)]
pub struct KeyOutcome {
    pub take_id: u16,
    pub cue: CueOutcome,
    pub take: Option<TakeOutcome>,
}

#[derive(Debug)]
pub struct AdvanceOutcome {
    pub take: TakeOutcome,
    /// The item cued next, or why none was (kind Conflict at the last item).
    pub advanced: Result<Uuid, PlayoutError>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreOutcome {
    pub accepted: bool,
    /// Channels seeded and how many instances each now holds.
    pub restored: Vec<(String, usize)>,
    /// Channels in the journal that were not running.
    pub skipped: Vec<String>,
    /// Channels that could not be seeded, with a plain note; their records stay live in the
    /// journal and are offered again at the next start.
    pub failed: Vec<(String, String)>,
}

/// CLEAR ALL's answer: every channel is attempted; the ones that refused are listed.
#[derive(Debug)]
pub struct ClearOutcome {
    pub actions: Vec<ActionOutcome>,
    /// Channels whose clear failed, with a plain note.
    pub failed: Vec<(String, String)>,
}

/// The occupancy an OGraf Server API call expects on a layer (`graphicInstanceId` and its
/// generation, decision 15): a mismatch is refused before anything is sent.
pub type Expect = Option<(String, u64)>;

/// Which page result the relay task waits for and what the actor does when it lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    Plain,
    /// OUT's stop: dispose follows the result or the 5 s fallback.
    OutStop,
}

pub(super) enum Msg {
    Variables(variables::Request),
    Links(link_edits::Request),
    ListShows(Reply<Vec<ShowSummary>>),
    NewShow(String, Reply<ShowInfo>),
    OpenShow(Uuid, Reply<ShowInfo>),
    SaveAs(String, Reply<ShowInfo>),
    Document(Reply<Show>),
    PreviewRenumber(crate::show::Renumber, Reply<crate::show::RenumberPreview>),
    Edit(Edit, Reply<Change>),
    EditData(Uuid, String, Option<Value>, Reply<Change>),
    EditDataMany(Uuid, Vec<(String, Option<Value>)>, Reply<Change>),
    Undo(Reply<Change>),
    Redo(Reply<Change>),
    UpdateNow(Uuid, Reply<Vec<ActionOutcome>>),
    DiscardPending(Uuid, Reply<Change>),
    Cue(Uuid, Option<crate::show::Target>, Reply<CueOutcome>),
    Take(Selector, Reply<TakeOutcome>),
    TakeAndAdvance(Selector, Reply<AdvanceOutcome>),
    NextStep(Option<Selector>, Reply<ActionOutcome>),
    Out(Option<Selector>, Reply<ActionOutcome>),
    ClearLayer(Option<(String, u32)>, Reply<Vec<ActionOutcome>>),
    ClearAll(Reply<ClearOutcome>),
    TakeIdCue(u16, Option<crate::show::Target>, Reply<CueOutcome>),
    /// Package R (ADR 0127 §5): a partial override, the item fills the missing half.
    TakeIdCueAt(u16, CueOverride, Reply<CueOutcome>),
    TakeIdTake(u16, Option<CueOverride>, Reply<TakeOutcome>),
    /// Package R: `CUE` with no arguments.
    CueSelected(Reply<CueOutcome>),
    /// Package R: `UP` / `DOWN`.
    SelectAdjacent(Direction, Reply<CueOutcome>),
    /// Package R: OUT by channel and layer (`CLFB fb:layer`, `LAYEROFF`).
    OutLayer(String, u32, Reply<ActionOutcome>),
    TakeIdNextStep(u16, Reply<ActionOutcome>),
    TakeIdOut(u16, Reply<ActionOutcome>),
    TakeIdAction(u16, String, Option<Value>, Reply<ActionOutcome>),
    TakeIdKey(String, Reply<KeyOutcome>),
    CustomAction(ActionTarget, String, Option<Value>, Reply<ActionOutcome>),
    InstanceLoad {
        channel: String,
        layer: u32,
        graphic_id: String,
        data: Option<Value>,
        reply: Reply<ActionOutcome>,
    },
    InstanceUpdate {
        channel: String,
        layer: u32,
        data: Value,
        expect: Expect,
        reply: Reply<ActionOutcome>,
    },
    InstancePlay {
        channel: String,
        layer: u32,
        delta: Option<i64>,
        goto: Option<u64>,
        skip_animation: bool,
        expect: Expect,
        reply: Reply<ActionOutcome>,
    },
    InstanceStop {
        channel: String,
        layer: u32,
        skip_animation: bool,
        expect: Expect,
        reply: Reply<ActionOutcome>,
    },
    InstanceCustomAction {
        channel: String,
        layer: u32,
        action_id: String,
        payload: Option<Value>,
        expect: Expect,
        reply: Reply<ActionOutcome>,
    },
    InstanceClear {
        channel: String,
        layer: Option<u32>,
        expect: Expect,
        reply: Reply<Vec<ActionOutcome>>,
    },
    GraphicInUse(String, Reply<bool>),
    /// Pinned-link images (ADR 0177 §8).
    MediaList(Reply<MediaList>),
    MediaRefresh(Option<String>, Reply<MediaRefreshOutcome>),
    MediaUsePrevious(String, Reply<MediaEntry>),
    /// The settings list `media.lanImageHosts` changed (§5).
    SetLanImageHosts(Vec<String>),
    RestoreOffer(Reply<Option<RestoreOffer>>),
    Restore(bool, Reply<RestoreOutcome>),
    Snapshot(Reply<PlayoutSnapshot>),
    /// Write the show now (`POST /api/v1/shows/save`, M4-E); the write still completes by
    /// `SaveDone`, so the reply is the autosave status at the moment the write started.
    SaveNow(Reply<AutosaveStatus>),
    SetOptions(PlayoutOptions),
    /// Flush and stop; answers the journal writer's thread so the engine can join it.
    Shutdown(oneshot::Sender<Option<std::thread::JoinHandle<()>>>),
    /// Tests: make every dispatch on this channel fail (a bus that does not answer).
    #[cfg(test)]
    TestFailDispatch(Option<String>),
    /// Tests: how often the timer branch of the loop ran (finding 5: no spin).
    #[cfg(test)]
    TestTicks(oneshot::Sender<u64>),
    // Internal.
    ResultArrived {
        channel: String,
        instance_id: String,
        generation: u64,
        purpose: Purpose,
    },
    SaveDone {
        token: u64,
        show_id: Uuid,
        revision: u64,
        result: Result<(), String>,
    },
    /// A media fetch task finished (ADR 0177 §4.6: fetches run off the actor).
    MediaDone {
        url: String,
        kind: FetchKind,
        ticket: u64,
        result: FetchResult,
    },
}

/// A channel's preload (the host-bus cue slot, ADR 0015) as the engine remembers it.
#[derive(Debug, Clone)]
struct Cued {
    item: Uuid,
    instance_id: String,
    generation: u64,
    /// The data the preload was loaded with; TAKE updates it first if the item changed.
    data: Map<String, Value>,
    /// Definition, not sampled clock values, determines whether re-cue is needed.
    definition: RundownItem,
    version_hash: String,
    layer: u32,
    /// RossTalk `CUE takeid:buffer:layer`: this one cue plays elsewhere than the item's target.
    overridden: bool,
}

/// Where an instance came from and what it holds (recorded at Load dispatch, ADR 0123 §13).
#[derive(Debug, Clone)]
struct Origin {
    item: Option<(Uuid, u16, String)>,
    graphic: Arc<ResolvedGraphic>,
    /// What the on-air graphic holds: data at load merged with every update sent since.
    data: Map<String, Value>,
    /// Per image key, the typed URL the instance went on with (ADR 0177 §3.3): while it is
    /// unchanged, every send to this instance keeps `data[key]` as it is, so a pin that
    /// arrives, changes or is refused later only reaches the next CUE/TAKE.
    images: BTreeMap<String, String>,
    /// A `playAction` was dispatched: until its result commits the instance is at step 0.
    played: bool,
}

impl Origin {
    fn label(&self) -> String {
        match &self.item {
            Some((_, take_id, name)) => format!("{take_id} {name}"),
            None => wording::fill(wording::API_INSTANCE, &[("name", &self.graphic.name)]),
        }
    }
}

/// One write of the show file, identified by its token (finding 7).
#[derive(Debug)]
struct InFlight {
    token: u64,
    done: tokio::task::JoinHandle<Result<(), String>>,
}

#[derive(Debug, Default)]
struct Autosave {
    dirty: bool,
    due: Option<Instant>,
    in_flight: Option<InFlight>,
    failing: Option<String>,
    retry_at: Option<Instant>,
    next_token: u64,
}

pub(super) struct Actor {
    bus: HostBus,
    gate: Arc<dyn ChannelGate>,
    graphics: Arc<dyn GraphicSource>,
    health: crate::health::HealthState,
    options: PlayoutOptions,
    files: ShowFiles,
    tx: mpsc::Sender<Msg>,
    events: broadcast::Sender<PlayoutEvent>,
    rev: u64,
    show: Rundown,
    time: crate::time::TimeSource,
    variables: noplayout_datasource::VariableStore,
    links: link_runtime::Runtime,
    media: media_runtime::Runtime,
    show_id: Uuid,
    log: Option<OnAirLog>,
    /// The journal writer thread of the open show; joined by the engine at shutdown.
    log_thread: Option<std::thread::JoinHandle<()>>,
    #[cfg(test)]
    fail_dispatch: Option<String>,
    #[cfg(test)]
    ticks: u64,
    layers_rx: watch::Receiver<BTreeMap<String, LayersView>>,
    layers: BTreeMap<String, LayersView>,
    /// The mirror moved since the last `sync_layers` (a dispatch refreshes it too).
    layers_changed: bool,
    selected: Option<Uuid>,
    cued: BTreeMap<String, Cued>,
    origins: HashMap<(String, String), Origin>,
    /// `(channel, instance, takeSeq)` in committed occupancy order, shared by every client.
    taken: Vec<(String, String, u64)>,
    /// Never reset by show/channel changes; a new engine process starts a new epoch.
    last_take_seq: u64,
    pending: BTreeMap<Uuid, BTreeSet<String>>,
    live: HashMap<Uuid, (BTreeSet<String>, Instant)>,
    graphics_cache: HashMap<String, Arc<ResolvedGraphic>>,
    validators: HashMap<(String, String), Arc<jsonschema::Validator>>,
    restore: Option<(RestoreOffer, Vec<RestoredInstance>)>,
    refused_show: Option<(String, String)>,
    autosave: Autosave,
    unknown_take_ids: VecDeque<(u16, u64)>,
    /// Full channel slices change even when tally does not (API loads, step Results, dispose).
    last_channels: Option<BTreeMap<String, ChannelPlayout>>,
    last_tally: Option<Tally>,
    started: Instant,
}

impl Actor {
    pub(super) fn new(
        cfg: Config,
        tx: mpsc::Sender<Msg>,
        events: broadcast::Sender<PlayoutEvent>,
    ) -> Self {
        let layers_rx = cfg.bus.layers_watch();
        let layers = layers_rx.borrow().clone();
        let show = Show::new(wording::UNTITLED_SHOW);
        let show_id = show.id;
        Self {
            files: ShowFiles::new(cfg.fs.clone(), &cfg.data),
            bus: cfg.bus,
            gate: cfg.gate,
            graphics: cfg.graphics,
            health: cfg.health,
            options: cfg.options,
            tx,
            events,
            rev: 0,
            show: Rundown::new(show).expect("an empty show is valid"),
            time: cfg.time,
            variables: noplayout_datasource::VariableStore::default(),
            links: link_runtime::Runtime::default(),
            media: media_runtime::Runtime::new(cfg.fs, &cfg.data, cfg.fetcher, cfg.lan_image_hosts),
            show_id,
            log: None,
            log_thread: None,
            #[cfg(test)]
            fail_dispatch: None,
            #[cfg(test)]
            ticks: 0,
            layers_rx,
            layers,
            layers_changed: false,
            selected: None,
            cued: BTreeMap::new(),
            origins: HashMap::new(),
            taken: vec![],
            last_take_seq: 0,
            pending: BTreeMap::new(),
            live: HashMap::new(),
            graphics_cache: HashMap::new(),
            validators: HashMap::new(),
            restore: None,
            refused_show: None,
            autosave: Autosave::default(),
            unknown_take_ids: VecDeque::new(),
            last_channels: None,
            last_tally: None,
            started: Instant::now(),
        }
    }

    // ---- lifecycle ----

    /// Open the last show (or a new one), read its journal for the restore offer, point the bus
    /// at its journal file. Runs before the first request is served.
    pub(super) async fn start(&mut self) {
        let files = self.files.clone();
        let open_last = self.options.open_last_show;
        let loaded = tokio::task::spawn_blocking(move || {
            let last = files.read_app_state().and_then(|s| s.last_show_id);
            match last {
                Some(id) if open_last => Some((id, files.load(id))),
                _ => None,
            }
        })
        .await
        .ok()
        .flatten();
        let (show, fresh) = match loaded {
            Some((_, Ok(show))) => (show, false),
            Some((id, Err(refused))) => {
                tracing::warn!(show = %id, detail = %refused.detail, "last show refused: {}", refused.reason);
                self.refused_show =
                    Some((format!("{id}{}", super::files::SHOW_SUFFIX), refused.reason));
                (Show::new(wording::UNTITLED_SHOW), true)
            }
            None => (Show::new(wording::UNTITLED_SHOW), true),
        };
        if let Err(e) = self.install(show, fresh, true).await {
            tracing::error!("cannot open the start show: {}", e.message);
        }
        self.publish_health();
    }

    /// Flush and stop. Awaiting the write here is fine: no request is served any more. The
    /// journal writer thread is handed back: it ends when the channel actors drop their clones
    /// (after the channels stop), and the engine joins it then with a bound (finding 9).
    pub(super) async fn shutdown(&mut self) -> Option<std::thread::JoinHandle<()>> {
        self.flush().await;
        self.log = None;
        self.log_thread.take()
    }

    pub(super) async fn run(mut self, mut rx: mpsc::Receiver<Msg>) {
        loop {
            let deadline = self.next_deadline();
            tokio::select! {
                msg = rx.recv() => match msg {
                    Some(Msg::Shutdown(reply)) => {
                        let thread = self.shutdown().await;
                        let _ = reply.send(thread);
                        break;
                    }
                    Some(m) => {
                        self.sync_layers();
                        self.handle(m).await;
                        self.sync_layers();
                    }
                    None => {
                        self.shutdown().await;
                        break;
                    }
                },
                changed = self.layers_rx.changed() => {
                    if changed.is_err() { break; }
                    self.sync_layers();
                }
                _ = tokio::time::sleep_until(deadline.unwrap_or_else(|| Instant::now() + Duration::from_secs(3600))), if deadline.is_some() => {
                    self.tick().await;
                    self.sync_layers();
                }
            }
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        let mut d = min_opt(self.autosave.due, self.autosave.retry_at);
        for (_, at) in self.live.values() {
            d = min_opt(d, Some(*at));
        }
        min_opt(
            min_opt(min_opt(d, self.variable_deadline()), self.link_deadline()),
            self.media.deadline(),
        )
    }

    async fn tick(&mut self) {
        self.variable_zero();
        #[cfg(test)]
        {
            self.ticks += 1;
        }
        let now = Instant::now();
        if self.autosave.due.is_some_and(|t| t <= now)
            || self.autosave.retry_at.is_some_and(|t| t <= now)
        {
            self.save_now();
        }
        let due: Vec<Uuid> = self
            .live
            .iter()
            .filter(|(_, (_, at))| *at <= now)
            .map(|(id, _)| *id)
            .collect();
        for item in due {
            if let Some((keys, _)) = self.live.remove(&item)
                && let Ok(item) = self.item(item)
            {
                self.enqueue_keys(&item, keys);
            }
        }
        self.link_tick().await;
        self.media_tick();
    }

    // ---- the mirror (ADR 0123 §13) ----

    /// Pull the bus's latest view (it publishes before it answers a command). Always a clone:
    /// `changed()` in the loop marks the value seen, so `has_changed()` cannot be the gate.
    fn refresh(&mut self) {
        let latest = self.layers_rx.borrow_and_update().clone();
        if latest != self.layers {
            self.layers = latest;
            self.layers_changed = true;
        }
    }

    fn sync_layers(&mut self) {
        self.refresh();
        self.sync_link_incarnations();
        self.sync_clock_links();
        let layers_changed = std::mem::take(&mut self.layers_changed);
        let present: std::collections::HashSet<(String, String)> = self
            .layers
            .iter()
            .flat_map(|(ch, v)| {
                v.instances
                    .iter()
                    .map(move |i| (ch.clone(), i.instance_id.clone()))
            })
            .collect();
        self.origins.retain(|k, _| present.contains(k));
        self.taken
            .retain(|(ch, id, _)| present.contains(&(ch.clone(), id.clone())));
        self.cued.retain(|ch, c| {
            self.layers.get(ch).is_some_and(|v| {
                v.instances.iter().any(|i| {
                    i.cued && i.instance_id == c.instance_id && i.generation == c.generation
                })
            })
        });
        // Pending and debounced changes belong to an on-air instance; off air they end, and
        // the UI learns the pending set emptied (finding 1).
        let gone: Vec<Uuid> = self
            .pending
            .keys()
            .chain(self.live.keys())
            .copied()
            .filter(|id| self.on_air_of(*id).is_empty())
            .collect();
        for id in gone {
            self.live.remove(&id);
            if self.pending.remove(&id).is_some() {
                self.emit(
                    EventKind::Playout,
                    json!({"op": "pending", "itemId": id, "keys": []}),
                );
            }
        }
        let tally = self.tally();
        if self.last_tally.as_ref() != Some(&tally) {
            let payload = serde_json::to_value(&tally).unwrap_or(Value::Null);
            self.last_tally = Some(tally);
            self.emit(EventKind::Tally, payload);
            self.publish_health();
        } else if layers_changed {
            // Journal lengths and steps move without the tally (finding 3).
            self.publish_health();
        }
        // Compare the actual snapshot slice, not transport op names or tally: direct API
        // loads, asynchronous Result commits, OUT disposal and cue cleanup all arrive here.
        // Metadata-only show edits can also change the cue's label with no bus mutation.
        let channels = self.snapshot().channels;
        if self.last_channels.as_ref() != Some(&channels) {
            let payload = json!({"channels": channels});
            self.last_channels = Some(channels);
            self.emit(EventKind::Channels, payload);
        }
    }

    fn view(&self, channel: &str) -> Option<&LayersView> {
        self.layers.get(channel)
    }
    fn on_layer(&self, channel: &str, layer: u32) -> Option<&LayerView> {
        self.view(channel)?
            .instances
            .iter()
            .find(|i| !i.cued && i.layer == layer)
    }
    fn cue_slot(&self, channel: &str) -> Option<&LayerView> {
        self.view(channel)?.instances.iter().find(|i| i.cued)
    }
    fn renderer(&self, channel: &str) -> RendererState {
        if self.view(channel).is_some_and(|v| v.active) {
            RendererState::Active
        } else {
            RendererState::Restarting
        }
    }
    /// Every on-air (not cued) occupancy of `item`, any channel.
    fn on_air_of(&self, item: Uuid) -> Vec<(String, LayerView)> {
        let mut v = vec![];
        for (ch, view) in &self.layers {
            for i in &view.instances {
                if i.cued {
                    continue;
                }
                let from_item = self
                    .origins
                    .get(&(ch.clone(), i.instance_id.clone()))
                    .is_some_and(|o| o.item.as_ref().is_some_and(|(id, ..)| *id == item));
                if from_item {
                    v.push((ch.clone(), i.clone()));
                }
            }
        }
        v
    }
    fn anything_on_air(&self) -> bool {
        self.layers.values().any(|v| {
            v.instances
                .iter()
                .any(|i| !i.cued && i.layer != RESERVED_LAYER)
        })
    }
    fn origin(&self, channel: &str, instance_id: &str) -> Option<&Origin> {
        self.origins
            .get(&(channel.to_owned(), instance_id.to_owned()))
    }

    fn tally(&self) -> Tally {
        let mut by_item: BTreeMap<Uuid, TallyItem> = BTreeMap::new();
        let doc = self.show.document();
        for (ch, view) in &self.layers {
            for i in &view.instances {
                let Some(o) = self.origin(ch, &i.instance_id) else {
                    continue;
                };
                let Some((item_id, take_id, name)) = &o.item else {
                    continue;
                };
                let entry = by_item.entry(*item_id).or_insert_with(|| {
                    // Current name/number when the item still exists; the load's otherwise.
                    let current = doc.items.iter().find(|x| x.id == *item_id);
                    TallyItem {
                        item_id: *item_id,
                        take_id: current.map_or(*take_id, |x| x.take_id),
                        name: current.map_or(name.clone(), |x| x.name.clone()),
                        on_air: vec![],
                        cued: vec![],
                    }
                });
                if i.cued {
                    entry.cued.push(ch.clone());
                } else if i.layer != RESERVED_LAYER {
                    entry.on_air.push(Occupancy {
                        channel: ch.clone(),
                        layer: i.layer,
                    });
                }
            }
        }
        Tally {
            items: by_item.into_values().collect(),
            selected: self.selected,
        }
    }

    // ---- events, health ----

    fn emit(&mut self, kind: EventKind, payload: Value) {
        self.rev += 1;
        let _ = self.events.send(PlayoutEvent {
            rev: self.rev,
            kind,
            payload,
        });
    }

    fn autosave_status(&self) -> AutosaveStatus {
        AutosaveStatus {
            state: if let Some(_reason) = &self.autosave.failing {
                AutosaveState::Failing
            } else if self.autosave.dirty || self.autosave.in_flight.is_some() {
                AutosaveState::Saving
            } else {
                AutosaveState::Saved
            },
            reason: self.autosave.failing.clone(),
        }
    }

    fn publish_health(&self) {
        let autosave = self.autosave_status();
        let mut instances = vec![];
        for (ch, view) in &self.layers {
            for i in &view.instances {
                if i.cued || i.layer == RESERVED_LAYER {
                    continue;
                }
                let name = self
                    .origin(ch, &i.instance_id)
                    .map(|o| o.label())
                    .or_else(|| {
                        i.origin
                            .as_ref()
                            .map(|o| format!("{} {}", o.take_id, o.name))
                    })
                    .unwrap_or_else(|| i.graphic_url.clone());
                let warning = (i.journal_len > JOURNAL_WARN_ENTRIES).then(|| {
                    wording::fill(
                        wording::RESTORE_WOULD_TAKE,
                        &[
                            ("name", &name),
                            (
                                "s",
                                &(i.journal_len / REPLAY_ENTRIES_PER_SECOND)
                                    .max(1)
                                    .to_string(),
                            ),
                        ],
                    )
                });
                let mut warnings: Vec<String> = warning.into_iter().collect();
                let mut tone = PlayoutWarningTone::Warn;
                if let Some(origin) = self.origin(ch, &i.instance_id)
                    && let Some((id, ..)) = origin.item
                    && let Some(effective) = self.media.definitions.get(&id)
                {
                    warnings.extend(
                        effective.warnings.iter().map(|w| {
                            w.message(origin.data.get(&w.field_key), &origin.graphic.fields)
                        }),
                    );
                    // Media warnings after link warnings (ADR 0177 §8).
                    let (media_warnings, media_tone) =
                        self.media_instance_warnings(origin, effective);
                    warnings.extend(media_warnings);
                    tone = media_tone;
                }
                let warning = (!warnings.is_empty()).then(|| warnings.join(" "));
                let warning_tone = warning.as_ref().map(|_| tone);
                instances.push(PlayoutInstanceHealth {
                    channel: ch.clone(),
                    layer: i.layer,
                    name,
                    journal_len: i.journal_len,
                    warning,
                    warning_tone,
                });
            }
        }
        self.health.publish_playout(PlayoutHealth {
            show: Some(PlayoutShowHealth {
                id: self.show_id.to_string(),
                name: self.show.document().name.clone(),
            }),
            media_not_saved: self.media_not_saved(),
            media_total: self.media.total,
            media_blanked: self.media.blanked,
            autosave: PlayoutAutosaveHealth {
                state: match autosave.state {
                    AutosaveState::Saved => "saved".into(),
                    AutosaveState::Saving => "saving".into(),
                    AutosaveState::Failing => "failing".into(),
                },
                reason: autosave.reason,
            },
            restore_offer_pending: self.restore.is_some(),
            refused_show_file: self
                .refused_show
                .as_ref()
                .map(|(file, reason)| RefusedShowFile {
                    file: file.clone(),
                    reason: reason.clone(),
                }),
            instances,
            unknown_take_ids: self
                .unknown_take_ids
                .iter()
                .map(|(take_id, at)| UnknownTakeId {
                    take_id: *take_id,
                    at_utc_ms: *at,
                })
                .collect(),
        });
    }

    fn show_info(&self) -> ShowInfo {
        ShowInfo {
            id: self.show_id,
            name: self.show.document().name.clone(),
            revision: self.show.revision(),
        }
    }

    fn snapshot(&self) -> PlayoutSnapshot {
        let mut channels = BTreeMap::new();
        for (ch, view) in &self.layers {
            let cued = self.cued.get(ch).and_then(|c| {
                let slot = self.cue_slot(ch)?;
                let item = self.show.document().items.iter().find(|i| i.id == c.item)?;
                Some(CuedEntry {
                    item_id: c.item,
                    take_id: item.take_id,
                    name: item.name.clone(),
                    layer: c.layer,
                    phase: slot.phase,
                })
            });
            let on_air = view
                .instances
                .iter()
                .filter(|i| !i.cued && i.layer != RESERVED_LAYER)
                .map(|i| {
                    let o = self.origin(ch, &i.instance_id);
                    OnAirEntry {
                        take_seq: self.take_seq(ch, &i.instance_id),
                        layer: i.layer,
                        instance_id: i.instance_id.clone(),
                        generation: i.generation,
                        label: o
                            .map(|o| o.label())
                            .unwrap_or_else(|| i.graphic_url.clone()),
                        graphic_name: o.map(|o| o.graphic.name.clone()).unwrap_or_default(),
                        item_id: o.and_then(|o| o.item.as_ref().map(|x| x.0)),
                        take_id: o.and_then(|o| o.item.as_ref().map(|x| x.1)),
                        phase: i.phase,
                        step: i.current_step,
                        step_count: o.map_or(1, |o| o.graphic.step_count),
                        at_end: i.at_end,
                        journal_len: i.journal_len,
                    }
                })
                .collect();
            channels.insert(
                ch.clone(),
                ChannelPlayout {
                    renderer: self.renderer(ch),
                    cued,
                    on_air,
                },
            );
        }
        let server_now = self.time.now();
        PlayoutSnapshot {
            rev: self.rev,
            variables: self.variable_views(&server_now),
            server_now,
            show: self.show_info(),
            selected: self.selected,
            tally: self.tally().items,
            channels,
            pending: self
                .pending
                .iter()
                .map(|(k, v)| (*k, v.iter().cloned().collect()))
                .collect(),
            restore_offer: self.restore.as_ref().map(|(o, _)| o.clone()),
            autosave: self.autosave_status(),
        }
    }

    // ---- requests ----

    async fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Variables(request) => self.handle_variables(request).await,
            Msg::Links(request) => self.handle_links(request).await,
            Msg::ListShows(reply) => {
                let files = self.files.clone();
                let r = tokio::task::spawn_blocking(move || files.list()).await;
                let _ = reply.send(match r {
                    Ok(Ok(list)) => Ok(list),
                    Ok(Err(e)) => {
                        tracing::error!(error = %e, "cannot list the shows folder");
                        Err(PlayoutError::failed(wording::SHOW_FILE_UNREADABLE))
                    }
                    Err(_) => Err(PlayoutError::failed(wording::SHOW_FILE_UNREADABLE)),
                });
            }
            Msg::NewShow(name, reply) => {
                let _ = reply.send(self.new_show(name).await);
            }
            Msg::OpenShow(id, reply) => {
                let _ = reply.send(self.open_show(id).await);
            }
            Msg::SaveAs(name, reply) => {
                let _ = reply.send(self.save_as(name).await);
            }
            Msg::Document(reply) => {
                let _ = reply.send(Ok(self.show.document().clone()));
            }
            Msg::PreviewRenumber(spec, reply) => {
                // Pure: the model plans without mutating (GAP-E4); a collision is the same
                // Take ID conflict the edit would answer.
                let _ = reply.send(self.show.preview_renumber(spec).map_err(Into::into));
            }
            Msg::Edit(edit, reply) => {
                let _ = reply.send(self.edit_input(edit).await);
            }
            Msg::EditData(item, field, value, reply) => {
                let _ = reply.send(self.edit_data(item, field, value).await);
            }
            Msg::EditDataMany(item, fields, reply) => {
                let _ = reply.send(self.edit_data_many(item, fields).await);
            }
            Msg::Undo(reply) => {
                let _ = reply.send(self.undo_redo(false).await);
            }
            Msg::Redo(reply) => {
                let _ = reply.send(self.undo_redo(true).await);
            }
            Msg::UpdateNow(item, reply) => {
                let _ = reply.send(self.update_now(item).await);
            }
            Msg::DiscardPending(item, reply) => {
                let _ = reply.send(self.discard_pending(item).await);
            }
            Msg::Cue(item, target, reply) => {
                let r = match self.item(item) {
                    Ok(item) => self.cue(item, target).await,
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::Take(selector, reply) => {
                let _ = reply.send(self.take(selector).await);
            }
            Msg::TakeAndAdvance(selector, reply) => {
                let _ = reply.send(self.take_and_advance(selector).await);
            }
            Msg::NextStep(selector, reply) => {
                let r = match self.acting_target(selector) {
                    Ok((ch, l)) => self.next_step_on(&ch, l).await,
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::Out(selector, reply) => {
                let r = match self.acting_target(selector) {
                    Ok((ch, l)) => self.out_on(&ch, l).await,
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::ClearLayer(target, reply) => {
                let _ = reply.send(self.clear_layer(target).await);
            }
            Msg::ClearAll(reply) => {
                let _ = reply.send(self.clear_all().await);
            }
            #[cfg(test)]
            Msg::TestFailDispatch(channel) => {
                self.fail_dispatch = channel;
            }
            #[cfg(test)]
            Msg::TestTicks(reply) => {
                let _ = reply.send(self.ticks);
            }
            Msg::TakeIdCue(n, target, reply) => {
                let r = match self.item_by_take_id(n) {
                    Ok(item) => self.cue(item, target).await,
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::TakeIdCueAt(n, over, reply) => {
                let r = match self.item_by_take_id(n) {
                    Ok(item) => {
                        let target = Self::resolve_override(&item, over);
                        self.cue(item, target).await
                    }
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::TakeIdTake(n, over, reply) => {
                let r = match self.item_by_take_id(n) {
                    Ok(item) => {
                        let target = over.and_then(|o| Self::resolve_override(&item, o));
                        match self.cue(item.clone(), target).await {
                            Ok(_) => self.take(Selector::Item { item_id: item.id }).await,
                            Err(e) => Err(e),
                        }
                    }
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::CueSelected(reply) => {
                let r = match self.selector_item(Selector::Selected) {
                    Ok(item) => self.cue(item, None).await,
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::SelectAdjacent(direction, reply) => {
                let r = match self.adjacent_item(direction) {
                    Ok(item) => self.cue(item, None).await,
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::OutLayer(channel, layer, reply) => {
                let _ = reply.send(self.out_on(&channel, layer).await);
            }
            Msg::TakeIdNextStep(n, reply) => {
                let r = match self.take_id_on_air(n) {
                    Ok((ch, l)) => self.next_step_on(&ch, l).await,
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::TakeIdOut(n, reply) => {
                let r = match self.take_id_on_air(n) {
                    Ok((ch, l)) => self.out_on(&ch, l).await,
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::TakeIdAction(n, id, payload, reply) => {
                let r = match self.take_id_on_air(n) {
                    Ok((ch, l)) => self.custom_action_on(&ch, l, &id, payload).await,
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::TakeIdKey(key, reply) => {
                let _ = reply.send(self.take_id_key(&key).await);
            }
            Msg::CustomAction(target, id, payload, reply) => {
                let r = match self.action_target(target) {
                    Ok((ch, l)) => self.custom_action_on(&ch, l, &id, payload).await,
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::InstanceLoad {
                channel,
                layer,
                graphic_id,
                data,
                reply,
            } => {
                let _ = reply.send(self.instance_load(&channel, layer, &graphic_id, data).await);
            }
            Msg::InstanceUpdate {
                channel,
                layer,
                data,
                expect,
                reply,
            } => {
                let r = match self.expected_checks(&channel, layer, &expect) {
                    Ok(()) => self.update_on(&channel, layer, data, false).await,
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::InstancePlay {
                channel,
                layer,
                delta,
                goto,
                skip_animation,
                expect,
                reply,
            } => {
                let r = match self.expected_checks(&channel, layer, &expect) {
                    Ok(()) => {
                        let r = self
                            .dispatch(
                                &channel,
                                Command::Play {
                                    target: BusTarget::Layer(layer),
                                    delta,
                                    goto,
                                    skip_animation,
                                },
                                None,
                                Purpose::Plain,
                            )
                            .await;
                        if let Ok(o) = &r
                            && let Some(origin) = self
                                .origins
                                .get_mut(&(channel.clone(), o.dispatched.instance_id.clone()))
                        {
                            origin.played = true;
                        }
                        r
                    }
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::InstanceStop {
                channel,
                layer,
                skip_animation,
                expect,
                reply,
            } => {
                let r = match self.expected_checks(&channel, layer, &expect) {
                    Ok(()) => {
                        self.dispatch(
                            &channel,
                            Command::Stop {
                                target: BusTarget::Layer(layer),
                                skip_animation,
                            },
                            None,
                            Purpose::Plain,
                        )
                        .await
                    }
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::InstanceCustomAction {
                channel,
                layer,
                action_id,
                payload,
                expect,
                reply,
            } => {
                let r = match self.expected_checks(&channel, layer, &expect) {
                    Ok(()) => {
                        self.custom_action_on(&channel, layer, &action_id, payload)
                            .await
                    }
                    Err(e) => Err(e),
                };
                let _ = reply.send(r);
            }
            Msg::InstanceClear {
                channel,
                layer,
                expect,
                reply,
            } => {
                let r = match layer {
                    Some(l) => match self.expected_checks(&channel, l, &expect) {
                        Ok(()) => self.clear_layer(Some((channel, l))).await,
                        Err(e) => Err(e),
                    },
                    None => match self.op_checks(&channel) {
                        Ok(()) => self.clear_channel(&channel).await,
                        Err(e) => Err(e),
                    },
                };
                let _ = reply.send(r);
            }
            Msg::GraphicInUse(id, reply) => {
                let in_rundown = self
                    .show
                    .document()
                    .items
                    .iter()
                    .any(|i| i.graphic.version_hash == id || i.graphic.id.to_string() == id);
                let in_use = in_rundown
                    || self
                        .origins
                        .values()
                        .any(|o| o.graphic.version_hash == id || o.graphic.manifest_url == id);
                let _ = reply.send(Ok(in_use));
            }
            Msg::MediaList(reply) => {
                let _ = reply.send(Ok(self.media_list()));
            }
            Msg::MediaRefresh(url, reply) => {
                let _ = reply.send(self.media_refresh(url));
            }
            Msg::MediaUsePrevious(url, reply) => {
                let _ = reply.send(self.media_use_previous(url).await);
            }
            Msg::SetLanImageHosts(hosts) => self.set_lan_hosts(hosts),
            Msg::MediaDone {
                url,
                kind,
                ticket,
                result,
            } => self.media_done(url, kind, ticket, result),
            Msg::RestoreOffer(reply) => {
                let _ = reply.send(Ok(self.restore.as_ref().map(|(o, _)| o.clone())));
            }
            Msg::Restore(accept, reply) => {
                let _ = reply.send(self.restore(accept).await);
            }
            Msg::Snapshot(reply) => {
                let _ = reply.send(Ok(self.snapshot()));
            }
            Msg::SaveNow(reply) => {
                // An explicit save acknowledges the "changed at open" notes (ADR 0177 §8).
                self.media.note_explicit_save();
                self.save_now();
                let _ = reply.send(Ok(self.autosave_status()));
            }
            Msg::SetOptions(options) => {
                self.options = options;
            }
            Msg::Shutdown(_) => unreachable!("handled by the loop"),
            Msg::ResultArrived {
                channel,
                instance_id,
                generation,
                purpose,
            } => {
                if purpose == Purpose::OutStop {
                    let still = self.view(&channel).and_then(|v| {
                        v.instances
                            .iter()
                            .find(|i| {
                                !i.cued
                                    && i.instance_id == instance_id
                                    && i.generation == generation
                            })
                            .map(|i| i.layer)
                    });
                    if let Some(layer) = still {
                        let _ = self
                            .dispatch(
                                &channel,
                                Command::Dispose {
                                    target: BusTarget::Layer(layer),
                                },
                                None,
                                Purpose::Plain,
                            )
                            .await;
                    }
                }
            }
            Msg::SaveDone {
                token,
                show_id,
                revision,
                result,
            } => self.save_done(token, show_id, revision, result),
        }
    }

    // ---- lookups and checks ----

    fn item(&self, id: Uuid) -> Result<RundownItem, PlayoutError> {
        self.show
            .document()
            .items
            .iter()
            .find(|i| i.id == id)
            .map(|i| (**i).clone())
            .ok_or_else(|| crate::show::ShowError::ItemNotFound(id).into())
    }

    fn item_by_take_id(&mut self, n: u16) -> Result<RundownItem, PlayoutError> {
        match self.show.item_by_take_id(n) {
            Some(i) => Ok(i.clone()),
            None => {
                tracing::warn!(take_id = n, "unknown Take ID; nothing changed");
                // GAP-H7: UI.md §6 "Take ID 47 not found (nothing taken)".
                self.health.event(
                    crate::health::EventTone::Warn,
                    wording::fill(wording::TAKE_ID_NOT_FOUND, &[("n", &n.to_string())]),
                );
                self.unknown_take_ids
                    .push_back((n, crate::outputs::utc_ms()));
                while self.unknown_take_ids.len() > UNKNOWN_TAKE_IDS_KEPT {
                    self.unknown_take_ids.pop_front();
                }
                self.publish_health();
                Err(PlayoutError::not_found(wording::fill(
                    wording::NO_ITEM_IN_SHOW,
                    &[("n", &n.to_string())],
                )))
            }
        }
    }

    fn label(item: &RundownItem) -> String {
        format!("{} {}", item.take_id, item.name)
    }

    /// A RossTalk override with the item's own channel or layer filling the missing half; an
    /// override equal to the item's target is a plain cue (ADR 0127 §5).
    fn resolve_override(item: &RundownItem, over: CueOverride) -> Option<crate::show::Target> {
        let target = crate::show::Target {
            channel_id: over
                .channel_id
                .unwrap_or_else(|| item.target.channel_id.clone()),
            layer: over.layer.unwrap_or(item.target.layer),
        };
        (target != item.target).then_some(target)
    }

    /// `UP` / `DOWN`: the item before or after the selection in rundown order, clamped at the
    /// ends; with no selection, the first item.
    fn adjacent_item(&self, direction: Direction) -> Result<RundownItem, PlayoutError> {
        let items = &self.show.document().items;
        if items.is_empty() {
            return Err(PlayoutError::not_found(wording::SHOW_EMPTY));
        }
        let index = match self
            .selected
            .and_then(|sel| items.iter().position(|i| i.id == sel))
        {
            None => 0,
            Some(pos) => match direction {
                Direction::Previous => pos.saturating_sub(1),
                Direction::Next => (pos + 1).min(items.len() - 1),
            },
        };
        Ok((*items[index]).clone())
    }

    fn ensure_no_restore(&self) -> Result<(), PlayoutError> {
        if self.restore.is_some() {
            return Err(PlayoutError::busy(wording::ANSWER_RESTORE_FIRST));
        }
        Ok(())
    }

    /// Held → Held; not running → NotFound (decision 12).
    fn channel_checks(&self, channel: &str) -> Result<(), PlayoutError> {
        if self.gate.is_held(channel) {
            let name = wording::channel_label(channel, self.health.channel_name(channel));
            return Err(PlayoutError::held(wording::fill(
                wording::CHANNEL_HELD,
                &[("channel", &name)],
            )));
        }
        if !self.gate.is_running(channel) || self.view(channel).is_none() {
            return Err(PlayoutError::not_found(wording::fill(
                wording::CHANNEL_NOT_RUNNING,
                &[("n", channel)],
            )));
        }
        Ok(())
    }

    fn layer_checks(layer: u32) -> Result<(), PlayoutError> {
        if layer == RESERVED_LAYER {
            return Err(PlayoutError::invalid(wording::LAYER_RESERVED));
        }
        Ok(())
    }

    /// The checks every playout op runs before anything is sent.
    fn op_checks(&self, channel: &str) -> Result<(), PlayoutError> {
        self.ensure_no_restore()?;
        self.channel_checks(channel)
    }

    fn instance_checks(&self, channel: &str, layer: u32) -> Result<(), PlayoutError> {
        self.op_checks(channel)?;
        Self::layer_checks(layer)?;
        if self.on_layer(channel, layer).is_none() {
            return Err(PlayoutError::not_on_air(wording::fill(
                wording::NOTHING_ON_LAYER,
                &[("n", channel), ("layer", &layer.to_string())],
            )));
        }
        Ok(())
    }

    /// `instance_checks` plus the caller's expected occupancy (decision 15, finding 12).
    fn expected_checks(
        &self,
        channel: &str,
        layer: u32,
        expect: &Expect,
    ) -> Result<(), PlayoutError> {
        self.instance_checks(channel, layer)?;
        if let Some((id, generation)) = expect {
            let held = self.on_layer(channel, layer).expect("checked above");
            if held.instance_id != *id || held.generation != *generation {
                return Err(PlayoutError::not_found(wording::INSTANCE_GONE));
            }
        }
        Ok(())
    }

    fn graphic(&mut self, graphic: &GraphicRef) -> Result<Arc<ResolvedGraphic>, PlayoutError> {
        if let Some(g) = self.graphics_cache.get(&graphic.version_hash) {
            return Ok(g.clone());
        }
        let g = Arc::new(self.graphics.resolve(graphic).map_err(graphic_error)?);
        self.graphics_cache
            .insert(graphic.version_hash.clone(), g.clone());
        Ok(g)
    }

    fn graphic_by_url(&mut self, url: &str) -> Option<Arc<ResolvedGraphic>> {
        if let Some(g) = self.graphics_cache.values().find(|g| g.manifest_url == url) {
            return Some(g.clone());
        }
        let g = Arc::new(self.graphics.resolve_url(url).ok()?);
        self.graphics_cache
            .insert(g.version_hash.clone(), g.clone());
        Some(g)
    }

    /// The item's target, or the channel's cue override for it.
    fn target_of(&self, item: &RundownItem) -> (String, u32) {
        for (ch, c) in &self.cued {
            if c.item == item.id && c.overridden {
                return (ch.clone(), c.layer);
            }
        }
        (item.target.channel_id.clone(), item.target.layer)
    }

    /// NEXT STEP / OUT's target: the selected item if on air, else the most recently taken
    /// item still on air (UI.md §2.3); an explicit selector names it instead.
    fn acting_target(&mut self, selector: Option<Selector>) -> Result<(String, u32), PlayoutError> {
        self.ensure_no_restore()?;
        let item = match selector {
            None | Some(Selector::Selected) => {
                if let Some(sel) = self.selected
                    && let Some((ch, v)) = self.on_air_of(sel).into_iter().next()
                {
                    return Ok((ch, v.layer));
                }
                let last = self.taken.iter().rev().find_map(|(ch, id, _)| {
                    self.view(ch)?
                        .instances
                        .iter()
                        .find(|i| !i.cued && i.instance_id == *id)
                        .map(|i| (ch.clone(), i.layer))
                });
                return last.ok_or_else(|| PlayoutError::not_on_air(wording::NOTHING_ON_AIR));
            }
            Some(Selector::Channel { channel }) => {
                let last = self.taken.iter().rev().find_map(|(ch, id, _)| {
                    (*ch == channel)
                        .then(|| self.view(ch))
                        .flatten()?
                        .instances
                        .iter()
                        .find(|i| !i.cued && i.instance_id == *id)
                        .map(|i| (ch.clone(), i.layer))
                });
                return last.ok_or_else(|| PlayoutError::not_on_air(wording::NOTHING_ON_AIR));
            }
            Some(Selector::Item { item_id }) => self.item(item_id)?,
            Some(Selector::TakeId { take_id }) => self.item_by_take_id(take_id)?,
            Some(Selector::Layer { channel, layer }) => {
                // GAP-E2: the layer's occupant, rundown item or API instance alike; the
                // selection is untouched ("Nothing is on air on Channel 1 · Layer 5" otherwise).
                self.instance_checks(&channel, layer)?;
                return Ok((channel, layer));
            }
        };
        self.on_air_of(item.id)
            .into_iter()
            .next()
            .map(|(ch, v)| (ch, v.layer))
            .ok_or_else(|| {
                PlayoutError::not_on_air(wording::fill(
                    wording::ITEM_NOT_ON_AIR,
                    &[("item", &Self::label(&item))],
                ))
            })
    }

    /// Take ID ops that need the item's on-air instance (UI.md §2.10 errors, in order).
    fn take_id_on_air(&mut self, n: u16) -> Result<(String, u32), PlayoutError> {
        self.ensure_no_restore()?;
        let item = self.item_by_take_id(n)?;
        self.on_air_of(item.id)
            .into_iter()
            .next()
            .map(|(ch, v)| (ch, v.layer))
            .ok_or_else(|| {
                PlayoutError::not_on_air(wording::fill(
                    wording::ITEM_NOT_ON_AIR,
                    &[("item", &Self::label(&item))],
                ))
            })
    }

    fn action_target(&mut self, target: ActionTarget) -> Result<(String, u32), PlayoutError> {
        self.ensure_no_restore()?;
        match target {
            ActionTarget::Instance { channel, layer } => {
                self.instance_checks(&channel, layer)?;
                Ok((channel, layer))
            }
            ActionTarget::Item { item_id } => {
                let item = self.item(item_id)?;
                self.on_air_of(item.id)
                    .into_iter()
                    .next()
                    .map(|(ch, v)| (ch, v.layer))
                    .ok_or_else(|| {
                        PlayoutError::not_on_air(wording::fill(
                            wording::ITEM_NOT_ON_AIR,
                            &[("item", &Self::label(&item))],
                        ))
                    })
            }
            ActionTarget::TakeId { take_id } => self.take_id_on_air(take_id),
        }
    }

    /// Called only after a TAKE/direct-load dispatch or a restore occupancy is accepted.
    fn record_take(&mut self, channel: String, instance_id: String) {
        self.last_take_seq = self
            .last_take_seq
            .checked_add(1)
            .expect("take sequence exhausted");
        self.taken.push((channel, instance_id, self.last_take_seq));
    }

    fn take_seq(&self, channel: &str, instance_id: &str) -> u64 {
        self.taken
            .iter()
            .rev()
            .find(|(ch, id, _)| ch == channel && id == instance_id)
            .map_or(0, |(_, _, seq)| *seq)
    }

    // ---- dispatch ----

    async fn dispatch(
        &mut self,
        channel: &str,
        cmd: Command,
        origin: Option<LoadOrigin>,
        purpose: Purpose,
    ) -> Result<ActionOutcome, PlayoutError> {
        // A retained bus can outlive its processes. Creation/advancement still needs a
        // running channel, but removals must reach retained state so restart cannot replay
        // an OUT'd graphic or a deleted cue. Internal completions bypass public checks.
        let handle = self
            .bus
            .channel(channel)
            .filter(|_| matches!(cmd, Command::Dispose { .. }) || self.gate.is_running(channel))
            .ok_or_else(|| {
                PlayoutError::not_found(wording::fill(
                    wording::CHANNEL_NOT_RUNNING,
                    &[("n", channel)],
                ))
            })?;
        #[cfg(test)]
        if self.fail_dispatch.as_deref() == Some(channel) {
            return Err(PlayoutError::failed(wording::CHANNEL_NOT_ANSWERING));
        }
        let sent = tokio::time::timeout(BUS_TIMEOUT, handle.command_from(cmd, origin)).await;
        let (dispatched, rx) = match sent {
            Ok(Ok(d)) => d,
            Ok(Err(BusError::Command(e))) => return Err(cmd_error(channel, e)),
            Ok(Err(BusError::Stopped)) => {
                return Err(PlayoutError::not_found(wording::fill(
                    wording::CHANNEL_NOT_RUNNING,
                    &[("n", channel)],
                )));
            }
            Err(_) => {
                tracing::error!(channel, "host-bus dispatch did not answer in time");
                return Err(PlayoutError::failed(wording::CHANNEL_NOT_ANSWERING));
            }
        };
        // The bus published the change before replying: an op's next step sees it.
        self.refresh();
        let (api_tx, api_rx) = oneshot::channel();
        let tx = self.tx.clone();
        let arrived = Msg::ResultArrived {
            channel: channel.to_owned(),
            instance_id: dispatched.instance_id.clone(),
            generation: dispatched.generation,
            purpose,
        };
        // The page's result is awaited off the actor and posted back (ADR 0123 §1).
        tokio::spawn(async move {
            let result = match purpose {
                Purpose::OutStop => tokio::time::timeout(OUT_DISPOSE_FALLBACK, rx)
                    .await
                    .ok()
                    .and_then(Result::ok),
                Purpose::Plain => rx.await.ok(),
            };
            if let Some(r) = result {
                let _ = api_tx.send(r);
            }
            let _ = tx.send(arrived).await;
        });
        Ok(ActionOutcome {
            channel: channel.to_owned(),
            renderer: self.renderer(channel),
            dispatched,
            result: api_rx,
        })
    }

    /// Load with the one builder's result: its data goes to the page, its image URLs into the
    /// instance's `Origin` (ADR 0177 §3.3).
    async fn load(
        &mut self,
        channel: &str,
        layer: u32,
        graphic: Arc<ResolvedGraphic>,
        effective: super::effective::Effective,
        cued: bool,
        item: Option<&RundownItem>,
    ) -> Result<ActionOutcome, PlayoutError> {
        let origin = item.map(|i| LoadOrigin {
            item_id: i.id,
            take_id: i.take_id,
            name: i.name.clone(),
        });
        let outcome = self
            .dispatch(
                channel,
                Command::Load {
                    layer,
                    graphic_url: graphic.manifest_url.clone(),
                    data: Some(Value::Object(effective.data.clone())),
                    cued,
                },
                origin,
                Purpose::Plain,
            )
            .await?;
        self.origins.insert(
            (channel.to_owned(), outcome.dispatched.instance_id.clone()),
            Origin {
                item: item.map(|i| (i.id, i.take_id, i.name.clone())),
                graphic,
                data: effective.data,
                images: effective.image_urls,
                played: false,
            },
        );
        Ok(outcome)
    }

    async fn update_on(
        &mut self,
        channel: &str,
        layer: u32,
        data: Value,
        skip_animation: bool,
    ) -> Result<ActionOutcome, PlayoutError> {
        let outcome = self
            .dispatch(
                channel,
                Command::Update {
                    target: BusTarget::Layer(layer),
                    data: data.clone(),
                    skip_animation,
                },
                None,
                Purpose::Plain,
            )
            .await?;
        if let (Some(o), Value::Object(d)) = (
            self.origins
                .get_mut(&(channel.to_owned(), outcome.dispatched.instance_id.clone())),
            data,
        ) {
            for (k, v) in d {
                o.data.insert(k, v);
            }
        }
        Ok(outcome)
    }

    /// After a send to an existing instance: image keys that went out now hold their new typed
    /// URL (a changed link is an operator edit, sent like any typed live edit; ADR 0177 §3.3).
    fn note_sent_images(
        &mut self,
        channel: &str,
        instance_id: &str,
        sent: &[String],
        image_urls: &BTreeMap<String, String>,
    ) {
        if let Some(o) = self
            .origins
            .get_mut(&(channel.to_owned(), instance_id.to_owned()))
        {
            for key in sent {
                match image_urls.get(key) {
                    Some(url) => {
                        o.images.insert(key.clone(), url.clone());
                    }
                    None => {
                        o.images.remove(key);
                    }
                }
            }
        }
    }

    // ---- cue / take (decisions 6–8) ----

    async fn cue(
        &mut self,
        item: RundownItem,
        target: Option<crate::show::Target>,
    ) -> Result<CueOutcome, PlayoutError> {
        self.ensure_no_restore()?;
        let overridden = target.is_some();
        let (channel, layer) = match target {
            Some(t) => (t.channel_id, t.layer),
            None => (item.target.channel_id.clone(), item.target.layer),
        };
        self.channel_checks(&channel)?;
        Self::layer_checks(layer)?;
        let graphic = self.graphic(&item.graphic)?;
        let same = self.cued.get(&channel).is_some_and(|c| {
            c.item == item.id
                && c.definition.data == item.data
                && c.definition.links == item.links
                && c.definition.graphic == item.graphic
                && c.definition.target == item.target
                && c.version_hash == graphic.version_hash
                && c.layer == layer
                && c.overridden == overridden
                && self
                    .cue_slot(&channel)
                    .is_some_and(|s| s.instance_id == c.instance_id && s.phase != Phase::LoadFailed)
        });
        if same {
            self.selected = Some(item.id);
            self.emit_tally_now();
            return Ok(CueOutcome {
                item_id: item.id,
                take_id: item.take_id,
                channel,
                layer,
                preloaded: false,
                load: None,
            });
        }
        // One preload per item: a cue elsewhere (a retarget, an override) drops the item's
        // preload on any other channel first (finding 4).
        let elsewhere: Vec<String> = self
            .cued
            .iter()
            .filter(|(ch, c)| **ch != channel && c.item == item.id)
            .map(|(ch, _)| ch.clone())
            .collect();
        for ch in elsewhere {
            self.cued.remove(&ch);
            if self.cue_slot(&ch).is_some() {
                let _ = self
                    .dispatch(
                        &ch,
                        Command::Dispose {
                            target: BusTarget::Cued,
                        },
                        None,
                        Purpose::Plain,
                    )
                    .await;
            }
        }
        if self.cue_slot(&channel).is_some() {
            self.dispatch(
                &channel,
                Command::Dispose {
                    target: BusTarget::Cued,
                },
                None,
                Purpose::Plain,
            )
            .await?;
        }
        let effective = effective_data(
            &item,
            &self.variables,
            self.time.now().utc_us,
            &graphic.fields,
            &self.media_view(),
        );
        let data = effective.data.clone();
        let load = self
            .load(
                &channel,
                layer,
                graphic.clone(),
                effective,
                true,
                Some(&item),
            )
            .await?;
        // The selection moves once the preload is on its way (finding 15).
        self.selected = Some(item.id);
        self.cued.insert(
            channel.clone(),
            Cued {
                item: item.id,
                instance_id: load.dispatched.instance_id.clone(),
                generation: load.dispatched.generation,
                data,
                definition: item.clone(),
                version_hash: graphic.version_hash.clone(),
                layer,
                overridden,
            },
        );
        self.emit(
            EventKind::Playout,
            json!({"op": "cue", "itemId": item.id, "takeId": item.take_id, "channel": channel, "layer": layer}),
        );
        Ok(CueOutcome {
            item_id: item.id,
            take_id: item.take_id,
            channel,
            layer,
            preloaded: true,
            load: Some(load),
        })
    }

    fn emit_tally_now(&mut self) {
        let tally = self.tally();
        if self.last_tally.as_ref() != Some(&tally) {
            let payload = serde_json::to_value(&tally).unwrap_or(Value::Null);
            self.last_tally = Some(tally);
            self.emit(EventKind::Tally, payload);
        }
    }

    fn selector_item(&mut self, selector: Selector) -> Result<RundownItem, PlayoutError> {
        match selector {
            Selector::Selected => {
                let id = self
                    .selected
                    .ok_or_else(|| PlayoutError::not_found(wording::NOTHING_SELECTED))?;
                self.item(id)
            }
            Selector::Channel { channel } => {
                let id = self.cued.get(&channel).map(|c| c.item).ok_or_else(|| {
                    PlayoutError::not_found(wording::fill(
                        wording::NOTHING_CUED,
                        &[("n", &channel)],
                    ))
                })?;
                self.item(id)
            }
            Selector::Item { item_id } => self.item(item_id),
            Selector::TakeId { take_id } => self.item_by_take_id(take_id),
            // A layer names an on-air occupant, not a rundown item to take (GAP-E2).
            Selector::Layer { .. } => Err(PlayoutError::invalid(wording::LAYER_IS_NOT_AN_ITEM)),
        }
    }

    async fn take(&mut self, selector: Selector) -> Result<TakeOutcome, PlayoutError> {
        self.ensure_no_restore()?;
        let item = self.selector_item(selector)?;
        let (channel, layer) = self.target_of(&item);
        self.channel_checks(&channel)?;
        Self::layer_checks(layer)?;
        let graphic = self.graphic(&item.graphic)?;
        let preload = self.cued.get(&channel).cloned().filter(|c| {
            c.item == item.id
                && c.version_hash == graphic.version_hash
                && c.layer == layer
                && self
                    .cue_slot(&channel)
                    .is_some_and(|s| s.instance_id == c.instance_id && s.phase != Phase::LoadFailed)
        });
        // CUE, fresh TAKE and the stale-preload refresh build from current pins (ADR 0177
        // §3.4); only an on-air instance holds its value (§3.3).
        let effective = effective_data(
            &item,
            &self.variables,
            self.time.now().utc_us,
            &graphic.fields,
            &self.media_view(),
        );
        let data = effective.data.clone();
        let from_preload = preload.is_some();
        match preload {
            Some(c) => {
                if c.data != data {
                    let outcome = self
                        .dispatch(
                            &channel,
                            Command::Update {
                                target: BusTarget::Cued,
                                data: Value::Object(data.clone()),
                                skip_animation: true,
                            },
                            None,
                            Purpose::Plain,
                        )
                        .await?;
                    if let Some(o) = self
                        .origins
                        .get_mut(&(channel.clone(), outcome.dispatched.instance_id.clone()))
                    {
                        o.data = data.clone();
                        o.images = effective.image_urls.clone();
                    }
                }
            }
            None => {
                self.load(
                    &channel,
                    layer,
                    graphic.clone(),
                    effective,
                    true,
                    Some(&item),
                )
                .await?;
            }
        }
        let play = self
            .dispatch(
                &channel,
                Command::Play {
                    target: BusTarget::Cued,
                    delta: None,
                    goto: None,
                    skip_animation: false,
                },
                None,
                Purpose::Plain,
            )
            .await?;
        self.cued.remove(&channel);
        if let Some(o) = self
            .origins
            .get_mut(&(channel.clone(), play.dispatched.instance_id.clone()))
        {
            o.played = true;
        }
        self.record_take(channel.clone(), play.dispatched.instance_id.clone());
        // The taken instance holds the current data; pending keys are cleared only when no
        // other on-air instance of the item is still behind (finding 16).
        let others_on_air = self
            .on_air_of(item.id)
            .iter()
            .any(|(ch, v)| !(*ch == channel && v.instance_id == play.dispatched.instance_id));
        if !others_on_air {
            if self.pending.remove(&item.id).is_some() {
                self.emit(
                    EventKind::Playout,
                    json!({"op": "pending", "itemId": item.id, "keys": []}),
                );
            }
            self.live.remove(&item.id);
            self.clear_link_keys(item.id);
        }
        self.emit(
            EventKind::Playout,
            json!({"op": "take", "itemId": item.id, "takeId": item.take_id, "channel": channel,
                   "layer": layer, "seq": play.dispatched.seq, "fromPreload": from_preload}),
        );
        if self.options.after_take_select_next {
            // Plain TAKE behaves as TAKE & ADVANCE (UI.md §2.3); a missing next item is no error.
            let _ = self.advance_from(item.id).await;
        }
        Ok(TakeOutcome {
            item_id: item.id,
            take_id: item.take_id,
            channel,
            layer,
            from_preload,
            play,
            selected: self.selected,
        })
    }

    /// A Take ID key resolves through the same two ops as the routes (decision 8).
    async fn take_id_key(&mut self, key: &str) -> Result<KeyOutcome, PlayoutError> {
        let binding = self
            .show
            .document()
            .take_id_keys
            .iter()
            .find(|k| k.key == key)
            .cloned()
            .ok_or_else(|| PlayoutError::from(crate::show::ShowError::KeyNotFound(key.into())))?;
        let item = self.item_by_take_id(binding.take_id)?;
        let cue = self.cue(item.clone(), None).await?;
        let take = match binding.action {
            crate::show::KeyAction::Cue => None,
            crate::show::KeyAction::CueAndTake => {
                Some(self.take(Selector::Item { item_id: item.id }).await?)
            }
        };
        Ok(KeyOutcome {
            take_id: binding.take_id,
            cue,
            take,
        })
    }

    /// Cue the next item in rundown order (groups are already contiguous in `items`).
    async fn advance_from(&mut self, item: Uuid) -> Result<Uuid, PlayoutError> {
        let next = {
            let items = &self.show.document().items;
            let pos = items.iter().position(|i| i.id == item);
            pos.and_then(|p| items.get(p + 1)).map(|i| (**i).clone())
        };
        let Some(next) = next else {
            return Err(PlayoutError::conflict(wording::LAST_ITEM));
        };
        let id = next.id;
        self.cue(next, None).await?;
        Ok(id)
    }

    async fn take_and_advance(
        &mut self,
        selector: Selector,
    ) -> Result<AdvanceOutcome, PlayoutError> {
        let take = self.take(selector).await?;
        let advanced = if self.options.after_take_select_next {
            // Plain TAKE already cued the next item (or there was none).
            match self.selected {
                Some(next) if next != take.item_id => Ok(next),
                _ => Err(PlayoutError::conflict(wording::LAST_ITEM)),
            }
        } else {
            self.advance_from(take.item_id).await
        };
        Ok(AdvanceOutcome { take, advanced })
    }

    async fn next_step_on(
        &mut self,
        channel: &str,
        layer: u32,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.instance_checks(channel, layer)?;
        let inst = self.on_layer(channel, layer).cloned().expect("checked");
        let graphic = self
            .origin(channel, &inst.instance_id)
            .map(|o| o.graphic.clone())
            .or_else(|| self.graphic_by_url(&inst.graphic_url));
        // Until the first play's result commits the step is unknown to the bus; a dispatched
        // play means step 0 (finding 14). An instance never played has no last step yet.
        let step = inst.current_step.or_else(|| {
            self.origin(channel, &inst.instance_id)
                .filter(|o| o.played)
                .map(|_| 0)
        });
        if let Some(g) = graphic
            && (inst.at_end || step.is_some_and(|s| g.is_last_step(s)))
        {
            return Err(PlayoutError::conflict(wording::LAST_STEP));
        }
        if let Some(o) = self
            .origins
            .get_mut(&(channel.to_owned(), inst.instance_id.clone()))
        {
            o.played = true;
        }
        let outcome = self
            .dispatch(
                channel,
                Command::Play {
                    target: BusTarget::Layer(layer),
                    delta: Some(1),
                    goto: None,
                    skip_animation: false,
                },
                None,
                Purpose::Plain,
            )
            .await?;
        self.emit(
            EventKind::Playout,
            json!({"op": "nextStep", "channel": channel, "layer": layer, "seq": outcome.dispatched.seq}),
        );
        Ok(outcome)
    }

    async fn out_on(&mut self, channel: &str, layer: u32) -> Result<ActionOutcome, PlayoutError> {
        self.instance_checks(channel, layer)?;
        let outcome = self
            .dispatch(
                channel,
                Command::Stop {
                    target: BusTarget::Layer(layer),
                    skip_animation: false,
                },
                None,
                Purpose::OutStop,
            )
            .await?;
        self.emit(
            EventKind::Playout,
            json!({"op": "out", "channel": channel, "layer": layer, "seq": outcome.dispatched.seq}),
        );
        Ok(outcome)
    }

    /// CLEAR LAYER: stop with `skipAnimation` and dispose at once (D-007: always a cut).
    async fn cut(&mut self, channel: &str, layer: u32) -> Result<Vec<ActionOutcome>, PlayoutError> {
        let stop = self
            .dispatch(
                channel,
                Command::Stop {
                    target: BusTarget::Layer(layer),
                    skip_animation: true,
                },
                None,
                Purpose::Plain,
            )
            .await?;
        let dispose = self
            .dispatch(
                channel,
                Command::Dispose {
                    target: BusTarget::Layer(layer),
                },
                None,
                Purpose::Plain,
            )
            .await?;
        Ok(vec![stop, dispose])
    }

    async fn clear_layer(
        &mut self,
        target: Option<(String, u32)>,
    ) -> Result<Vec<ActionOutcome>, PlayoutError> {
        self.ensure_no_restore()?;
        let (channel, layer) = match target {
            Some(t) => t,
            None => {
                let sel = self
                    .selected
                    .ok_or_else(|| PlayoutError::not_found(wording::NOTHING_SELECTED))?;
                let item = self.item(sel)?;
                self.target_of(&item)
            }
        };
        self.instance_checks(&channel, layer)?;
        let out = self.cut(&channel, layer).await?;
        self.emit(
            EventKind::Playout,
            json!({"op": "clearLayer", "channel": channel, "layer": layer}),
        );
        Ok(out)
    }

    /// While processes are absent, Dispose alone removes retained replay state; Stop stays gated.
    async fn clear_channel(&mut self, channel: &str) -> Result<Vec<ActionOutcome>, PlayoutError> {
        let running = self.gate.is_running(channel);
        if running {
            self.channel_checks(channel)?;
        }
        let layers: Vec<u32> = self
            .view(channel)
            .map(|v| {
                v.instances
                    .iter()
                    .filter(|i| !i.cued && i.layer != RESERVED_LAYER)
                    .map(|i| i.layer)
                    .collect()
            })
            .unwrap_or_default();
        let mut out = vec![];
        for layer in layers {
            if running {
                out.extend(self.cut(channel, layer).await?);
            } else {
                out.push(
                    self.dispatch(
                        channel,
                        Command::Dispose {
                            target: BusTarget::Layer(layer),
                        },
                        None,
                        Purpose::Plain,
                    )
                    .await?,
                );
            }
        }
        Ok(out)
    }

    /// CLEAR ALL: every layer of every channel except 999 (decision 7).
    async fn clear_all(&mut self) -> Result<ClearOutcome, PlayoutError> {
        self.ensure_no_restore()?;
        let channels: Vec<String> = self.layers.keys().cloned().collect();
        let mut out = ClearOutcome {
            actions: vec![],
            failed: vec![],
        };
        // The panic button attempts every channel; failures are reported, not stopped at
        // (finding 8). Channels with nothing to clear are not attempts.
        let mut attempted = 0;
        for ch in channels {
            if self.bus.channel(&ch).is_none() {
                attempted += 1;
                out.failed.push((
                    ch.clone(),
                    wording::fill(wording::CHANNEL_NOT_RUNNING, &[("n", &ch)]),
                ));
                continue;
            }
            let has_layers = self.view(&ch).is_some_and(|v| {
                v.instances
                    .iter()
                    .any(|i| !i.cued && i.layer != RESERVED_LAYER)
            });
            if !has_layers {
                continue;
            }
            attempted += 1;
            match self.clear_channel(&ch).await {
                Ok(actions) => out.actions.extend(actions),
                Err(e) => {
                    tracing::error!(channel = %ch, "clear all: {}", e.message);
                    out.failed.push((ch, e.message));
                }
            }
        }
        self.emit(
            EventKind::Playout,
            json!({"op": "clearAll", "failed": out.failed.iter().map(|(ch, _)| ch).collect::<Vec<_>>()}),
        );
        if attempted > 0 && out.failed.len() == attempted {
            let (_, note) = &out.failed[0];
            return Err(PlayoutError::failed(note.clone()));
        }
        Ok(out)
    }

    // ---- custom actions (decision 10) ----

    async fn custom_action_on(
        &mut self,
        channel: &str,
        layer: u32,
        action_id: &str,
        payload: Option<Value>,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.instance_checks(channel, layer)?;
        let inst = self.on_layer(channel, layer).cloned().expect("checked");
        let graphic = self
            .origin(channel, &inst.instance_id)
            .map(|o| o.graphic.clone())
            .or_else(|| self.graphic_by_url(&inst.graphic_url))
            .ok_or_else(|| PlayoutError::invalid(wording::ACTIONS_UNKNOWN))?;
        let action = graphic
            .action(action_id)
            .ok_or_else(|| {
                PlayoutError::invalid(wording::fill(wording::NO_SUCH_ACTION, &[("id", action_id)]))
            })?
            .clone();
        if action.schema.is_some() {
            let key = (graphic.version_hash.clone(), action.id.clone());
            let validator = match self.validators.get(&key) {
                Some(v) => v.clone(),
                None => {
                    let v = Arc::new(
                        self.graphics
                            .validator(&graphic, &action)
                            .map_err(graphic_error)?,
                    );
                    self.validators.insert(key, v.clone());
                    v
                }
            };
            let instance = payload.clone().unwrap_or_else(|| json!({}));
            let fields: Vec<crate::show::ValidationError> = validator
                .iter_errors(&instance)
                .map(|e| crate::show::ValidationError {
                    path: e.instance_path().to_string(),
                    message: e.to_string(),
                })
                .collect();
            if !fields.is_empty() {
                return Err(PlayoutError::invalid(wording::CHECK_FIELDS).with_fields(fields));
            }
        }
        let outcome = self
            .dispatch(
                channel,
                Command::Custom {
                    target: BusTarget::Layer(layer),
                    id: action.id.clone(),
                    payload,
                    skip_animation: false,
                },
                None,
                Purpose::Plain,
            )
            .await?;
        self.emit(
            EventKind::Playout,
            json!({"op": "customAction", "channel": channel, "layer": layer, "actionId": action.id, "seq": outcome.dispatched.seq}),
        );
        Ok(outcome)
    }

    // ---- OGraf Server API instances (decision 15) ----

    async fn instance_load(
        &mut self,
        channel: &str,
        layer: u32,
        graphic_id: &str,
        data: Option<Value>,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.op_checks(channel)?;
        Self::layer_checks(layer)?;
        let graphic = Arc::new(
            self.graphics
                .resolve_url(graphic_id)
                .or_else(|_| {
                    self.graphics.resolve(&GraphicRef {
                        id: Uuid::nil(),
                        version_hash: graphic_id.to_owned(),
                    })
                })
                .map_err(graphic_error)?,
        );
        self.graphics_cache
            .insert(graphic.version_hash.clone(), graphic.clone());
        let data = match data {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        };
        // Caller-supplied OGraf `instance_load` data is not item data (ADR 0174): no links, no
        // image substitution, nothing held.
        let effective = super::effective::Effective {
            data,
            warnings: vec![],
            media_warnings: vec![],
            image_urls: BTreeMap::new(),
        };
        let outcome = self
            .load(channel, layer, graphic, effective, false, None)
            .await?;
        self.record_take(channel.to_owned(), outcome.dispatched.instance_id.clone());
        Ok(outcome)
    }

    // ---- edits and live update (decisions 9, 11) ----

    /// The `show` event's payload (GAP-E3, ADR 0137 §3): the `Change` plus what a client
    /// needs to apply it without refetching the document: `items` (the affected items'
    /// content), `order` and `groups` when the rundown order, the item set or a group changed,
    /// `takeIdKeys` when the keys changed, and `show {id, name}` always. `GET /rundown` stays
    /// the resync path; the snapshot is unchanged.
    fn show_event_payload(
        &self,
        change: &Change,
        groups_changed: bool,
        keys_changed: bool,
    ) -> Value {
        let doc = self.show.document();
        let mut payload = serde_json::to_value(change).unwrap_or(Value::Null);
        let items: Vec<Value> = doc
            .items
            .iter()
            .filter(|i| change.affected_items.contains(&i.id))
            .map(|i| serde_json::to_value(&**i).unwrap_or(Value::Null))
            .collect();
        payload["items"] = Value::Array(items);
        if change.order_changed
            || !change.inserted_items.is_empty()
            || !change.removed_items.is_empty()
            || groups_changed
        {
            payload["order"] = Value::Array(
                doc.items
                    .iter()
                    .map(|i| Value::from(i.id.to_string()))
                    .collect(),
            );
            payload["groups"] = serde_json::to_value(&doc.groups).unwrap_or(Value::Null);
        }
        if keys_changed {
            payload["takeIdKeys"] = serde_json::to_value(&doc.take_id_keys).unwrap_or(Value::Null);
        }
        payload["show"] = json!({"id": self.show_id, "name": doc.name});
        payload
    }

    /// A committed document change: schedule the autosave and act on what it changed.
    async fn after_change(&mut self, before: &Show, change: &Change) {
        self.after_change_at(before, change, self.time.now().utc_us)
            .await;
    }

    /// Unlink/delete bake and compare at one timestamp, even on a display boundary.
    async fn after_change_at(&mut self, before: &Show, change: &Change, now: i64) {
        if change.is_noop() {
            return;
        }
        self.mark_dirty();
        let doc = self.show.document();
        let payload = self.show_event_payload(
            change,
            before.groups != doc.groups,
            before.take_id_keys != doc.take_id_keys,
        );
        self.emit(EventKind::Show, payload);
        for id in &change.removed_items {
            self.pending.remove(id);
            self.live.remove(id);
            self.clear_link_keys(*id);
            if self.selected == Some(*id) {
                self.selected = None;
            }
            let channels: Vec<String> = self
                .cued
                .iter()
                .filter(|(_, c)| c.item == *id)
                .map(|(ch, _)| ch.clone())
                .collect();
            for ch in channels {
                self.cued.remove(&ch);
                if self.cue_slot(&ch).is_some() {
                    let _ = self
                        .dispatch(
                            &ch,
                            Command::Dispose {
                                target: BusTarget::Cued,
                            },
                            None,
                            Purpose::Plain,
                        )
                        .await;
                }
            }
        }
        for id in &change.affected_items {
            let Some(old) = before.items.iter().find(|i| i.id == *id) else {
                continue;
            };
            let Ok(new) = self.item(*id) else {
                continue;
            };
            let retarget = old.graphic != new.graphic || old.target != new.target;
            let cued_here = self.cued.values().any(|c| c.item == *id && !c.overridden);
            if retarget && cued_here {
                // A change to an item's graphic or target re-cues it (decision 9).
                let _ = self.cue(new.clone(), None).await;
            }
            if let (Ok(old_graphic), Ok(new_graphic)) =
                (self.graphic(&old.graphic), self.graphic(&new.graphic))
            {
                let before = effective_data(
                    old,
                    &self.variables,
                    now,
                    &old_graphic.fields,
                    &self.media_view(),
                );
                let after = effective_data(
                    &new,
                    &self.variables,
                    now,
                    &new_graphic.fields,
                    &self.media_view(),
                );
                let keys = before
                    .data
                    .keys()
                    .chain(after.data.keys())
                    .filter(|k| !after.refuses(k))
                    .filter(|k| {
                        before.data.get(*k) != after.data.get(*k)
                            || before.image_urls.get(*k) != after.image_urls.get(*k)
                    })
                    .cloned()
                    .collect();
                if old.links != new.links {
                    self.enqueue_keys(&new, keys);
                } else {
                    self.note_data_change(&new, keys);
                }
            }
        }
        // ADR 0177 §6.1: new links in image fields are fetched after the 1 s debounce.
        self.media_after_change(change);
    }

    /// Data changed on `item`: live update (debounced) when on air with Live updates on; pending
    /// when off; nothing for a cued or idle item (its preload is refreshed on TAKE).
    fn note_data_change(&mut self, item: &RundownItem, keys: BTreeSet<String>) {
        if keys.is_empty() || self.on_air_of(item.id).is_empty() {
            return;
        }
        if item.live_update {
            let entry = self
                .live
                .entry(item.id)
                .or_insert_with(|| (BTreeSet::new(), Instant::now()));
            entry.0.extend(keys);
            entry.1 = Instant::now() + LIVE_UPDATE_DEBOUNCE;
        } else {
            let pending = self.pending.entry(item.id).or_default();
            let before = pending.len();
            pending.extend(keys);
            if before != pending.len() {
                self.emit(
                    EventKind::Playout,
                    json!({"op": "pending", "itemId": item.id, "keys": self.pending[&item.id]}),
                );
            }
        }
    }

    /// Resolve once at send time; each on-air instance receives only differing keys.
    async fn send_keys(
        &mut self,
        item: Uuid,
        keys: &BTreeSet<String>,
    ) -> Result<Vec<ActionOutcome>, PlayoutError> {
        let current = self.item(item)?;
        let graphic = self.graphic(&current.graphic)?;
        let effective = effective_data(
            &current,
            &self.variables,
            self.time.now().utc_us,
            &graphic.fields,
            &self.media_view(),
        );
        let mut out = vec![];
        for (ch, inst) in self.on_air_of(item) {
            if self.channel_checks(&ch).is_err() {
                continue;
            }
            let candidates: Vec<String> = keys
                .iter()
                .filter(|key| !effective.refuses(key))
                .cloned()
                .collect();
            let held = self.origin(&ch, &inst.instance_id);
            let data: Map<String, Value> = candidates
                .iter()
                .filter(|key| {
                    // Never swap on air (ADR 0177 §3.3): an image key whose typed URL is the
                    // one the instance went on with keeps the instance's held value.
                    !effective
                        .image_urls
                        .get(*key)
                        .is_some_and(|url| held.is_some_and(|o| o.images.get(*key) == Some(url)))
                })
                .filter_map(|key| {
                    let value = effective.data.get(key).cloned().unwrap_or(Value::Null);
                    (held.and_then(|o| o.data.get(key)).unwrap_or(&Value::Null) != &value)
                        .then(|| (key.clone(), value))
                })
                .collect();
            if !data.is_empty() {
                out.push(
                    self.update_on(&ch, inst.layer, Value::Object(data), false)
                        .await?,
                );
                // Record each successful dispatch even if a later channel refuses.
                self.note_link_send(item);
            }
            // An identical value is already held: advance its URL identity too (§3.3).
            self.note_sent_images(&ch, &inst.instance_id, &candidates, &effective.image_urls);
        }
        if !out.is_empty() {
            self.emit(
                EventKind::Playout,
                json!({"op": "update", "itemId": item, "keys": keys}),
            );
        }
        self.publish_health();
        Ok(out)
    }

    /// The size caps at the edit boundary (finding 2): the engine never commits, and so never
    /// writes, a show it would refuse to load.
    fn capped(&self, edit: &Edit) -> Result<(), PlayoutError> {
        crate::show::limits::check_edit(self.show.document(), edit)
            .map_err(|e| PlayoutError::invalid(e.to_string()))
    }

    async fn edit(&mut self, edit: Edit) -> Result<Change, PlayoutError> {
        self.capped(&edit)?;
        let before = self.show.document().clone();
        let change = self.show.apply(edit)?;
        self.after_change(&before, &change).await;
        Ok(change)
    }

    async fn edit_data(
        &mut self,
        item: Uuid,
        field: String,
        value: Option<Value>,
    ) -> Result<Change, PlayoutError> {
        self.typed_fields(item, vec![(field, value)]).await
    }

    /// Every data-edit entry point shares atomic linked-variable parsing and typed edits.
    async fn edit_data_many(
        &mut self,
        item: Uuid,
        fields: Vec<(String, Option<Value>)>,
    ) -> Result<Change, PlayoutError> {
        self.typed_fields(item, fields).await
    }

    /// Undo/redo guard (decision 11): refuse a step that would remove an on-air or cued item, or
    /// change its target or graphic; data-only changes follow the live-update rules.
    async fn undo_redo(&mut self, redo: bool) -> Result<Change, PlayoutError> {
        let op = if redo { "Redo" } else { "Undo" };
        let (preview, snapshot) = if redo {
            (self.show.preview_redo(), self.show.peek_redo().cloned())
        } else {
            (self.show.preview_undo(), self.show.peek_undo().cloned())
        };
        let (Some(preview), Some(snapshot)) = (preview, snapshot) else {
            return Ok(Change {
                revision: self.show.revision(),
                kind: ChangeKind::Noop,
                affected_items: vec![],
                inserted_items: vec![],
                removed_items: vec![],
                order_changed: false,
                take_id_remap: vec![],
            });
        };
        let active = |me: &Self, id: Uuid| {
            !me.on_air_of(id).is_empty() || me.cued.values().any(|c| c.item == id)
        };
        for id in &preview.removed_items {
            if active(self, *id) {
                let item = self.item(*id)?;
                return Err(PlayoutError::conflict(wording::fill(
                    wording::UNDO_WOULD_REMOVE,
                    &[("op", op), ("item", &Self::label(&item))],
                )));
            }
        }
        for id in &preview.affected_items {
            if !active(self, *id) {
                continue;
            }
            let Ok(now) = self.item(*id) else {
                continue;
            };
            if let Some(then) = snapshot.items.iter().find(|i| i.id == *id)
                && (then.graphic != now.graphic || then.target != now.target)
            {
                return Err(PlayoutError::conflict(wording::fill(
                    wording::UNDO_WOULD_CHANGE,
                    &[("op", op), ("item", &Self::label(&now))],
                )));
            }
        }
        let before = self.show.document().clone();
        let change = if redo {
            self.show.redo()
        } else {
            self.show.undo()
        };
        let Some(change) = change else {
            unreachable!("previewed above");
        };
        self.after_change(&before, &change).await;
        Ok(change)
    }

    async fn update_now(&mut self, item: Uuid) -> Result<Vec<ActionOutcome>, PlayoutError> {
        self.ensure_no_restore()?;
        let Some(keys) = self.pending.remove(&item) else {
            return Err(PlayoutError::conflict(wording::NO_PENDING_CHANGES));
        };
        self.send_keys(item, &keys).await
    }

    /// Revert the pending fields to the on-air values: one undoable edit (decision 9).
    async fn discard_pending(&mut self, item: Uuid) -> Result<Change, PlayoutError> {
        let current = self.item(item)?;
        // Off air there is nothing to revert to: refuse, apply nothing (finding 1).
        if self.on_air_of(item).is_empty() {
            return Err(PlayoutError::not_on_air(wording::fill(
                wording::ITEM_NOT_ON_AIR,
                &[("item", &Self::label(&current))],
            )));
        }
        let Some(keys) = self.pending.remove(&item) else {
            return Err(PlayoutError::conflict(wording::NO_PENDING_CHANGES));
        };
        let (on_air, images) = self
            .on_air_of(item)
            .into_iter()
            .next()
            .and_then(|(ch, v)| {
                self.origin(&ch, &v.instance_id)
                    .map(|o| (o.data.clone(), o.images.clone()))
            })
            .unwrap_or_default();
        let mut data = current.data.clone();
        for k in &keys {
            if current.links.contains_key(k) {
                continue;
            }
            // An image key reverts to the typed URL the instance went on with, never to the
            // substituted `/media/…` path (ADR 0177 §3).
            match images
                .get(k)
                .map(|url| Value::String(url.clone()))
                .or_else(|| on_air.get(k).cloned())
            {
                Some(v) => {
                    data.insert(k.clone(), v);
                }
                None => {
                    data.remove(k);
                }
            }
        }
        let revert = Edit::SetData {
            item_id: item,
            data,
        };
        self.capped(&revert)?;
        let change = self.show.apply(revert)?;
        // The revert restores on-air values: nothing to send, nothing pending. It touches one
        // item's data only (no group or key change).
        if !change.is_noop() {
            self.mark_dirty();
            let payload = self.show_event_payload(&change, false, false);
            self.emit(EventKind::Show, payload);
        }
        self.emit(
            EventKind::Playout,
            json!({"op": "discardPending", "itemId": item}),
        );
        Ok(change)
    }

    // ---- shows (decisions 2, 3) ----

    async fn new_show(&mut self, name: String) -> Result<ShowInfo, PlayoutError> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(PlayoutError::invalid(wording::SHOW_NAME_EMPTY));
        }
        self.switch_checks()?;
        self.install(Show::new(name), true, false).await?;
        Ok(self.show_info())
    }

    async fn open_show(&mut self, id: Uuid) -> Result<ShowInfo, PlayoutError> {
        if id == self.show_id {
            return Ok(self.show_info());
        }
        self.switch_checks()?;
        let files = self.files.clone();
        let loaded = tokio::task::spawn_blocking(move || files.load(id))
            .await
            .map_err(|_| PlayoutError::failed(wording::SHOW_FILE_UNREADABLE))?;
        let show = loaded.map_err(|r| {
            tracing::warn!(show = %id, detail = %r.detail, "show refused: {}", r.reason);
            let kind = if r.reason == wording::SHOW_NOT_FOUND {
                ErrorKind::NotFound
            } else {
                ErrorKind::Invalid
            };
            PlayoutError::new(kind, r.reason)
        })?;
        self.install(show, false, false).await?;
        Ok(self.show_info())
    }

    async fn save_as(&mut self, name: String) -> Result<ShowInfo, PlayoutError> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(PlayoutError::invalid(wording::SHOW_NAME_EMPTY));
        }
        self.switch_checks()?;
        let mut copy = self.show.document().clone();
        copy.id = Uuid::now_v7();
        copy.name = name;
        copy.on_air = None;
        self.install(copy, true, false).await?;
        Ok(self.show_info())
    }

    fn switch_checks(&self) -> Result<(), PlayoutError> {
        if self.anything_on_air() {
            return Err(PlayoutError::conflict(wording::CLEAR_BEFORE_OPEN));
        }
        Ok(())
    }

    /// Make `show` the open show: flush the old one, drop the old preloads, swap the journal,
    /// write the `onAir` block and the app state. `write_now` saves the file at once (a new
    /// or copied show must exist on disk before anything else refers to it).
    async fn install(
        &mut self,
        show: Show,
        write_now: bool,
        at_start: bool,
    ) -> Result<(), PlayoutError> {
        self.flush().await;
        let channels: Vec<String> = self.cued.keys().cloned().collect();
        for ch in channels {
            if self.cue_slot(&ch).is_some() {
                let _ = self
                    .dispatch(
                        &ch,
                        Command::Dispose {
                            target: BusTarget::Cued,
                        },
                        None,
                        Purpose::Plain,
                    )
                    .await;
            }
        }
        let id = show.id;
        let mut rundown = Rundown::new(show).map_err(|e| {
            tracing::warn!(show = %id, "show refused: {e}");
            PlayoutError::invalid(wording::SHOW_FILE_INVALID)
        })?;
        let variables = noplayout_datasource::VariableStore::from_persisted(
            rundown.document().variables.clone(),
            variables::wall_ms(),
            self.time.now().utc_us,
        )?;
        rundown.store_variables(variables.to_persisted())?;
        self.variables = variables;
        let mut on_air = Map::new();
        on_air.insert("journal".into(), Value::String(ShowFiles::journal_name(id)));
        rundown.store_on_air(Some(on_air));
        // Read the journal BEFORE the bus writes to it (finding 13): what it holds now is what
        // an earlier run left behind. A fresh file (new / save as) has nothing to read.
        let live = if write_now {
            vec![]
        } else {
            self.read_journal(id).await
        };
        // The journal: the bus writes nothing to the old file from here on (empty air).
        self.log = None;
        let path = self.files.journal_path(id);
        let opened = tokio::task::spawn_blocking(move || OnAirLog::open(path)).await;
        match opened {
            Ok(Ok((log, thread))) => {
                self.log = Some(log.clone());
                self.log_thread = Some(thread);
                let _ = tokio::time::timeout(BUS_TIMEOUT, self.bus.set_onair_log(Some(log))).await;
            }
            Ok(Err(e)) => {
                tracing::error!(error = %e, "cannot open the show's on-air journal; graphics will not be restorable");
                let _ = tokio::time::timeout(BUS_TIMEOUT, self.bus.set_onair_log(None)).await;
            }
            Err(_) => {}
        }
        self.show = rundown;
        self.show_id = id;
        self.selected = None;
        self.cued.clear();
        self.pending.clear();
        self.live.clear();
        self.links = link_runtime::Runtime::default();
        self.media.reset();
        self.autosave = Autosave::default();
        if at_start {
            self.offer_from(live);
        } else if !live.is_empty() {
            // Opened later, with empty air (decision 3): records an earlier run left live are
            // stale; end them so they never resurface as an offer (finding 11).
            tracing::warn!(
                show = %id,
                instances = live.len(),
                "the show's journal still listed graphics as live; ended as stale"
            );
            self.dispose_records(&live);
        }
        if write_now {
            self.save_now();
            // The answer to "new show" / "save as" waits for the file: a listing that runs on
            // another thread right after the reply must find it (PR #12, Windows CI). Start-up
            // does not wait: a slow disk must not hold the engine's start, and nothing lists
            // the folder before the handle exists.
            if !at_start {
                self.wait_for_save().await;
            }
        } else {
            // The `onAir` block went into the document; the debounce writes it.
            self.mark_dirty();
        }
        let files = self.files.clone();
        let app = tokio::task::spawn_blocking(move || files.write_app_state(Some(id))).await;
        if let Ok(Err(e)) = app {
            tracing::error!(error = %e, "cannot write app-state.json");
        }
        let info = serde_json::to_value(self.show_info()).unwrap_or(Value::Null);
        self.emit(EventKind::Show, json!({"opened": info}));
        self.emit_variables();
        // ADR 0177 §6.2: verify every pin, fetch the unpinned links, revalidate quietly.
        self.media_open_pass();
        self.publish_health();
        Ok(())
    }

    // ---- autosave (decision 2) ----

    fn mark_dirty(&mut self) {
        self.autosave.dirty = true;
        if self.autosave.failing.is_none() {
            self.autosave.due = Some(Instant::now() + AUTOSAVE_DEBOUNCE);
        }
        self.emit_autosave();
    }

    fn emit_autosave(&mut self) {
        let status = serde_json::to_value(self.autosave_status()).unwrap_or(Value::Null);
        self.emit(EventKind::Autosave, status);
        self.publish_health();
    }

    /// Serialize now, write on a blocking thread, learn the outcome by message.
    fn save_now(&mut self) {
        if self.autosave.in_flight.is_some() {
            // The write in flight re-arms the debounce when it lands (`save_done` sees the
            // moved revision); no deadline stays armed in the past (finding 5).
            self.autosave.dirty = true;
            self.autosave.due = None;
            self.autosave.retry_at = None;
            return;
        }
        self.autosave.due = None;
        self.autosave.retry_at = None;
        self.autosave.dirty = false;
        self.autosave.next_token += 1;
        let token = self.autosave.next_token;
        self.prune_media_pins();
        let bytes = ShowFiles::encode(self.show.document());
        let (show_id, revision) = (self.show_id, self.show.revision());
        let files = self.files.clone();
        let tx = self.tx.clone();
        let done = tokio::spawn(async move {
            let result = tokio::task::spawn_blocking(move || files.save_bytes(show_id, &bytes))
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = tx
                .send(Msg::SaveDone {
                    token,
                    show_id,
                    revision,
                    result: result.clone(),
                })
                .await;
            result
        });
        self.autosave.in_flight = Some(InFlight { token, done });
    }

    fn save_done(&mut self, token: u64, show_id: Uuid, revision: u64, result: Result<(), String>) {
        // Only the write this show has in flight counts; a previous show's or an already
        // joined write (the flush waited for it) changes nothing (finding 7).
        if self.autosave.in_flight.as_ref().map(|f| f.token) != Some(token) {
            return;
        }
        self.autosave.in_flight = None;
        if show_id != self.show_id {
            return;
        }
        match result {
            Ok(()) => {
                let was_failing = self.autosave.failing.take().is_some();
                if self.show.revision() != revision || self.autosave.dirty {
                    // Edited while the write was in flight: save again after the debounce.
                    self.autosave.dirty = true;
                    self.autosave.due = Some(Instant::now() + AUTOSAVE_DEBOUNCE);
                } else if was_failing {
                    tracing::info!(show = %show_id, "show saved after earlier failures");
                }
                self.emit_autosave();
            }
            Err(detail) => {
                tracing::error!(show = %show_id, error = %detail, "show save failed; retrying");
                self.autosave.dirty = true;
                self.autosave.failing = Some(wording::SAVE_FAILED.into());
                self.autosave.retry_at = Some(Instant::now() + AUTOSAVE_RETRY);
                self.emit_autosave();
            }
        }
    }

    /// Wait for the write in flight and account for it now (`save_done`): a failure goes into
    /// the autosave status and its retry as usual. The `SaveDone` message that write also
    /// posts arrives later with a token no longer in flight and changes nothing.
    async fn wait_for_save(&mut self) {
        let Some(f) = self.autosave.in_flight.as_mut() else {
            return;
        };
        let token = f.token;
        let result = match (&mut f.done).await {
            Ok(r) => r,
            Err(e) => Err(e.to_string()),
        };
        let (show_id, revision) = (self.show_id, self.show.revision());
        self.save_done(token, show_id, revision, result);
    }

    /// Write the show if it has unsaved edits, waiting for the write (show switch, shutdown).
    /// A write already in flight is waited for first, so two writes never race for the rename
    /// and the newest revision is what the file holds (finding 7).
    async fn flush(&mut self) {
        let mut in_flight_ok = None;
        if let Some(mut f) = self.autosave.in_flight.take() {
            in_flight_ok = Some(matches!((&mut f.done).await, Ok(Ok(()))));
        }
        let unsaved = self.autosave.dirty || self.autosave.failing.is_some();
        if !unsaved && in_flight_ok != Some(false) {
            if in_flight_ok == Some(true) {
                self.autosave.failing = None;
            }
            self.autosave.due = None;
            self.autosave.retry_at = None;
            return;
        }
        self.prune_media_pins();
        let bytes = ShowFiles::encode(self.show.document());
        let files = self.files.clone();
        let id = self.show_id;
        match tokio::task::spawn_blocking(move || files.save_bytes(id, &bytes)).await {
            Ok(Ok(())) => {
                self.autosave.dirty = false;
                self.autosave.failing = None;
            }
            Ok(Err(e)) => tracing::error!(show = %id, error = %e, "final show save failed"),
            Err(e) => tracing::error!(show = %id, error = %e, "final show save did not run"),
        }
        self.autosave.due = None;
        self.autosave.retry_at = None;
    }

    // ---- restore (decision 5) ----

    /// The live instances a show's journal holds (none when there is no file or it is unreadable).
    async fn read_journal(&self, id: Uuid) -> Vec<RestoredInstance> {
        let path = self.files.journal_path(id);
        let read = tokio::task::spawn_blocking(move || match onair::read(&path) {
            Ok(v) => Ok(v),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e),
        })
        .await;
        match read {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => {
                tracing::error!(error = %e, "the show's on-air journal could not be read; nothing to restore");
                vec![]
            }
            Err(_) => vec![],
        }
    }

    /// Hold the restore offer for what the start show's journal left live (decision 5).
    fn offer_from(&mut self, live: Vec<RestoredInstance>) {
        if live.is_empty() {
            return;
        }
        // Preloads and the test pattern are not offered; their records end here.
        let (offered, dropped): (Vec<_>, Vec<_>) = live
            .into_iter()
            .partition(|i| !i.cued && i.layer != RESERVED_LAYER);
        self.dispose_records(&dropped);
        if offered.is_empty() {
            return;
        }
        let gate = self.gate.clone();
        let bus = self.bus.clone();
        let running = move |ch: &str| gate.is_running(ch) && bus.channel(ch).is_some();
        let mut names: HashMap<String, String> = HashMap::new();
        for i in &offered {
            if !names.contains_key(&i.graphic_url) {
                let name = self
                    .graphic_by_url(&i.graphic_url)
                    .map(|g| g.name.clone())
                    .unwrap_or_else(|| {
                        i.graphic_url
                            .rsplit('/')
                            .next()
                            .unwrap_or(&i.graphic_url)
                            .to_owned()
                    });
                names.insert(i.graphic_url.clone(), name);
            }
        }
        let offer = RestoreOffer::build(&offered, running, |url| names[url].clone());
        tracing::info!(
            channels = offer.channels.len(),
            "graphics were on air when the engine stopped; holding the restore offer"
        );
        let payload = serde_json::to_value(&offer).unwrap_or(Value::Null);
        self.restore = Some((offer, offered));
        self.emit(EventKind::Restore, json!({"offer": payload}));
    }

    fn dispose_records(&self, instances: &[RestoredInstance]) {
        let Some(log) = &self.log else {
            return;
        };
        for i in instances {
            log.append(OnAirRecord::Dispose {
                channel: i.channel.clone(),
                instance_id: i.instance_id.clone(),
                generation: i.generation,
            });
        }
    }

    async fn restore(&mut self, accept: bool) -> Result<RestoreOutcome, PlayoutError> {
        let Some((offer, live)) = self.restore.take() else {
            return Err(PlayoutError::conflict(wording::NOTHING_ON_AIR));
        };
        let mut outcome = RestoreOutcome {
            accepted: accept,
            restored: vec![],
            failed: vec![],
            skipped: offer
                .channels
                .iter()
                .filter(|c| !c.running)
                .map(|c| c.channel.clone())
                .collect(),
        };
        let mut by_channel: BTreeMap<String, Vec<RestoredInstance>> = BTreeMap::new();
        for i in live {
            by_channel.entry(i.channel.clone()).or_default().push(i);
        }
        for (channel, mut instances) in by_channel {
            // Rundown TAKE stamps its first PlayAction, not a cue preload. Direct OGraf
            // occupancy is stamped at load, even if its first PlayAction comes much later.
            instances.sort_by_key(|i| {
                if i.origin.is_none() {
                    return i.load_seq;
                }
                i.journal
                    .iter()
                    .find(|(entry, _)| entry.method == crate::hostbus::wire::Method::PlayAction)
                    .map_or(i.load_seq, |(entry, _)| entry.seq)
            });
            let running = offer
                .channels
                .iter()
                .any(|c| c.channel == channel && c.running);
            if !accept || !running {
                self.dispose_records(&instances);
                continue;
            }
            // Origins first, so the mirror names the items as soon as the seed publishes.
            for i in &instances {
                if let Some(graphic) = self.graphic_by_url(&i.graphic_url) {
                    let mut data = match &i.data_at_load {
                        Value::Object(m) => m.clone(),
                        _ => Map::new(),
                    };
                    for (entry, _) in &i.journal {
                        if let Some(update) = entry.params["data"].as_object()
                            && entry.method == crate::hostbus::wire::Method::UpdateAction
                        {
                            for (k, v) in update {
                                data.insert(k.clone(), v.clone());
                            }
                        }
                    }
                    // The journal holds the data as dispatched; the typed URLs the instance
                    // went on with are taken as the item's current ones, so a restored
                    // instance never swaps either (ADR 0177 §3.3, §3.5).
                    let images = i
                        .origin
                        .as_ref()
                        .and_then(|o| self.item(o.item_id).ok())
                        .map(|item| {
                            effective_data(
                                &item,
                                &self.variables,
                                self.time.now().utc_us,
                                &graphic.fields,
                                &NoMedia,
                            )
                            .image_urls
                        })
                        .unwrap_or_default();
                    self.origins.insert(
                        (channel.clone(), i.instance_id.clone()),
                        Origin {
                            item: i
                                .origin
                                .as_ref()
                                .map(|o| (o.item_id, o.take_id, o.name.clone())),
                            graphic,
                            data,
                            images,
                            played: i
                                .journal
                                .iter()
                                .any(|(e, _)| e.method == crate::hostbus::wire::Method::PlayAction),
                        },
                    );
                }
                self.record_take(channel.clone(), i.instance_id.clone());
            }
            let Some(handle) = self.bus.channel(&channel) else {
                self.dispose_records(&instances);
                outcome.skipped.push(channel);
                continue;
            };
            // A channel that cannot be seeded is reported and its records stay live in the
            // journal for the next start; the others are still restored (finding 6).
            match tokio::time::timeout(SEED_TIMEOUT, handle.seed(instances.clone())).await {
                Ok(Ok(n)) => {
                    self.refresh();
                    self.repush_linked_channel(&channel);
                    outcome.restored.push((channel, n));
                }
                Ok(Err(e)) => {
                    tracing::error!(channel, error = %e, "restore: the channel could not be seeded");
                    self.forget_origins(&channel, &instances);
                    outcome.failed.push((
                        channel.clone(),
                        wording::fill(wording::CHANNEL_NOT_RESTORED, &[("n", &channel)]),
                    ));
                }
                Err(_) => {
                    tracing::error!(channel, "restore: seeding did not finish in time");
                    self.forget_origins(&channel, &instances);
                    outcome.failed.push((
                        channel.clone(),
                        wording::fill(wording::CHANNEL_NOT_RESTORED, &[("n", &channel)]),
                    ));
                }
            }
        }
        let payload = serde_json::to_value(&outcome).unwrap_or(Value::Null);
        self.emit(EventKind::Restore, json!({"answered": payload}));
        self.publish_health();
        if accept && outcome.restored.is_empty() && !outcome.failed.is_empty() {
            return Err(PlayoutError::failed(wording::CHANNEL_NOT_ANSWERING));
        }
        Ok(outcome)
    }

    /// Undo the bookkeeping of a seed that did not happen.
    fn forget_origins(&mut self, channel: &str, instances: &[RestoredInstance]) {
        for i in instances {
            self.origins
                .remove(&(channel.to_owned(), i.instance_id.clone()));
        }
        self.taken
            .retain(|(ch, id, _)| ch != channel || !instances.iter().any(|i| i.instance_id == *id));
    }
}

fn min_opt(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, None) => a,
        (None, b) => b,
    }
}

#[cfg(test)]
#[tokio::test(flavor = "multi_thread")]
async fn clear_all_reports_a_bus_removed_after_the_layers_mirror_was_read() {
    use super::tests::rig::{MapGraphics, Rig, RigOptions, hash};
    use crate::settings::fs::RealFs;

    let rig = Rig::start(RigOptions::default()).await;
    for channel in ["1", "2"] {
        let item = rig.add("Scorebug", &hash('a'), channel, 1, json!({})).await;
        rig.handle
            .take(Selector::Item { item_id: item })
            .await
            .unwrap();
    }
    rig.settle().await;
    let (tx, _rx) = mpsc::channel(1);
    let (events, _events_rx) = broadcast::channel(8);
    let mut actor = Actor::new(
        Config {
            time: crate::time::TimeSource::new(),
            data: rig.dir.clone(),
            fs: Arc::new(RealFs),
            bus: rig.bus.clone(),
            gate: rig.gate.clone(),
            graphics: Arc::new(MapGraphics::default()),
            health: rig.health.clone(),
            options: PlayoutOptions::default(),
            fetcher: Arc::new(crate::media::fetch::Fetcher::for_test(
                Arc::new(crate::media::testing::MapLookup::default()),
                None,
            )),
            lan_image_hosts: vec![],
        },
        tx,
        events,
    );
    // Exercise the race without scheduling assumptions: the mirror still has channel 1,
    // but lifecycle has removed its route before CLEAR ALL checks it.
    assert!(actor.view("1").is_some());
    assert!(rig.bus.remove_channel("1").await);
    let out = actor.clear_all().await.unwrap();
    assert_eq!(
        out.failed,
        vec![("1".into(), "Channel 1 isn't running.".into())]
    );
    assert_eq!(
        out.actions.len(),
        2,
        "channel 2 still receives Stop and Dispose"
    );
    assert!(rig.page_caught_up("2").await);
    assert!(rig.on_layer("2", 1).await.is_none());
}

fn graphic_error(e: GraphicError) -> PlayoutError {
    match e {
        GraphicError::Missing => PlayoutError::not_found(wording::GRAPHIC_MISSING),
        GraphicError::Invalid(detail) => {
            tracing::error!(detail, "graphic version unusable");
            PlayoutError::failed(wording::GRAPHIC_MISSING)
        }
    }
}

fn cmd_error(channel: &str, e: CmdError) -> PlayoutError {
    match e {
        CmdError::NoInstance(BusTarget::Layer(l)) => PlayoutError::not_on_air(wording::fill(
            wording::NOTHING_ON_LAYER,
            &[("n", channel), ("layer", &l.to_string())],
        )),
        CmdError::NoInstance(BusTarget::Cued) => {
            PlayoutError::not_on_air(wording::fill(wording::NOTHING_CUED, &[("n", channel)]))
        }
        CmdError::BadLayer(_) => PlayoutError::invalid(wording::LAYER_RESERVED),
        CmdError::BadPlay => PlayoutError::invalid(wording::CHECK_FIELDS),
        CmdError::Recovery(detail) => {
            tracing::error!(detail, "recovery metadata refused");
            PlayoutError::failed(wording::GRAPHIC_MISSING)
        }
    }
}
