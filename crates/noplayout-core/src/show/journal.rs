use super::{RundownItem, Show};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::Duration,
};
use uuid::Uuid;

/// At most 200 edit transactions, independent of the uncapped on-air action journal.
pub const UNDO_DEPTH: usize = 200;
/// Byte budget for what the undo stack owns: each snapshot is charged the serialized size of
/// the items it does not share (by `Arc`) with its predecessor, plus `POINTER_BYTES` per item
/// and its header; the oldest snapshot is charged in full. The newest entry is always kept,
/// even when it alone is over budget.
pub const UNDO_BYTES: usize = 16 * 1024 * 1024;
/// Fixed per-item charge for the pointer a snapshot holds to a shared item.
const POINTER_BYTES: usize = 8;
pub const DATA_COALESCE_WINDOW: Duration = Duration::from_millis(500);

/// A snapshot to restore plus the Take ID remap report of that step.
type Restore = (Arc<Show>, Vec<(u16, u16)>);

#[derive(Debug, Clone)]
pub(super) struct Typing {
    pub item: Uuid,
    pub field: String,
    pub at: Duration,
}
/// `before` is the previous entry's `after` (same `Arc`), so the undo stack holds
/// depth + 1 snapshots, not 2 × depth.
struct Entry {
    before: Snapshot,
    after: Snapshot,
    remap: Vec<(u16, u16)>,
    typing: Option<Typing>,
}
#[derive(Clone)]
struct Snapshot {
    show: Arc<Show>,
    /// What this snapshot newly owns relative to its predecessor (full size for the oldest).
    bytes: usize,
}
impl Snapshot {
    fn new(mut show: Show, previous: Option<&Show>) -> Self {
        // Restore metadata, variables and pinned links are never part of an edit inverse. The
        // service owns them (ADR 0118 §4, ADR 0171, ADR 0177 §2.3).
        show.on_air = None;
        show.variables.clear();
        show.media_pins.clear();
        let bytes = match previous {
            Some(previous) => new_bytes(&show, previous),
            None => full_bytes(&show),
        };
        Self {
            show: Arc::new(show),
            bytes,
        }
    }
}
fn json_len<T: serde::Serialize>(value: &T) -> usize {
    serde_json::to_vec(value).map_or(0, |v| v.len())
}
fn full_bytes(show: &Show) -> usize {
    json_len(show)
}
/// Header plus a pointer per item plus every item whose `Arc` is not the predecessor's.
fn new_bytes(show: &Show, previous: &Show) -> usize {
    let shared: HashMap<Uuid, &Arc<RundownItem>> =
        previous.items.iter().map(|i| (i.id, i)).collect();
    let header = json_len(&(
        &show.name,
        &show.groups,
        &show.data_sources,
        &show.take_id_keys,
    ));
    header
        + POINTER_BYTES * show.items.len()
        + show
            .items
            .iter()
            .filter(|i| !shared.get(&i.id).is_some_and(|p| Arc::ptr_eq(p, i)))
            .map(|i| json_len(&**i))
            .sum::<usize>()
}
#[derive(Default)]
pub(super) struct Journal {
    undo: VecDeque<Entry>,
    redo: Vec<Entry>,
    merge_open: bool,
    /// Snapshot of the current committed document, shared with the newest undo entry's
    /// `after` (or the newest redo entry's `before`). `None` until the first edit.
    head: Option<Snapshot>,
}
impl Journal {
    pub fn depths(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }
    /// Bytes the undo stack owns: the oldest snapshot in full plus what each later snapshot
    /// added.
    pub fn undo_bytes(&self) -> usize {
        self.undo.front().map_or(0, |e| e.before.bytes)
            + self.undo.iter().map(|e| e.after.bytes).sum::<usize>()
    }
    /// `before` is cloned only for the first edit after load; afterwards the head is shared.
    pub fn record(
        &mut self,
        before: &Show,
        after: Show,
        remap: Vec<(u16, u16)>,
        typing: Option<Typing>,
    ) {
        self.redo.clear();
        let before = self
            .head
            .take()
            .unwrap_or_else(|| Snapshot::new(before.clone(), None));
        let merge = self.merge_open
            && self.undo.back().is_some_and(|last| {
                matches!((&last.typing, &typing), (Some(old), Some(new))
                    if old.item == new.item
                        && old.field == new.field
                        && new
                            .at
                            .checked_sub(old.at)
                            .is_some_and(|elapsed| elapsed <= DATA_COALESCE_WINDOW))
            });
        if merge && let Some(last) = self.undo.back_mut() {
            // The merged step is measured against the group's earliest snapshot.
            let after = Snapshot::new(after, Some(&last.before.show));
            self.head = Some(after.clone());
            last.after = after;
            last.typing = typing;
            self.evict();
            return;
        }
        let after = Snapshot::new(after, Some(&before.show));
        self.head = Some(after.clone());
        self.merge_open = typing.is_some();
        self.undo.push_back(Entry {
            before,
            after,
            remap,
            typing,
        });
        self.evict();
    }
    fn evict(&mut self) {
        while self.undo.len() > UNDO_DEPTH
            || (self.undo.len() > 1 && self.undo_bytes() > UNDO_BYTES)
        {
            self.undo.pop_front();
            // The new oldest snapshot now owns everything it holds.
            if let Some(front) = self.undo.front_mut() {
                front.before.bytes = full_bytes(&front.before.show);
            }
        }
    }
    /// The snapshot and remap `undo` would apply, without applying them.
    pub fn peek_undo(&self) -> Option<(&Show, Vec<(u16, u16)>)> {
        let entry = self.undo.back()?;
        let remap = entry.remap.iter().map(|(a, b)| (*b, *a)).collect();
        Some((&entry.before.show, remap))
    }
    /// The snapshot and remap `redo` would apply, without applying them.
    pub fn peek_redo(&self) -> Option<(&Show, Vec<(u16, u16)>)> {
        let entry = self.redo.last()?;
        Some((&entry.after.show, entry.remap.clone()))
    }
    pub fn undo(&mut self) -> Option<Restore> {
        self.merge_open = false;
        let entry = self.undo.pop_back()?;
        let restored = entry.before.show.clone();
        let remap = entry.remap.iter().map(|(a, b)| (*b, *a)).collect();
        self.head = Some(entry.before.clone());
        self.redo.push(entry);
        Some((restored, remap))
    }
    pub fn redo(&mut self) -> Option<Restore> {
        self.merge_open = false;
        let entry = self.redo.pop()?;
        let restored = entry.after.show.clone();
        let remap = entry.remap.clone();
        self.head = Some(entry.after.clone());
        self.undo.push_back(entry);
        Some((restored, remap))
    }
}
