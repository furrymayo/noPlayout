use super::Show;
use std::{collections::VecDeque, sync::Arc, time::Duration};
use uuid::Uuid;

/// At most 200 edit transactions, independent of the uncapped on-air action journal.
pub const UNDO_DEPTH: usize = 200;
/// Byte budget for retained undo snapshots, measured as serialized JSON once per commit.
/// Adjacent entries share one snapshot, which is counted once. The newest entry is always
/// kept, even when it alone is over budget.
pub const UNDO_BYTES: usize = 64 * 1024 * 1024;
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
    bytes: usize,
}
impl Snapshot {
    fn new(mut show: Show) -> Self {
        // Restore metadata is never part of an edit inverse. The service owns it.
        show.on_air = None;
        let bytes = serde_json::to_vec(&show).map_or(0, |v| v.len());
        Self {
            show: Arc::new(show),
            bytes,
        }
    }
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
    /// Serialized bytes of every distinct snapshot the undo stack retains.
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
        let after = Snapshot::new(after);
        let before = self
            .head
            .replace(after.clone())
            .unwrap_or_else(|| Snapshot::new(before.clone()));
        if self.merge_open
            && let Some(last) = self.undo.back_mut()
            && let (Some(old), Some(new)) = (&last.typing, &typing)
            && old.item == new.item
            && old.field == new.field
            && new
                .at
                .checked_sub(old.at)
                .is_some_and(|elapsed| elapsed <= DATA_COALESCE_WINDOW)
        {
            last.after = after;
            last.typing = typing;
            self.evict();
            return;
        }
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
