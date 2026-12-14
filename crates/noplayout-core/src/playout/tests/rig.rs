//! The test rig: a `HostBus` with fake pages, a fake channel gate, graphics from a map or the
//! real library, and the `Playout` actor on top.

use crate::health::HealthState;
use crate::hostbus::state::{Command, LayerView};
use crate::hostbus::wire::{Action, HostDown, HostUp, Method, PageResult, Register, Role};
use crate::hostbus::{HostBus, PageLink};
use crate::playout::*;
use crate::settings::fs::{FaultFs, RealFs, SettingsFs};
use crate::show::{AssignmentRule, Edit, GraphicRef, ItemDraft, Position, Target};
use crate::time::TimeSource;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// Hashes the map source knows; 64 hex characters like a real content hash.
pub fn hash(c: char) -> String {
    std::iter::repeat_n(c, 64).collect()
}

pub struct FakeGate {
    pub held: Mutex<BTreeSet<String>>,
    pub stopped: Mutex<BTreeSet<String>>,
    bus: HostBus,
}
impl FakeGate {
    pub fn for_bus(bus: HostBus) -> Self {
        Self {
            held: Mutex::new(BTreeSet::new()),
            stopped: Mutex::new(BTreeSet::new()),
            bus,
        }
    }
    pub fn hold(&self, id: &str, on: bool) {
        let mut h = self.held.lock().unwrap();
        if on {
            h.insert(id.into());
        } else {
            h.remove(id);
        }
    }
    /// A channel with a retained bus actor but no running processes.
    pub fn stop(&self, id: &str) {
        self.stopped.lock().unwrap().insert(id.into());
    }
}
impl ChannelGate for FakeGate {
    fn is_running(&self, id: &str) -> bool {
        self.bus.channel(id).is_some() && !self.stopped.lock().unwrap().contains(id)
    }
    fn is_held(&self, id: &str) -> bool {
        self.held.lock().unwrap().contains(id)
    }
}

/// Graphics by hash, with schemas compiled directly (no package `$ref`s).
#[derive(Default)]
pub struct MapGraphics {
    pub by_hash: Mutex<HashMap<String, ResolvedGraphic>>,
}
impl MapGraphics {
    pub fn add(&self, hash: &str, manifest: Value) -> ResolvedGraphic {
        let url = format!(
            "/library/{hash}/{}.ograf.json",
            manifest["id"].as_str().unwrap_or("g")
        );
        let g = ResolvedGraphic::from_manifest(hash, &url, &manifest);
        self.by_hash.lock().unwrap().insert(hash.into(), g.clone());
        g
    }
}
impl GraphicSource for MapGraphics {
    fn resolve(&self, graphic: &GraphicRef) -> Result<ResolvedGraphic, GraphicError> {
        self.by_hash
            .lock()
            .unwrap()
            .get(&graphic.version_hash)
            .cloned()
            .ok_or(GraphicError::Missing)
    }
    fn resolve_url(&self, manifest_url: &str) -> Result<ResolvedGraphic, GraphicError> {
        self.by_hash
            .lock()
            .unwrap()
            .values()
            .find(|g| g.manifest_url == manifest_url || g.version_hash == manifest_url)
            .cloned()
            .ok_or(GraphicError::Missing)
    }
    fn validator(
        &self,
        _graphic: &ResolvedGraphic,
        action: &ActionSpec,
    ) -> Result<jsonschema::Validator, GraphicError> {
        let schema = action
            .schema
            .as_ref()
            .ok_or(GraphicError::Invalid("no schema".into()))?;
        jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .build(schema)
            .map_err(|e| GraphicError::Invalid(e.to_string()))
    }
}

/// The scorebug-like test graphic: one step, `addPoints` with a schema, `startClock` without.
pub fn scorebug_manifest() -> Value {
    json!({
        "id": "scorebug", "name": "Scorebug", "stepCount": 1,
        "customActions": [
            {"id": "addPoints", "name": "Add points", "schema": {"type": "object", "properties": {
                "team": {"type": "string", "enum": ["away", "home"]},
                "points": {"type": "integer", "minimum": -3, "maximum": 3}}}},
            {"id": "startClock", "name": "Start clock", "schema": null}
        ]
    })
}
/// A two-step graphic without actions.
pub fn matchup_manifest() -> Value {
    json!({"id": "matchup", "name": "Matchup", "stepCount": 2})
}
/// An unbounded graphic.
pub fn ticker_manifest() -> Value {
    json!({"id": "ticker", "name": "Ticker", "stepCount": -1,
           "customActions": [{"id": "nextItem", "name": "Next item", "schema": null}]})
}

#[derive(Debug, Clone, PartialEq)]
pub struct FakeInstance {
    pub generation: u64,
    pub layer: u32,
    pub cued: bool,
    pub data: Value,
    pub step: Option<u64>,
}

#[derive(Default)]
pub struct PageState {
    /// Every live `Action` the page received, in order.
    pub actions: Vec<Action>,
    pub instances: HashMap<String, FakeInstance>,
    pub snapshots: usize,
    /// The `lastSeq` of the latest Snapshot applied (replayed seqs are not in `actions`).
    pub synced_seq: u64,
    /// Do not answer `stopAction`s (OUT's 5 s fallback).
    pub hold_stops: bool,
    /// Do not answer `playAction`s (a result still in flight).
    pub hold_plays: bool,
    pub closed: Option<u16>,
}

/// A fake OGraf page: answers every action like a graphic would (steps, `addPoints`, data
/// merges) and rebuilds from a `Snapshot`.
#[derive(Clone)]
pub struct FakePage(pub Arc<Mutex<PageState>>);

impl FakePage {
    pub fn state(&self) -> std::sync::MutexGuard<'_, PageState> {
        self.0.lock().unwrap()
    }
    pub fn methods(&self) -> Vec<Method> {
        self.state().actions.iter().map(|a| a.method).collect()
    }
    pub fn instance_on(&self, layer: u32) -> Option<FakeInstance> {
        self.state()
            .instances
            .values()
            .find(|i| !i.cued && i.layer == layer)
            .cloned()
    }

    fn apply(state: &mut PageState, a: &Action, replay: bool) -> Option<PageResult> {
        let mut result = PageResult {
            seq: a.seq,
            instance_id: a.instance_id.clone(),
            generation: a.generation,
            status_code: 200,
            status_message: None,
            current_step: None,
            payload: None,
            replay,
        };
        match a.method {
            Method::Load => {
                state.instances.insert(
                    a.instance_id.clone(),
                    FakeInstance {
                        generation: a.generation,
                        layer: a.params["layer"].as_u64().unwrap_or(0) as u32,
                        cued: a.params["cued"].as_bool().unwrap_or(false),
                        data: a.params["data"].clone(),
                        step: None,
                    },
                );
            }
            Method::Dispose => {
                state.instances.remove(&a.instance_id);
                return None;
            }
            Method::PlayAction => {
                let Some(_) = state.instances.get_mut(&a.instance_id) else {
                    result.status_code = 404;
                    return Some(result);
                };
                let held = state.hold_plays && !replay;
                if let Some(layer) = a.params["layer"].as_u64() {
                    // A cued instance goes on air at its layer; the page retires the holder.
                    let id = a.instance_id.clone();
                    state
                        .instances
                        .retain(|k, v| *k == id || v.cued || v.layer != layer as u32);
                    let i = state.instances.get_mut(&id).unwrap();
                    i.cued = false;
                    i.layer = layer as u32;
                }
                let i = state.instances.get_mut(&a.instance_id).unwrap();
                let step = match (a.params["goto"].as_u64(), a.params["delta"].as_i64()) {
                    (Some(g), _) => g,
                    (None, Some(d)) => match i.step {
                        None => 0,
                        Some(s) => (s as i64 + d).max(0) as u64,
                    },
                    (None, None) => i.step.map_or(0, |s| s + 1),
                };
                i.step = Some(step);
                result.current_step = Some(step);
                if held {
                    return None;
                }
            }
            Method::StopAction => {
                if state.hold_stops && !replay {
                    return None;
                }
                if let Some(i) = state.instances.get_mut(&a.instance_id) {
                    i.step = None;
                }
            }
            Method::UpdateAction => {
                if let Some(i) = state.instances.get_mut(&a.instance_id)
                    && let Some(d) = a.params["data"].as_object()
                {
                    for (k, v) in d {
                        i.data[k] = v.clone();
                    }
                }
            }
            Method::CustomAction => {
                if let Some(i) = state.instances.get_mut(&a.instance_id)
                    && a.params["id"] == "addPoints"
                {
                    let team = a.params["payload"]["team"].as_str().unwrap_or("home");
                    let key = format!("{team}Score");
                    let points = a.params["payload"]["points"].as_i64().unwrap_or(0);
                    let now = i.data[&key].as_i64().unwrap_or(0);
                    i.data[&key] = json!(now + points);
                }
            }
        }
        Some(result)
    }

    pub fn spawn(mut link: PageLink) -> Self {
        let page = Self(Arc::new(Mutex::new(PageState::default())));
        let state = page.0.clone();
        tokio::spawn(async move {
            while let Some(msg) = link.recv().await {
                let msg = match msg {
                    Ok(m) => m,
                    Err(code) => {
                        state.lock().unwrap().closed = Some(code);
                        break;
                    }
                };
                match msg {
                    HostDown::Action(a) => {
                        let result = {
                            let mut s = state.lock().unwrap();
                            s.actions.push(a.clone());
                            Self::apply(&mut s, &a, false)
                        };
                        if let Some(r) = result {
                            link.send(HostUp::Result(r)).await;
                        }
                    }
                    HostDown::Snapshot(snap) => {
                        let results = {
                            let mut s = state.lock().unwrap();
                            s.snapshots += 1;
                            s.synced_seq = s.synced_seq.max(snap.last_seq);
                            s.instances.clear();
                            let mut replay = vec![];
                            for l in snap.layers.iter().chain(snap.cued.iter()) {
                                s.instances.insert(
                                    l.instance_id.clone(),
                                    FakeInstance {
                                        generation: l.generation,
                                        layer: l.layer,
                                        cued: snap
                                            .cued
                                            .as_ref()
                                            .is_some_and(|c| c.instance_id == l.instance_id),
                                        data: l.data_at_load.clone(),
                                        step: None,
                                    },
                                );
                                for e in &l.journal {
                                    if e.quarantined {
                                        continue;
                                    }
                                    replay.push(Action {
                                        revision: snap.revision,
                                        seq: e.seq,
                                        ts: e.ts.clone(),
                                        instance_id: l.instance_id.clone(),
                                        generation: l.generation,
                                        method: e.method,
                                        params: e.params.clone(),
                                    });
                                }
                            }
                            replay.sort_by_key(|a| a.seq);
                            let mut results = vec![];
                            for a in &replay {
                                if let Some(r) = Self::apply(&mut s, a, true) {
                                    results.push(r);
                                }
                            }
                            results
                        };
                        for r in results {
                            link.send(HostUp::Result(r)).await;
                        }
                        link.send(HostUp::Synced { seq: snap.last_seq }).await;
                    }
                    HostDown::TimeSync { .. } | HostDown::Checkpoint { .. } => {}
                }
            }
        });
        page
    }
}

pub struct Rig {
    pub dir: PathBuf,
    pub bus: HostBus,
    pub gate: Arc<FakeGate>,
    pub health: HealthState,
    pub handle: PlayoutHandle,
    pub pages: BTreeMap<String, FakePage>,
}

pub struct RigOptions {
    pub channels: Vec<&'static str>,
    /// Channels that get an authoritative fake program page (the rest have no renderer).
    pub program_pages: Vec<&'static str>,
    pub fs: Arc<dyn SettingsFs>,
    pub dir: Option<PathBuf>,
    pub options: PlayoutOptions,
    pub graphics: Option<Arc<MapGraphics>>,
    /// A real library for the bus (recovery metadata for loads and seeds).
    pub library: Option<crate::library::Library>,
}

/// A filesystem whose `sync_file` on paths matching `hold` blocks until released: a slow or
/// stalled disk for the autosave tests (findings 5 and 7).
pub struct GatedFs {
    inner: Arc<dyn SettingsFs>,
    hold: String,
    gate: Arc<(Mutex<bool>, std::sync::Condvar)>,
}
impl GatedFs {
    pub fn new(inner: Arc<dyn SettingsFs>, hold: &str) -> (Self, GateKey) {
        let gate = Arc::new((Mutex::new(true), std::sync::Condvar::new()));
        (
            Self {
                inner,
                hold: hold.into(),
                gate: gate.clone(),
            },
            GateKey(gate),
        )
    }
}
#[derive(Clone)]
pub struct GateKey(Arc<(Mutex<bool>, std::sync::Condvar)>);
impl GateKey {
    pub fn release(&self) {
        *self.0.0.lock().unwrap() = false;
        self.0.1.notify_all();
    }
    /// Close the gate again: the next matching `sync_file` blocks until `release`.
    pub fn close(&self) {
        *self.0.0.lock().unwrap() = true;
    }
}
impl SettingsFs for GatedFs {
    fn create(&self, path: &std::path::Path) -> std::io::Result<()> {
        self.inner.create(path)
    }
    fn write(&self, path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
        self.inner.write(path, bytes)
    }
    fn sync_file(&self, path: &std::path::Path) -> std::io::Result<()> {
        if path.to_string_lossy().contains(&self.hold) {
            let mut closed = self.gate.0.lock().unwrap();
            while *closed {
                closed = self.gate.1.wait(closed).unwrap();
            }
        }
        self.inner.sync_file(path)
    }
    fn rename(&self, from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        self.inner.rename(from, to)
    }
    fn sync_dir(&self, path: &std::path::Path) -> std::io::Result<()> {
        self.inner.sync_dir(path)
    }
    fn read(&self, path: &std::path::Path) -> std::io::Result<Vec<u8>> {
        self.inner.read(path)
    }
    fn len(&self, path: &std::path::Path) -> std::io::Result<u64> {
        self.inner.len(path)
    }
    fn modified(&self, path: &std::path::Path) -> std::io::Result<std::time::SystemTime> {
        self.inner.modified(path)
    }
    fn remove(&self, path: &std::path::Path) -> std::io::Result<()> {
        self.inner.remove(path)
    }
    fn list(&self, path: &std::path::Path) -> std::io::Result<Vec<PathBuf>> {
        self.inner.list(path)
    }
    fn mkdir(&self, path: &std::path::Path) -> std::io::Result<()> {
        self.inner.mkdir(path)
    }
}

impl Default for RigOptions {
    fn default() -> Self {
        Self {
            channels: vec!["1", "2"],
            program_pages: vec!["1", "2"],
            fs: Arc::new(RealFs),
            dir: None,
            options: PlayoutOptions {
                open_last_show: true,
                after_take_select_next: false,
            },
            graphics: None,
            library: None,
        }
    }
}

pub fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("np-playout-{tag}-{}", crate::new_token()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A valid stored item with Take ID `n`, named `I{n-1}` (what `Edit::Add` of `I0, I1, …` to an
/// empty show assigns), for show files written before the engine starts.
pub fn stored_item(n: u16) -> Arc<crate::show::RundownItem> {
    let d = Rig::draft(&format!("I{}", n - 1), &hash('a'), "1", 1, json!({}));
    Arc::new(crate::show::RundownItem {
        id: Uuid::now_v7(),
        take_id: n,
        name: d.name,
        group_id: None,
        graphic: d.graphic,
        data: d.data,
        target: d.target,
        live_update: true,
        mappings: vec![],
        pinned_actions: vec![],
        links: Default::default(),
        hidden_actions: vec![],
    })
}

/// Write `show` into `dir`'s shows folder and name it the last show, so the next start opens
/// it. Big fixtures built this way are read at start, outside any `HANDLE_TIMEOUT` deadline.
pub fn seed_last_show(dir: &std::path::Path, show: &crate::show::Show) {
    let shows = dir.join("shows");
    std::fs::create_dir_all(&shows).unwrap();
    std::fs::write(
        shows.join(format!("{}{SHOW_SUFFIX}", show.id)),
        crate::playout::files::ShowFiles::encode(show),
    )
    .unwrap();
    std::fs::write(
        dir.join(APP_STATE_FILE),
        serde_json::to_vec(&AppState {
            schema_version: 1,
            last_show_id: Some(show.id),
        })
        .unwrap(),
    )
    .unwrap();
}

impl Rig {
    pub async fn start(opts: RigOptions) -> Self {
        let dir = opts.dir.unwrap_or_else(|| temp_dir("rig"));
        let time = TimeSource::new();
        let bus =
            HostBus::start_with_library(&opts.channels, time.clone(), None, None, opts.library);
        let mut pages = BTreeMap::new();
        for ch in &opts.program_pages {
            pages.insert((*ch).to_owned(), Self::program_page(&bus, ch).await);
        }
        let gate = Arc::new(FakeGate::for_bus(bus.clone()));
        let graphics: Arc<MapGraphics> = opts.graphics.unwrap_or_else(|| {
            let g = MapGraphics::default();
            g.add(&hash('a'), scorebug_manifest());
            g.add(&hash('b'), matchup_manifest());
            g.add(&hash('c'), ticker_manifest());
            Arc::new(g)
        });
        let health = HealthState::new();
        let handle = Playout::start(Config {
            time,
            data: dir.clone(),
            fs: opts.fs,
            bus: bus.clone(),
            gate: gate.clone(),
            graphics: graphics.clone(),
            health: health.clone(),
            options: opts.options,
        })
        .await;
        Self {
            dir,
            bus,
            gate,
            health,
            handle,
            pages,
        }
    }

    pub async fn program_page(bus: &HostBus, ch: &str) -> FakePage {
        let handle = bus.channel(ch).unwrap();
        let inc = handle.new_incarnation(format!("tok-{ch}")).await.unwrap();
        handle.promote(inc).await;
        let link = bus
            .attach_page(
                ch,
                true,
                Register {
                    channel: ch.into(),
                    role: Role::Program,
                    host_version: "0.0.1".into(),
                    last_seq: None,
                    inc: Some(inc),
                    token: Some(format!("tok-{ch}")),
                },
            )
            .await
            .unwrap();
        FakePage::spawn(link)
    }

    pub fn page(&self, ch: &str) -> &FakePage {
        &self.pages[ch]
    }

    pub fn draft(name: &str, hash: &str, channel: &str, layer: u32, data: Value) -> ItemDraft {
        ItemDraft {
            name: name.into(),
            graphic: GraphicRef {
                id: Uuid::now_v7(),
                version_hash: hash.into(),
            },
            data: match data {
                Value::Object(m) => m,
                _ => Map::new(),
            },
            target: Target {
                channel_id: channel.into(),
                layer,
            },
            live_update: true,
            mappings: vec![],
            pinned_actions: vec![],
        }
    }

    /// Add one item at the end of the show (ungrouped) and return its id.
    pub async fn add(
        &self,
        name: &str,
        hash: &str,
        channel: &str,
        layer: u32,
        data: Value,
    ) -> Uuid {
        self.handle
            .edit(Edit::Add {
                items: vec![Self::draft(name, hash, channel, layer, data)],
                position: Position::end(None),
                rule: AssignmentRule::HighestPlusOne,
            })
            .await
            .unwrap()
            .inserted_items[0]
    }

    pub async fn take_id(&self, item: Uuid) -> u16 {
        self.handle
            .document()
            .await
            .unwrap()
            .items
            .iter()
            .find(|i| i.id == item)
            .unwrap()
            .take_id
    }

    /// Wait until every channel's pending results are in, then let the actor sync.
    pub async fn settle(&self) {
        for _ in 0..200 {
            let mut pending = 0;
            // Never hold the watch's read guard across an await: the bus actor writes it.
            let channels: Vec<String> = self.bus.layers_watch().borrow().keys().cloned().collect();
            for ch in &channels {
                if let Some(h) = self.bus.channel(ch)
                    && let Ok(v) = h.inspect().await
                {
                    pending += v.instances.iter().map(|i| i.pending).sum::<usize>();
                }
            }
            if pending == 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
        for _ in 0..3 {
            tokio::task::yield_now().await;
        }
        let _ = self.handle.snapshot().await;
        let channels: Vec<String> = self.pages.keys().cloned().collect();
        for ch in channels {
            self.page_caught_up(&ch).await;
        }
    }

    /// The barrier between the bus and the fake page: true once the page has received every
    /// seq the bus dispatched on `ch` (a dispatched dispose empties the mirror before the page
    /// has recorded it). A channel without a page is trivially caught up.
    pub async fn page_caught_up(&self, ch: &str) -> bool {
        let Some(page) = self.pages.get(ch) else {
            return true;
        };
        for _ in 0..1000 {
            let last = self.last_seq(ch).await;
            let seen = {
                let s = page.state();
                s.actions
                    .iter()
                    .map(|a| a.seq)
                    .max()
                    .unwrap_or(0)
                    .max(s.synced_seq)
            };
            if seen >= last {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        false
    }

    pub async fn last_seq(&self, ch: &str) -> u64 {
        self.bus
            .channel(ch)
            .unwrap()
            .inspect()
            .await
            .unwrap()
            .last_seq
    }

    pub async fn layers(&self, ch: &str) -> Vec<LayerView> {
        let rx = self.bus.layers_watch();
        let guard = rx.borrow();
        guard[ch].instances.clone()
    }

    pub async fn on_layer(&self, ch: &str, layer: u32) -> Option<LayerView> {
        self.layers(ch)
            .await
            .into_iter()
            .find(|i| !i.cued && i.layer == layer)
    }

    pub async fn cued(&self, ch: &str) -> Option<LayerView> {
        self.layers(ch).await.into_iter().find(|i| i.cued)
    }

    /// Wait (up to 2 s) until `cond` holds.
    pub async fn wait_until<F: Future<Output = bool>>(&self, mut cond: impl FnMut() -> F) -> bool {
        for _ in 0..1000 {
            if cond().await {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        false
    }

    /// Wait (up to 2 s of real or paused time) until nothing is on `layer` of `ch`: OUT's
    /// dispose follows the stop's result through the relay task.
    pub async fn wait_gone(&self, ch: &str, layer: u32) -> bool {
        for _ in 0..1000 {
            if self.on_layer(ch, layer).await.is_none() {
                // The mirror drops the layer at dispatch; the page records the dispose later.
                return self.page_caught_up(ch).await;
            }
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        false
    }

    /// Load something on the reserved layer the way the test-pattern route does.
    pub async fn test_pattern_on(&self, ch: &str) {
        let h = self.bus.channel(ch).unwrap();
        h.command(Command::Load {
            layer: crate::testpattern::LAYER,
            graphic_url: crate::testpattern::manifest_url(),
            data: None,
            cued: false,
        })
        .await
        .unwrap();
    }

    pub fn fault_fs() -> FaultFs {
        FaultFs::default()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
