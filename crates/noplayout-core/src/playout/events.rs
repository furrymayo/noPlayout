//! The engine's event stream and state snapshot (ADR 0123 §13): one `broadcast` of
//! [`PlayoutEvent`]s with a monotonically increasing `rev`, and a snapshot of the whole state
//! at a `rev`, so `/ws/events` can do "reconnect with last rev → snapshot". A receiver that lags
//! gets a snapshot through [`EventStream`], never a gap.

use super::PlayoutHandle;
use super::restore::RestoreOffer;
use crate::hostbus::state::Phase;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use tokio::sync::broadcast;
use uuid::Uuid;

/// Buffered events per subscriber before it lags and resyncs by snapshot.
pub const EVENT_BUFFER: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    /// Per-item on-air / cued state changed (`payload` = [`Tally`]).
    Tally,
    /// The complete per-channel snapshot slice changed (events contract v2, ADR 0137).
    Channels,
    /// A playout op happened or a result arrived (`payload` names the op).
    Playout,
    /// The show document changed or another show opened (`payload` = `Change` or show info).
    Show,
    /// The restore offer appeared or was answered.
    Restore,
    /// Autosave state changed ([`AutosaveStatus`]).
    Autosave,
    VariableChanged,
    VariableDeleted,
    Variables,
    /// A pinned-link image changed state (ADR 0177 §6.4) or the show-open preflight ran.
    Media,
}

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayoutEvent {
    pub rev: u64,
    pub kind: EventKind,
    pub payload: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum RendererState {
    /// An authoritative renderer is active.
    Active,
    /// No renderer is active: the op changed engine state and the journal; pages catch up when
    /// one registers (PLAN §2.7, `202 renderer: restarting` in E).
    Restarting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum AutosaveState {
    /// Saved, or nothing to save.
    Saved,
    /// An edit is waiting for the 1 s debounce or a write is in flight.
    Saving,
    /// The last write failed; the edit is kept in memory and retried every 5 s.
    Failing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AutosaveStatus {
    pub state: AutosaveState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Occupancy {
    pub channel: String,
    pub layer: u32,
}

/// One rundown item's state for Companion buttons (UI.md §2.7: red on air, green cued).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TallyItem {
    pub item_id: Uuid,
    pub take_id: u16,
    pub name: String,
    pub on_air: Vec<Occupancy>,
    /// Channels whose cue slot preloads this item.
    pub cued: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Tally {
    pub items: Vec<TallyItem>,
    pub selected: Option<Uuid>,
}

/// One on-air instance as the On-air strip shows it.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OnAirEntry {
    /// Process-local monotonic committed TAKE/direct-load order (D7); never a client arrival time.
    pub take_seq: u64,
    pub layer: u32,
    pub instance_id: String,
    pub generation: u64,
    /// "10 Scorebug" or "API: Basketball – Scorebug" (PLAN §2.9.1).
    pub label: String,
    pub graphic_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take_id: Option<u16>,
    pub phase: Phase,
    pub step: Option<u64>,
    pub step_count: i64,
    pub at_end: bool,
    pub journal_len: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CuedEntry {
    pub item_id: Uuid,
    pub take_id: u16,
    pub name: String,
    pub layer: u32,
    pub phase: Phase,
}

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChannelPlayout {
    pub renderer: RendererState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cued: Option<CuedEntry>,
    pub on_air: Vec<OnAirEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShowInfo {
    pub id: Uuid,
    pub name: String,
    pub revision: u64,
}

/// The whole engine state at `rev`.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayoutSnapshot {
    pub rev: u64,
    pub server_now: crate::time::Ts,
    pub variables: Vec<super::VariableView>,
    pub show: ShowInfo,
    pub selected: Option<Uuid>,
    pub tally: Vec<TallyItem>,
    pub channels: BTreeMap<String, ChannelPlayout>,
    /// Changed keys not yet sent, per item with Live updates off (UI.md §2.5).
    pub pending: BTreeMap<Uuid, Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restore_offer: Option<RestoreOffer>,
    pub autosave: AutosaveStatus,
}

/// What a subscriber receives: an event, or a snapshot when it fell behind.
#[derive(Debug, Clone, PartialEq)]
pub enum Delivery {
    Event(PlayoutEvent),
    Snapshot(Box<PlayoutSnapshot>),
}

/// A subscription that never shows a gap: on `Lagged` it fetches a snapshot; events with a
/// `rev` at or below that snapshot's are dropped afterwards.
pub struct EventStream {
    rx: broadcast::Receiver<PlayoutEvent>,
    handle: PlayoutHandle,
    floor: u64,
    /// Events newer than the last snapshot, drained while catching up to the tail.
    queued: std::collections::VecDeque<PlayoutEvent>,
}

impl EventStream {
    pub(super) fn new(rx: broadcast::Receiver<PlayoutEvent>, handle: PlayoutHandle) -> Self {
        Self {
            rx,
            handle,
            floor: 0,
            queued: std::collections::VecDeque::new(),
        }
    }
    /// `None` when the engine stopped.
    pub async fn next(&mut self) -> Option<Delivery> {
        if let Some(e) = self.queued.pop_front() {
            return Some(Delivery::Event(e));
        }
        loop {
            match self.rx.recv().await {
                Ok(e) if e.rev <= self.floor => continue,
                Ok(e) => return Some(Delivery::Event(e)),
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let snapshot = self.handle.snapshot().await.ok()?;
                    self.floor = snapshot.rev;
                    // Catch up to the tail now: a lagged receiver sits at the oldest retained
                    // event, where the very next send would lag it again.
                    loop {
                        match self.rx.try_recv() {
                            Ok(e) if e.rev <= self.floor => continue,
                            Ok(e) => self.queued.push_back(e),
                            Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                            Err(_) => break,
                        }
                    }
                    return Some(Delivery::Snapshot(Box::new(snapshot)));
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}
