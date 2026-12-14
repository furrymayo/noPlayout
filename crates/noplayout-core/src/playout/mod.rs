//! The playout engine (PLAN §2.7, §7 M4 tasks 2-persistence, 3 and 7; ADR 0122, ADR 0123).
//!
//! One [`Playout`] actor per engine owns the open show ([`crate::show::Rundown`]), its files,
//! the per-channel cue state and the event stream. [`PlayoutHandle`] (cheap to clone) is the
//! ONLY API for show edits and playout ops; package E maps HTTP, RossTalk and Tauri onto it.
//! Every method returns `Result<_, PlayoutError>` whose `kind` E maps to a status without
//! string matching.
//!
//! Layout: `error` (kinds and UI.md words), `graphics` (manifest facts from the library),
//! `files` (show files and app state through the atomic-write layer), `events` (stream and
//! snapshot), `restore` (the cold-start offer), `actor` (the state machine).

mod actor;
pub mod effective;
mod error;
mod events;
mod files;
mod graphics;
mod restore;
#[cfg(test)]
pub(crate) mod tests;

pub use actor::media_runtime::{
    MEDIA_FETCH_DEBOUNCE, MediaCopy, MediaEntry, MediaList, MediaPrevious,
    MediaRefreshOutcome, MediaState, MediaSummary, MediaTrigger, MediaDelivery, MediaFieldUse, OnAirHold,
};
pub use actor::variables::{
    UnlinkedField, VariableAdded, VariableChanged, VariableDeleted, VariableView, VariableViewData,
    VariablesEvent, VariablesResponse,
};
pub use actor::{
    AUTOSAVE_DEBOUNCE, AUTOSAVE_RETRY, ActionOutcome, AdvanceOutcome, ClearOutcome, CueOutcome,
    Expect, JOURNAL_WARN_ENTRIES, KeyOutcome, LIVE_UPDATE_DEBOUNCE, OUT_DISPOSE_FALLBACK,
    RestoreOutcome, TakeOutcome,
};
pub use error::{ErrorKind, FieldError, PlayoutError, wording};
pub use events::*;
pub use files::{APP_STATE_FILE, AppState, JOURNAL_SUFFIX, SHOW_SUFFIX, ShowSummary};
pub use graphics::{ActionSpec, GraphicError, GraphicSource, LibraryGraphics, ResolvedGraphic};
pub use restore::{RestoreChannel, RestoreInstance, RestoreOffer};

use crate::health::HealthState;
use crate::hostbus::HostBus;
use crate::settings::fs::SettingsFs;
use crate::show::{Change, Edit, Show, Target};
use actor::{Actor, Msg, Reply};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, oneshot};
use uuid::Uuid;

/// A request the actor has not answered by then is reported as failed (the actor itself never
/// waits on a page result, so this only fires if the engine is wedged).
pub const HANDLE_TIMEOUT: Duration = Duration::from_secs(10);

/// What the engine needs to know about a channel beyond the host bus (decision 12): the
/// channel manager implements it; tests use a fake.
pub trait ChannelGate: Send + Sync + 'static {
    /// The channel has running processes (not merely a retained bus actor).
    fn is_running(&self, id: &str) -> bool;
    /// A settings transaction holds the channel (ADR 0121 §3): playout refuses with `Held`.
    fn is_held(&self, id: &str) -> bool;
}

impl ChannelGate for crate::channels::ChannelManager {
    fn is_running(&self, id: &str) -> bool {
        crate::channels::ChannelManager::is_running(self, id)
    }
    fn is_held(&self, id: &str) -> bool {
        crate::channels::ChannelManager::is_held(self, id)
    }
}

/// The settings the engine reads (`ui.openLastShow`, `ui.afterTakeSelectNext`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayoutOptions {
    pub open_last_show: bool,
    pub after_take_select_next: bool,
}

impl From<&crate::settings::Ui> for PlayoutOptions {
    fn from(ui: &crate::settings::Ui) -> Self {
        Self {
            open_last_show: ui.open_last_show,
            after_take_select_next: ui.after_take_select_next,
        }
    }
}

pub struct Config {
    /// The engine's data directory (`shows/`, `app-state.json` live under it).
    pub data: PathBuf,
    /// The engine's shared time source, also used by the host bus (ADR 0047).
    pub time: crate::time::TimeSource,
    pub fs: Arc<dyn SettingsFs>,
    pub bus: HostBus,
    pub gate: Arc<dyn ChannelGate>,
    pub graphics: Arc<dyn GraphicSource>,
    pub health: HealthState,
    pub options: PlayoutOptions,
    /// The guarded image fetcher (ADR 0177 §4); tests inject one with a test resolver.
    pub fetcher: Arc<crate::media::fetch::Fetcher>,
    /// The settings list `media.lanImageHosts` at start (§5.1).
    pub lan_image_hosts: Vec<String>,
}

/// Which item an op acts on (decision 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Selector {
    /// The UI's selection (the most recent cue across channels).
    Selected,
    /// The item cued on that channel.
    Channel {
        channel: String,
    },
    Item {
        item_id: Uuid,
    },
    TakeId {
        take_id: u16,
    },
    /// Whatever is on air on that layer (GAP-E2, ADR 0137 §2): the strip's [■] and NEXT STEP
    /// on an "API: …" instance or any chip, without changing the selection. `out` and
    /// `next-step` only; TAKE needs an item.
    Layer {
        channel: String,
        layer: u32,
    },
}

/// RossTalk's partial `takeid:buffer:layer` override (ADR 0127 §5): an absent half is the
/// item's own; an override equal to the item's target is a plain cue.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CueOverride {
    pub channel_id: Option<String>,
    pub layer: Option<u32>,
}

/// `UP` / `DOWN` (and the `selectPrevious` / `selectNext` hotkeys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Previous,
    Next,
}

/// Which on-air instance a custom action goes to (decision 10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ActionTarget {
    Instance { channel: String, layer: u32 },
    Item { item_id: Uuid },
    TakeId { take_id: u16 },
}

/// Handle to the engine's one playout actor. Cheap to clone.
#[derive(Clone)]
pub struct PlayoutHandle {
    tx: mpsc::Sender<Msg>,
    events: broadcast::Sender<PlayoutEvent>,
}

/// The actor and its handle.
pub struct Playout;

impl Playout {
    /// Start the actor: opens the last show (or a new one), reads its journal for the restore
    /// offer and points the host bus at its journal file before the handle is returned.
    pub async fn start(cfg: Config) -> PlayoutHandle {
        let (tx, rx) = mpsc::channel(256);
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        let mut actor = Actor::new(cfg, tx.clone(), events.clone());
        actor.start().await;
        tokio::spawn(actor.run(rx));
        PlayoutHandle { tx, events }
    }
}

impl PlayoutHandle {
    async fn ask<T>(&self, f: impl FnOnce(Reply<T>) -> Msg) -> Result<T, PlayoutError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(f(reply))
            .await
            .map_err(|_| PlayoutError::failed(wording::ENGINE_STOPPED))?;
        match tokio::time::timeout(HANDLE_TIMEOUT, rx).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err(PlayoutError::failed(wording::ENGINE_STOPPED)),
            Err(_) => Err(PlayoutError::failed(wording::ENGINE_NOT_ANSWERING)),
        }
    }

    // ---- shows (decision 2, 3) ----

    pub async fn list_shows(&self) -> Result<Vec<ShowSummary>, PlayoutError> {
        self.ask(Msg::ListShows).await
    }
    pub async fn new_show(&self, name: &str) -> Result<ShowInfo, PlayoutError> {
        self.ask(|r| Msg::NewShow(name.to_owned(), r)).await
    }
    pub async fn open_show(&self, id: Uuid) -> Result<ShowInfo, PlayoutError> {
        self.ask(|r| Msg::OpenShow(id, r)).await
    }
    pub async fn save_as(&self, name: &str) -> Result<ShowInfo, PlayoutError> {
        self.ask(|r| Msg::SaveAs(name.to_owned(), r)).await
    }
    pub async fn rename_show(&self, name: &str) -> Result<Change, PlayoutError> {
        self.edit(Edit::RenameShow {
            name: name.to_owned(),
        })
        .await
    }
    /// A copy of the open document (items shared by pointer, ADR 0118 §2).
    pub async fn document(&self) -> Result<Show, PlayoutError> {
        self.ask(Msg::Document).await
    }
    /// What `Edit::Renumber(spec)` would assign, without changing anything (GAP-E4; the
    /// Renumber dialog's "New Take IDs: 10–15"). A collision is the edit's own conflict.
    pub async fn preview_renumber(
        &self,
        spec: crate::show::Renumber,
    ) -> Result<crate::show::RenumberPreview, PlayoutError> {
        self.ask(|r| Msg::PreviewRenumber(spec, r)).await
    }
    /// Write the open show now instead of after the autosave debounce (M4-E, `POST
    /// /api/v1/shows/save`). The write finishes in the background; the returned status is
    /// `saving` until `SaveDone`, then an `Autosave` event follows.
    pub async fn save_now(&self) -> Result<AutosaveStatus, PlayoutError> {
        self.ask(Msg::SaveNow).await
    }

    // ---- edits (decisions 9, 11) ----

    pub async fn edit(&self, edit: Edit) -> Result<Change, PlayoutError> {
        self.ask(|r| Msg::Edit(edit, r)).await
    }
    /// Data-panel typing on one field (`None` removes it); coalesces in the undo journal.
    pub async fn edit_data(
        &self,
        item_id: Uuid,
        field: &str,
        value: Option<Value>,
    ) -> Result<Change, PlayoutError> {
        self.ask(|r| Msg::EditData(item_id, field.to_owned(), value, r))
            .await
    }
    /// Several fields of one item as ONE edit (`PATCH …/data`, M4-E; review R-E finding 2):
    /// every field is validated before any is applied, so a refused patch changes nothing;
    /// the result is one `Change`, one undo entry and one live-update tick. A single field
    /// takes the typing path of [`Self::edit_data`].
    pub async fn edit_data_many(
        &self,
        item_id: Uuid,
        fields: Vec<(String, Option<Value>)>,
    ) -> Result<Change, PlayoutError> {
        self.ask(|r| Msg::EditDataMany(item_id, fields, r)).await
    }
    pub async fn undo(&self) -> Result<Change, PlayoutError> {
        self.ask(Msg::Undo).await
    }
    pub async fn redo(&self) -> Result<Change, PlayoutError> {
        self.ask(Msg::Redo).await
    }
    /// Send an item's pending changes (Live updates off) to its on-air instances.
    pub async fn update_now(&self, item_id: Uuid) -> Result<Vec<ActionOutcome>, PlayoutError> {
        self.ask(|r| Msg::UpdateNow(item_id, r)).await
    }
    /// Revert an item's pending fields to the on-air values (an undoable edit).
    pub async fn discard_pending(&self, item_id: Uuid) -> Result<Change, PlayoutError> {
        self.ask(|r| Msg::DiscardPending(item_id, r)).await
    }

    // ---- playout (decisions 6–8) ----

    pub async fn cue(&self, item_id: Uuid) -> Result<CueOutcome, PlayoutError> {
        self.ask(|r| Msg::Cue(item_id, None, r)).await
    }
    pub async fn take(&self, selector: Selector) -> Result<TakeOutcome, PlayoutError> {
        self.ask(|r| Msg::Take(selector, r)).await
    }
    pub async fn take_and_advance(
        &self,
        selector: Selector,
    ) -> Result<AdvanceOutcome, PlayoutError> {
        self.ask(|r| Msg::TakeAndAdvance(selector, r)).await
    }
    /// `None` = the selected item if on air, else the most recently taken item still on air.
    pub async fn next_step(
        &self,
        selector: Option<Selector>,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|r| Msg::NextStep(selector, r)).await
    }
    pub async fn out(&self, selector: Option<Selector>) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|r| Msg::Out(selector, r)).await
    }
    /// `None` = the selected item's layer.
    pub async fn clear_layer(
        &self,
        target: Option<(String, u32)>,
    ) -> Result<Vec<ActionOutcome>, PlayoutError> {
        self.ask(|r| Msg::ClearLayer(target, r)).await
    }
    /// Every running channel is attempted; `failed` lists the ones that refused.
    pub async fn clear_all(&self) -> Result<ClearOutcome, PlayoutError> {
        self.ask(Msg::ClearAll).await
    }

    // ---- Take ID routes (decision 8) ----

    /// `target` is RossTalk's `CUE takeid:buffer:layer` override for this one cue.
    pub async fn takeid_cue(
        &self,
        n: u16,
        target: Option<Target>,
    ) -> Result<CueOutcome, PlayoutError> {
        self.ask(|r| Msg::TakeIdCue(n, target, r)).await
    }
    /// Cue and take in one (the Stream Deck route).
    pub async fn takeid_take(&self, n: u16) -> Result<TakeOutcome, PlayoutError> {
        self.ask(|r| Msg::TakeIdTake(n, None, r)).await
    }
    /// RossTalk `CUE id:fb[:layer]` / `SEQI id:layer`: cue with a partial override.
    pub async fn takeid_cue_at(
        &self,
        n: u16,
        over: CueOverride,
    ) -> Result<CueOutcome, PlayoutError> {
        self.ask(|r| Msg::TakeIdCueAt(n, over, r)).await
    }
    /// RossTalk `TAKE id[:fb[:layer]]` / `SEQI` / `GPI`: cue with the override, then take.
    pub async fn takeid_take_at(
        &self,
        n: u16,
        over: Option<CueOverride>,
    ) -> Result<TakeOutcome, PlayoutError> {
        self.ask(|r| Msg::TakeIdTake(n, over, r)).await
    }
    /// RossTalk `CUE` with no arguments: cue (re-preload) the selected item.
    pub async fn cue_selected(&self) -> Result<CueOutcome, PlayoutError> {
        self.ask(Msg::CueSelected).await
    }
    /// RossTalk `UP` / `DOWN`: select (cue) the previous or next rundown item, clamped at the
    /// ends; the first item when nothing is selected.
    pub async fn select_adjacent(&self, direction: Direction) -> Result<CueOutcome, PlayoutError> {
        self.ask(|r| Msg::SelectAdjacent(direction, r)).await
    }
    /// RossTalk `CLFB fb:layer` / `LAYEROFF`: OUT whatever is on that layer.
    pub async fn out_layer(
        &self,
        channel: &str,
        layer: u32,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|r| Msg::OutLayer(channel.to_owned(), layer, r))
            .await
    }
    pub async fn takeid_next_step(&self, n: u16) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|r| Msg::TakeIdNextStep(n, r)).await
    }
    pub async fn takeid_out(&self, n: u16) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|r| Msg::TakeIdOut(n, r)).await
    }
    /// D-032 (b): a custom action on the item's on-air instance.
    pub async fn takeid_action(
        &self,
        n: u16,
        action_id: &str,
        payload: Option<Value>,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|r| Msg::TakeIdAction(n, action_id.to_owned(), payload, r))
            .await
    }

    /// A Take ID key from the show's `takeIdKeys[]`: cue, or cue and take.
    pub async fn take_id_key(&self, key: &str) -> Result<KeyOutcome, PlayoutError> {
        self.ask(|r| Msg::TakeIdKey(key.to_owned(), r)).await
    }

    // ---- custom actions (decision 10) ----

    pub async fn custom_action(
        &self,
        target: ActionTarget,
        action_id: &str,
        payload: Option<Value>,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|r| Msg::CustomAction(target, action_id.to_owned(), payload, r))
            .await
    }

    // ---- OGraf Server API instances (decision 15, PLAN §2.9.1) ----

    pub async fn instance_load(
        &self,
        channel: &str,
        layer: u32,
        graphic_id: &str,
        data: Option<Value>,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|reply| Msg::InstanceLoad {
            channel: channel.to_owned(),
            layer,
            graphic_id: graphic_id.to_owned(),
            data,
            reply,
        })
        .await
    }
    /// `expect` is the OGraf `graphicInstanceId` (and its generation) the caller addressed: a
    /// layer now held by another instance answers `NotFound`, nothing sent (decision 15).
    pub async fn instance_update(
        &self,
        channel: &str,
        layer: u32,
        data: Value,
        expect: Expect,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|reply| Msg::InstanceUpdate {
            channel: channel.to_owned(),
            layer,
            data,
            expect,
            reply,
        })
        .await
    }
    pub async fn instance_play(
        &self,
        channel: &str,
        layer: u32,
        delta: Option<i64>,
        goto: Option<u64>,
        skip_animation: bool,
        expect: Expect,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|reply| Msg::InstancePlay {
            channel: channel.to_owned(),
            layer,
            delta,
            goto,
            skip_animation,
            expect,
            reply,
        })
        .await
    }
    pub async fn instance_stop(
        &self,
        channel: &str,
        layer: u32,
        skip_animation: bool,
        expect: Expect,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|reply| Msg::InstanceStop {
            channel: channel.to_owned(),
            layer,
            skip_animation,
            expect,
            reply,
        })
        .await
    }
    pub async fn instance_custom_action(
        &self,
        channel: &str,
        layer: u32,
        action_id: &str,
        payload: Option<Value>,
        expect: Expect,
    ) -> Result<ActionOutcome, PlayoutError> {
        self.ask(|reply| Msg::InstanceCustomAction {
            channel: channel.to_owned(),
            layer,
            action_id: action_id.to_owned(),
            payload,
            expect,
            reply,
        })
        .await
    }
    /// `layer: None` clears every layer of the channel except 999 (`expect` is then ignored).
    pub async fn instance_clear(
        &self,
        channel: &str,
        layer: Option<u32>,
        expect: Expect,
    ) -> Result<Vec<ActionOutcome>, PlayoutError> {
        self.ask(|reply| Msg::InstanceClear {
            channel: channel.to_owned(),
            layer,
            expect,
            reply,
        })
        .await
    }
    /// Any instance or rundown item uses the graphic (the library's 409 on delete).
    pub async fn graphic_in_use(&self, graphic_id: &str) -> Result<bool, PlayoutError> {
        self.ask(|r| Msg::GraphicInUse(graphic_id.to_owned(), r))
            .await
    }

    // ---- pinned-link images (ADR 0177 §8) ----

    /// Every linked image of the open show with its state, pin and last error category.
    pub async fn media_list(&self) -> Result<MediaList, PlayoutError> {
        self.ask(Msg::MediaList).await
    }
    /// "Refresh from link" (`Some(url)`) or "Check all links" (`None`): unconditional fetches
    /// of links already in the show; never a URL that is not (§4.8).
    pub async fn media_refresh(
        &self,
        url: Option<String>,
    ) -> Result<MediaRefreshOutcome, PlayoutError> {
        self.ask(|r| Msg::MediaRefresh(url, r)).await
    }
    /// "Use previous image": swap a pin's `previous` and current copy (§2.3).
    pub async fn media_use_previous(&self, url: &str) -> Result<MediaEntry, PlayoutError> {
        self.ask(|r| Msg::MediaUsePrevious(url.to_owned(), r)).await
    }
    /// The settings list `media.lanImageHosts` (§5): approving a host clears its
    /// `lanNotApproved` links and fetches them.
    pub async fn set_lan_image_hosts(&self, hosts: Vec<String>) {
        let _ = self.tx.send(Msg::SetLanImageHosts(hosts)).await;
    }

    // ---- restore (decision 5) ----

    pub async fn restore_offer(&self) -> Result<Option<RestoreOffer>, PlayoutError> {
        self.ask(Msg::RestoreOffer).await
    }
    /// `accept` = Restore (Enter, D-007); `false` = Start clear.
    pub async fn restore(&self, accept: bool) -> Result<RestoreOutcome, PlayoutError> {
        self.ask(|r| Msg::Restore(accept, r)).await
    }

    // ---- state and events (decision 13) ----

    pub async fn snapshot(&self) -> Result<PlayoutSnapshot, PlayoutError> {
        self.ask(Msg::Snapshot).await
    }
    /// Events from now on; a lagging subscriber gets a snapshot, never a gap.
    pub fn subscribe(&self) -> EventStream {
        EventStream::new(self.events.subscribe(), self.clone())
    }
    pub async fn set_options(&self, options: PlayoutOptions) {
        let _ = self.tx.send(Msg::SetOptions(options)).await;
    }
    /// Flush the show to disk and stop the actor. Returns the on-air journal writer thread:
    /// it ends once every channel actor dropped its clone, so the engine joins it (with a
    /// bound) after the channels stop, and the last records reach the disk (finding 9).
    pub async fn shutdown(&self) -> Option<std::thread::JoinHandle<()>> {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Shutdown(tx)).await.is_ok()
            && let Ok(Ok(thread)) = tokio::time::timeout(HANDLE_TIMEOUT, rx).await
        {
            return thread;
        }
        None
    }

    /// Tests: every dispatch on `channel` fails as if the bus did not answer.
    #[cfg(test)]
    pub(crate) async fn test_fail_dispatch(&self, channel: Option<String>) {
        let _ = self.tx.send(Msg::TestFailDispatch(channel)).await;
    }
    /// Tests: the actor's timer ticks so far.
    #[cfg(test)]
    pub(crate) async fn test_ticks(&self) -> u64 {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Msg::TestTicks(tx)).await;
        rx.await.unwrap_or(u64::MAX)
    }
}
