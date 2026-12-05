use super::Show;
use std::{collections::VecDeque, time::Duration};
use uuid::Uuid;

/// At most 200 edit transactions, independent of the uncapped on-air action journal.
pub const UNDO_DEPTH: usize = 200;
pub const DATA_COALESCE_WINDOW: Duration = Duration::from_millis(500);

#[derive(Debug, Clone)]
pub(super) struct Typing {
    pub item: Uuid,
    pub field: String,
    pub at: Duration,
}
struct Entry {
    before: Show,
    after: Show,
    remap: Vec<(u16, u16)>,
    typing: Option<Typing>,
}
#[derive(Default)]
pub(super) struct Journal {
    undo: VecDeque<Entry>,
    redo: Vec<Entry>,
    merge_open: bool,
}
impl Journal {
    pub fn depths(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }
    pub fn record(
        &mut self,
        mut before: Show,
        mut after: Show,
        remap: Vec<(u16, u16)>,
        typing: Option<Typing>,
    ) {
        // Restore metadata is never part of an edit inverse. The service owns it.
        before.on_air = None;
        after.on_air = None;
        self.redo.clear();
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
            return;
        }
        self.merge_open = typing.is_some();
        self.undo.push_back(Entry {
            before,
            after,
            remap,
            typing,
        });
        if self.undo.len() > UNDO_DEPTH {
            self.undo.pop_front();
        }
    }
    pub fn undo(&mut self) -> Option<(Show, Vec<(u16, u16)>)> {
        self.merge_open = false;
        let entry = self.undo.pop_back()?;
        let restored = entry.before.clone();
        let remap = entry.remap.iter().map(|(a, b)| (*b, *a)).collect();
        self.redo.push(entry);
        Some((restored, remap))
    }
    pub fn redo(&mut self) -> Option<(Show, Vec<(u16, u16)>)> {
        self.merge_open = false;
        let entry = self.redo.pop()?;
        let restored = entry.after.clone();
        let remap = entry.remap.clone();
        self.undo.push_back(entry);
        Some((restored, remap))
    }
}
