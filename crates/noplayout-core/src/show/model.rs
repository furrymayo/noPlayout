use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AssignmentRule {
    #[default]
    NextFreeAfterAbove,
    HighestPlusOne,
}

/// Insert below `after` within the named group. `None` means end of that block,
/// not end of the entire show. Ungrouped items form the final block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub group_id: Option<Uuid>,
    pub after: Option<Uuid>,
}
impl Position {
    pub fn end(group_id: Option<Uuid>) -> Self {
        Self {
            group_id,
            after: None,
        }
    }
}

/// Content for a new item. Identity, group and Take ID are assigned by the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemDraft {
    pub name: String,
    pub graphic: GraphicRef,
    pub data: Map<String, Value>,
    pub target: Target,
    pub live_update: bool,
    pub mappings: Vec<Value>,
    pub pinned_actions: Vec<String>,
}
impl ItemDraft {
    fn into_item(self, take_id: u16, group_id: Option<Uuid>) -> RundownItem {
        RundownItem {
            id: Uuid::now_v7(),
            take_id,
            name: self.name,
            group_id,
            graphic: self.graphic,
            data: self.data,
            target: self.target,
            live_update: self.live_update,
            mappings: self.mappings,
            pinned_actions: self.pinned_actions,
            links: Default::default(),
            hidden_actions: vec![],
        }
    }
}

/// One field's binding edit, optionally baking its resolved value into typed data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkFieldEdit {
    pub item_id: Uuid,
    pub field_key: String,
    pub link: Option<ItemLink>,
    pub value: Option<Value>,
}

/// Wire shape: one object per edit, tagged by `op` (camelCase variant name) with camelCase
/// fields, e.g. `{"op":"renameItem","itemId":"…","name":"Scorebug"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Edit {
    Add {
        items: Vec<ItemDraft>,
        position: Position,
        rule: AssignmentRule,
    },
    /// Exact insert for direct API-style callers. Unlike paste, never silently remaps.
    Insert {
        items: Vec<RundownItem>,
        position: Position,
    },
    SetTakeId {
        item_id: Uuid,
        take_id: u16,
    },
    SwapTakeIds {
        a: Uuid,
        b: Uuid,
    },
    Duplicate {
        item_id: Uuid,
    },
    Paste {
        items: Vec<RundownItem>,
        position: Position,
    },
    Import {
        items: Vec<RundownItem>,
        position: Position,
    },
    Renumber(Renumber),
    PutTakeIdKey {
        replace: Option<String>,
        binding: TakeIdKey,
    },
    RemoveTakeIdKey {
        key: String,
    },
    RenameShow {
        name: String,
    },
    Delete {
        item_ids: Vec<Uuid>,
    },
    RenameItem {
        item_id: Uuid,
        name: String,
    },
    Move {
        item_ids: Vec<Uuid>,
        position: Position,
    },
    SetTarget {
        item_id: Uuid,
        target: Target,
    },
    SetData {
        item_id: Uuid,
        data: Map<String, Value>,
    },
    /// Item Reset replaces typed data (including linked fallbacks), never show variables.
    ResetData {
        item_id: Uuid,
        data: Map<String, Value>,
    },
    /// Top-level field patch; `None` removes, `Some(Null)` stores JSON null. On the wire an
    /// absent `value` removes and a present `value` (even `null`) is stored, so the two
    /// stay distinct.
    PatchData {
        item_id: Uuid,
        field: String,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "present_value"
        )]
        value: Option<Value>,
    },
    /// Actor-internal transaction; HTTP uses the validated frozen link routes.
    #[serde(skip)]
    SetLinkedFields {
        fields: Vec<LinkFieldEdit>,
    },
    /// Actor-internal transaction; HTTP uses the validated frozen hidden-action route.
    #[serde(skip)]
    SetHiddenActions {
        item_id: Uuid,
        actions: Vec<String>,
    },
    SetLiveUpdate {
        item_id: Uuid,
        live_update: bool,
    },
    SetPinnedActions {
        item_id: Uuid,
        actions: Vec<String>,
    },
    AddGroup {
        group: Group,
    },
    RenameGroup {
        group_id: Uuid,
        name: String,
    },
    DeleteGroup {
        group_id: Uuid,
    },
    CollapseGroup {
        group_id: Uuid,
        collapsed: bool,
    },
    MoveGroup {
        group_id: Uuid,
        index: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShowError {
    #[error("{number} is already {holder_name}.")]
    TakeIdTaken {
        number: u16,
        holder_item_id: Uuid,
        holder_name: String,
        next_free: Option<u16>,
    },
    #[error("No free Take ID from 1 to 9999.")]
    TakeIdsExhausted,
    #[error("Item not found.")]
    ItemNotFound(Uuid),
    #[error("Group not found.")]
    GroupNotFound(Uuid),
    #[error("The insertion point is not in the destination group.")]
    InvalidPosition,
    #[error("Show changes are invalid.")]
    Invalid(Vec<ValidationError>),
    #[error("Use a start and step from 1 to 9999; grouped numbering applies to the whole show.")]
    InvalidRenumber,
    #[error("Take ID key not found.")]
    KeyNotFound(String),
}
impl ShowError {
    /// The camelCase variant name, the `kind` tag on the wire.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::TakeIdTaken { .. } => "takeIdTaken",
            Self::TakeIdsExhausted => "takeIdsExhausted",
            Self::ItemNotFound(_) => "itemNotFound",
            Self::GroupNotFound(_) => "groupNotFound",
            Self::InvalidPosition => "invalidPosition",
            Self::Invalid(_) => "invalid",
            Self::InvalidRenumber => "invalidRenumber",
            Self::KeyNotFound(_) => "keyNotFound",
        }
    }
    pub fn message(&self) -> String {
        self.to_string()
    }
    pub fn options(&self) -> Vec<String> {
        match self {
            Self::TakeIdTaken {
                holder_name,
                next_free,
                ..
            } => {
                let mut options = vec![];
                if let Some(n) = next_free {
                    options.push(format!("Use {n} (next free)"));
                }
                options.push(format!("Swap with {holder_name}"));
                options
            }
            _ => vec![],
        }
    }
}

/// A present `value` field, including JSON `null`, is a value to store (never a removal).
fn present_value<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

/// Serialize only: `kind` tag, the variant's camelCase fields, then the UI.md `message`
/// and `options` so a client never formats an error itself.
impl Serialize for ShowError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", self.kind())?;
        match self {
            Self::TakeIdTaken {
                number,
                holder_item_id,
                holder_name,
                next_free,
            } => {
                map.serialize_entry("number", number)?;
                map.serialize_entry("holderItemId", holder_item_id)?;
                map.serialize_entry("holderName", holder_name)?;
                map.serialize_entry("nextFree", next_free)?;
            }
            Self::ItemNotFound(id) => map.serialize_entry("itemId", id)?,
            Self::GroupNotFound(id) => map.serialize_entry("groupId", id)?,
            Self::Invalid(errors) => map.serialize_entry("errors", errors)?,
            Self::KeyNotFound(key) => map.serialize_entry("key", key)?,
            Self::TakeIdsExhausted | Self::InvalidPosition | Self::InvalidRenumber => {}
        }
        map.serialize_entry("message", &self.message())?;
        map.serialize_entry("options", &self.options())?;
        map.end()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Edit,
    Undo,
    Redo,
    StoredOnAir,
    /// An item's graphic re-pinned to the editor's newest published version (ADR 0146 §4);
    /// outside rundown history, data and target untouched.
    VersionResolved,
    Noop,
}

/// One committed transaction. Remaps are simultaneous old→new mappings, not sequential edits.
/// Item sets compare by item id, never by rundown position: an insert near the top shifts
/// every later item without affecting it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub revision: u64,
    pub kind: ChangeKind,
    /// Items present afterwards whose content differs from before, or that were added.
    pub affected_items: Vec<Uuid>,
    /// Items added by this transaction, in input order (a subset of `affected_items`).
    pub inserted_items: Vec<Uuid>,
    /// Items present before and absent afterwards.
    pub removed_items: Vec<Uuid>,
    /// The rundown order of the items present both before and after changed.
    pub order_changed: bool,
    pub take_id_remap: Vec<(u16, u16)>,
}
impl Change {
    pub fn is_noop(&self) -> bool {
        self.kind == ChangeKind::Noop
    }
    /// Call for a paste/import result; renumber/swap remaps are not paste toasts.
    pub fn paste_remap_message(&self) -> Option<String> {
        if self.take_id_remap.is_empty() {
            return None;
        }
        let mappings = self
            .take_id_remap
            .iter()
            .map(|(a, b)| format!("{a} → {b}"))
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!(
            "{} pasted items got new Take IDs: {mappings}",
            self.take_id_remap.len()
        ))
    }
}

/// Single-owner edit model. The document is only exposed immutably: all ingress validates.
pub struct Rundown {
    document: Show,
    by_take_id: HashMap<u16, usize>,
    revision: u64,
    journal: super::journal::Journal,
}
impl Rundown {
    pub fn new(document: Show) -> Result<Self, ShowError> {
        validate(&document)?;
        let mut model = Self {
            document,
            by_take_id: HashMap::new(),
            revision: 0,
            journal: super::journal::Journal::default(),
        };
        model.reindex();
        Ok(model)
    }
    pub fn document(&self) -> &Show {
        &self.document
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn item_by_take_id(&self, n: u16) -> Option<&RundownItem> {
        self.by_take_id.get(&n).map(|i| &*self.document.items[*i])
    }
    pub fn describe_take_id(&self, n: u16) -> Option<String> {
        self.item_by_take_id(n)
            .map(|i| format!("{} {}", i.take_id, i.name))
    }

    pub fn preview_renumber(&self, spec: Renumber) -> Result<RenumberPreview, ShowError> {
        super::numbering::plan(&self.document, spec)
    }

    /// Stage on a private candidate, then validate and commit once. Failure changes nothing.
    pub fn apply(&mut self, edit: Edit) -> Result<Change, ShowError> {
        self.apply_inner(edit, None)
    }

    /// Data-panel typing only: pass the actor's monotonic timestamp. Ordinary API patches
    /// use `apply` and never coalesce with typing or one another.
    pub fn edit_data_field(
        &mut self,
        item_id: Uuid,
        field: String,
        value: Option<Value>,
        at: std::time::Duration,
    ) -> Result<Change, ShowError> {
        let typing = super::journal::Typing {
            item: item_id,
            field: field.clone(),
            at,
        };
        self.apply_inner(
            Edit::PatchData {
                item_id,
                field,
                value,
            },
            Some(typing),
        )
    }

    pub fn history_depths(&self) -> (usize, usize) {
        self.journal.depths()
    }
    /// Serialized size of the snapshots the undo stack retains (≤ `UNDO_BYTES`, except that
    /// the newest entry is always kept).
    pub fn history_bytes(&self) -> usize {
        self.journal.undo_bytes()
    }
    /// The snapshot `undo` would restore, without restoring it. It carries no `onAir`;
    /// the real undo keeps the current value (ADR 0118 §4).
    pub fn peek_undo(&self) -> Option<&Show> {
        self.journal.peek_undo().map(|(show, _)| show)
    }
    /// The snapshot `redo` would restore, without restoring it.
    pub fn peek_redo(&self) -> Option<&Show> {
        self.journal.peek_redo().map(|(show, _)| show)
    }
    /// The exact `Change` the next `undo` would return, so the actor can refuse it first
    /// (e.g. when `removed_items` names an on-air item).
    pub fn preview_undo(&self) -> Option<Change> {
        let (snapshot, remap) = self.journal.peek_undo()?;
        Some(self.restore_change(snapshot, remap, ChangeKind::Undo))
    }
    /// The exact `Change` the next `redo` would return.
    pub fn preview_redo(&self) -> Option<Change> {
        let (snapshot, remap) = self.journal.peek_redo()?;
        Some(self.restore_change(snapshot, remap, ChangeKind::Redo))
    }
    pub fn undo(&mut self) -> Option<Change> {
        let (snapshot, remap) = self.journal.undo()?;
        Some(self.restore_edit(snapshot, remap, ChangeKind::Undo))
    }
    pub fn redo(&mut self) -> Option<Change> {
        let (snapshot, remap) = self.journal.redo()?;
        Some(self.restore_edit(snapshot, remap, ChangeKind::Redo))
    }
    /// Pure: the `Change` restoring `snapshot` would produce. `restore_edit` returns exactly
    /// this, so previews never disagree with the real step.
    fn restore_change(
        &self,
        snapshot: &Show,
        take_id_remap: Vec<(u16, u16)>,
        kind: ChangeKind,
    ) -> Change {
        let missing: HashSet<_> = snapshot
            .items
            .iter()
            .filter(|item| {
                item.links.values().any(|link| {
                    !self
                        .document
                        .variables
                        .iter()
                        .any(|v| v.id == link.variable_id)
                })
            })
            .map(|item| item.id)
            .collect();
        let snapshot = self.restored_snapshot(snapshot);
        let mut diff = diff_items(&self.document, &snapshot);
        diff.affected = snapshot
            .items
            .iter()
            .filter(|item| missing.contains(&item.id) || diff.affected.contains(&item.id))
            .map(|item| item.id)
            .collect();
        Change {
            revision: self.revision + 1,
            kind,
            affected_items: diff.affected,
            inserted_items: diff.inserted,
            removed_items: diff.removed,
            order_changed: diff.order_changed,
            take_id_remap,
        }
    }
    fn restore_edit(
        &mut self,
        snapshot: std::sync::Arc<Show>,
        take_id_remap: Vec<(u16, u16)>,
        kind: ChangeKind,
    ) -> Change {
        let change = self.restore_change(&snapshot, take_id_remap, kind);
        self.document = self.restored_snapshot(&snapshot);
        self.revision = change.revision;
        self.reindex();
        change
    }
    /// Variables aren't historical. A snapshot may name a variable deleted since it was
    /// recorded; restore its field as today's typed value instead of an invalid binding.
    fn restored_snapshot(&self, snapshot: &Show) -> Show {
        let mut restored = snapshot.clone();
        restored.variables = self.document.variables.clone();
        restored.on_air = self.document.on_air.clone();
        let ids: HashSet<_> = restored.variables.iter().map(|v| v.id).collect();
        for saved in &mut restored.items {
            let missing: Vec<_> = saved
                .links
                .iter()
                .filter(|(_, link)| !ids.contains(&link.variable_id))
                .map(|(key, _)| key.clone())
                .collect();
            if missing.is_empty() {
                continue;
            }
            let current = self.document.items.iter().find(|i| i.id == saved.id);
            let saved = Arc::make_mut(saved);
            for key in missing {
                saved.links.remove(&key);
                if let Some(current) = current {
                    match current.data.get(&key) {
                        Some(value) => {
                            saved.data.insert(key, value.clone());
                        }
                        None => {
                            saved.data.remove(&key);
                        }
                    }
                }
            }
        }
        restored
    }
    /// Store an opaque file field supplied by the playout service, without executing or
    /// journalling anything. Subsequent undo/redo must not resurrect stale on-air data.
    pub fn store_on_air(&mut self, value: Option<Map<String, Value>>) -> Change {
        let kind = if self.document.on_air == value {
            ChangeKind::Noop
        } else {
            self.document.on_air = value;
            self.revision += 1;
            ChangeKind::StoredOnAir
        };
        Change {
            revision: self.revision,
            kind,
            affected_items: vec![],
            inserted_items: vec![],
            removed_items: vec![],
            order_changed: false,
            take_id_remap: vec![],
        }
    }

    /// Re-pin `item`'s graphic to `version_hash`, the editor's newest publication of the same
    /// stable graphic (ADR 0146 §4). Outside rundown history like `store_on_air`: an undo
    /// never resurrects a stale version, and the next TAKE resolves again anyway. The actor
    /// marks autosave dirty and emits the `show` event with the returned change.
    pub fn store_graphic_version(&mut self, item: Uuid, version_hash: &str) -> Change {
        let mut change = Change {
            revision: self.revision,
            kind: ChangeKind::Noop,
            affected_items: vec![],
            inserted_items: vec![],
            removed_items: vec![],
            order_changed: false,
            take_id_remap: vec![],
        };
        if let Some(existing) = self.document.items.iter_mut().find(|i| i.id == item)
            && existing.graphic.version_hash != version_hash
        {
            Arc::make_mut(existing).graphic.version_hash = version_hash.to_owned();
            self.revision += 1;
            change.revision = self.revision;
            change.kind = ChangeKind::VersionResolved;
            change.affected_items.push(item);
        }
        change
    }

    /// Persist variable state outside rundown history and revision (ADR 0171).
    /// The actor marks autosave dirty when this returns true.
    pub fn store_variables(
        &mut self,
        variables: Vec<noplayout_datasource::Variable>,
    ) -> Result<bool, ShowError> {
        let mut candidate = self.document.clone();
        candidate.variables = variables;
        validate(&candidate)?;
        if candidate.variables == self.document.variables {
            return Ok(false);
        }
        self.document.variables = candidate.variables;
        Ok(true)
    }

    fn apply_inner(
        &mut self,
        edit: Edit,
        typing: Option<super::journal::Typing>,
    ) -> Result<Change, ShowError> {
        let mut candidate = self.document.clone();
        let mut inserted_items = vec![];
        let mut take_id_remap = vec![];
        // Where a batch landed in the candidate, so validation paths can name the caller's
        // `items[i]` rather than the candidate's index.
        let mut batch: Option<(usize, usize)> = None;
        match edit {
            Edit::Renumber(spec) => {
                let preview = super::numbering::plan(&candidate, spec)?;
                take_id_remap = super::numbering::apply_plan(&mut candidate, &preview.assignments);
            }
            Edit::SwapTakeIds { a, b } => {
                let ai = item_index(&candidate, a)?;
                let bi = item_index(&candidate, b)?;
                let an = candidate.items[ai].take_id;
                let bn = candidate.items[bi].take_id;
                take_id_remap =
                    super::numbering::apply_plan(&mut candidate, &[(a, an, bn), (b, bn, an)]);
            }
            Edit::Duplicate { item_id } => {
                let i = item_index(&candidate, item_id)?;
                // Duplicate retains bindings and presentation settings unchanged (ADR 0174).
                let mut item = (*candidate.items[i]).clone();
                item.id = Uuid::now_v7();
                item.take_id = Allocator::new(&candidate.items)
                    .next_free()
                    .ok_or(ShowError::TakeIdsExhausted)?;
                inserted_items.push(item.id);
                candidate.items.insert(i + 1, Arc::new(item));
            }
            Edit::Paste { items, position } | Edit::Import { items, position } => {
                // Paste/import preserve hidden actions, but only destination-show bindings.
                let variables: HashSet<_> = candidate.variables.iter().map(|v| v.id).collect();
                let items: Vec<_> = items
                    .into_iter()
                    .map(|mut item| {
                        item.links
                            .retain(|_, link| variables.contains(&link.variable_id));
                        item
                    })
                    .collect();
                let index = insertion_index(&candidate, position)?;
                let mut allocator = Allocator::new(&candidate.items);
                let mut keep = Vec::with_capacity(items.len());
                // Reserve every free original before assigning a remap, otherwise a
                // conflict early in the batch steals a later item's free number.
                for (i, item) in items.iter().enumerate() {
                    if !(1..=MAX_TAKE_ID).contains(&item.take_id) {
                        return Err(ShowError::Invalid(vec![ValidationError {
                            path: format!("items[{i}].takeId"),
                            message: "Use a whole number from 1 to 9999.".into(),
                        }]));
                    }
                    keep.push(allocator.used.insert(item.take_id));
                }
                batch = Some((index, items.len()));
                let mut pasted = Vec::with_capacity(items.len());
                for (mut item, keep) in items.into_iter().zip(keep) {
                    if !keep {
                        let number = allocator.next_free().ok_or(ShowError::TakeIdsExhausted)?;
                        allocator.used.insert(number);
                        allocator.highest = allocator.highest.max(number);
                        take_id_remap.push((item.take_id, number));
                        item.take_id = number;
                    }
                    item.id = Uuid::now_v7();
                    item.group_id = position.group_id;
                    inserted_items.push(item.id);
                    pasted.push(Arc::new(item));
                }
                candidate.items.splice(index..index, pasted);
            }
            Edit::PutTakeIdKey { replace, binding } => {
                if let Some(key) = replace {
                    let i = key_index(&candidate, &key)?;
                    candidate.take_id_keys[i] = binding;
                } else {
                    candidate.take_id_keys.push(binding);
                }
            }
            Edit::RemoveTakeIdKey { key } => {
                let i = key_index(&candidate, &key)?;
                candidate.take_id_keys.remove(i);
            }
            Edit::Add {
                items,
                position,
                rule,
            } => {
                let index = insertion_index(&candidate, position)?;
                let mut allocator = Allocator::new(&candidate.items);
                let mut above = index.checked_sub(1).map(|i| candidate.items[i].take_id);
                let mut added = Vec::with_capacity(items.len());
                batch = Some((index, items.len()));
                for draft in items {
                    let number = allocator.assign(above, rule)?;
                    let item = draft.into_item(number, position.group_id);
                    above = Some(number);
                    inserted_items.push(item.id);
                    added.push(Arc::new(item));
                }
                candidate.items.splice(index..index, added);
            }
            Edit::Insert { items, position } => {
                let index = insertion_index(&candidate, position)?;
                // Batch-internal duplicates first: a TakeIdTaken must name a holder that is
                // in the show, and the other new item is not.
                let mut seen = HashSet::new();
                for (i, item) in items.iter().enumerate() {
                    if !seen.insert(item.take_id) {
                        return Err(ShowError::Invalid(vec![ValidationError {
                            path: format!("items[{i}].takeId"),
                            message: "Duplicate Take ID.".into(),
                        }]));
                    }
                }
                let holders: HashMap<u16, &RundownItem> =
                    candidate.items.iter().map(|i| (i.take_id, &**i)).collect();
                let allocator = Allocator::new(&candidate.items);
                for item in &items {
                    if let Some(holder) = holders.get(&item.take_id) {
                        return Err(taken(holder, allocator.next_free()));
                    }
                }
                batch = Some((index, items.len()));
                let items = items.into_iter().map(|mut item| {
                    item.group_id = position.group_id;
                    inserted_items.push(item.id);
                    Arc::new(item)
                });
                candidate.items.splice(index..index, items);
            }
            Edit::RenameShow { name } => candidate.name = name,
            Edit::Delete { item_ids } => {
                let ids = selected_ids(&candidate, &item_ids)?;
                candidate.items.retain(|i| !ids.contains(&i.id));
            }
            Edit::RenameItem { item_id, name } => {
                let i = item_index(&candidate, item_id)?;
                edit_item(&mut candidate, i).name = name;
            }
            Edit::Move { item_ids, position } => {
                let ids = selected_ids(&candidate, &item_ids)?;
                if position.after.is_some_and(|id| ids.contains(&id)) {
                    return Err(ShowError::InvalidPosition);
                }
                let (mut moved, rest): (Vec<_>, Vec<_>) = candidate
                    .items
                    .into_iter()
                    .partition(|i| ids.contains(&i.id));
                candidate.items = rest;
                let index = insertion_index(&candidate, position)?;
                for item in &mut moved {
                    if item.group_id != position.group_id {
                        Arc::make_mut(item).group_id = position.group_id;
                    }
                }
                candidate.items.splice(index..index, moved);
            }
            Edit::SetTarget { item_id, target } => {
                let i = item_index(&candidate, item_id)?;
                edit_item(&mut candidate, i).target = target;
            }
            Edit::SetData { item_id, data } | Edit::ResetData { item_id, data } => {
                let i = item_index(&candidate, item_id)?;
                edit_item(&mut candidate, i).data = data;
            }
            Edit::PatchData {
                item_id,
                field,
                value,
            } => {
                let i = item_index(&candidate, item_id)?;
                let item = edit_item(&mut candidate, i);
                match value {
                    Some(value) => {
                        item.data.insert(field, value);
                    }
                    None => {
                        item.data.remove(&field);
                    }
                }
            }
            Edit::SetLinkedFields { fields } => {
                for field in fields {
                    let index = item_index(&candidate, field.item_id)?;
                    let item = edit_item(&mut candidate, index);
                    if let Some(value) = field.value {
                        item.data.insert(field.field_key.clone(), value);
                    }
                    match field.link {
                        Some(link) => {
                            item.links.insert(field.field_key, link);
                        }
                        None => {
                            item.links.remove(&field.field_key);
                        }
                    }
                }
            }
            Edit::SetHiddenActions { item_id, actions } => {
                let index = item_index(&candidate, item_id)?;
                edit_item(&mut candidate, index).hidden_actions = actions;
            }
            Edit::SetLiveUpdate {
                item_id,
                live_update,
            } => {
                let i = item_index(&candidate, item_id)?;
                edit_item(&mut candidate, i).live_update = live_update;
            }
            Edit::SetPinnedActions { item_id, actions } => {
                let i = item_index(&candidate, item_id)?;
                edit_item(&mut candidate, i).pinned_actions = actions;
            }
            Edit::AddGroup { group } => candidate.groups.push(group),
            Edit::RenameGroup { group_id, name } => {
                let i = group_index(&candidate, group_id)?;
                candidate.groups[i].name = name;
            }
            Edit::CollapseGroup {
                group_id,
                collapsed,
            } => {
                let i = group_index(&candidate, group_id)?;
                candidate.groups[i].collapsed = collapsed;
            }
            Edit::DeleteGroup { group_id } => {
                let i = group_index(&candidate, group_id)?;
                candidate.groups.remove(i);
                let (mut ungrouped, rest): (Vec<_>, Vec<_>) = candidate
                    .items
                    .into_iter()
                    .partition(|item| item.group_id == Some(group_id));
                for item in &mut ungrouped {
                    Arc::make_mut(item).group_id = None;
                }
                candidate.items = rest;
                candidate.items.extend(ungrouped);
            }
            Edit::MoveGroup { group_id, index } => {
                let i = group_index(&candidate, group_id)?;
                if index >= candidate.groups.len() {
                    return Err(ShowError::InvalidPosition);
                }
                let group = candidate.groups.remove(i);
                candidate.groups.insert(index, group);
                regroup(&mut candidate);
            }
            Edit::SetTakeId { item_id, take_id } => {
                let index = item_index(&candidate, item_id)?;
                if let Some(holder) = self.item_by_take_id(take_id).filter(|i| i.id != item_id) {
                    return Err(taken(holder, Allocator::new(&candidate.items).next_free()));
                }
                edit_item(&mut candidate, index).take_id = take_id;
            }
        }
        validate(&candidate).map_err(|e| rebase_batch_paths(e, batch))?;
        let kind = if same_document(&candidate, &self.document) {
            ChangeKind::Noop
        } else {
            ChangeKind::Edit
        };
        // The operation's own `inserted_items` keeps input order; the diff supplies the rest.
        let diff = diff_items(&self.document, &candidate);
        if kind != ChangeKind::Noop {
            self.journal.record(
                &self.document,
                candidate.clone(),
                take_id_remap.clone(),
                typing,
            );
            self.document = candidate;
            self.revision += 1;
            self.reindex();
        }
        Ok(Change {
            revision: self.revision,
            kind,
            affected_items: diff.affected,
            inserted_items,
            removed_items: diff.removed,
            order_changed: diff.order_changed,
            take_id_remap,
        })
    }
    fn reindex(&mut self) {
        self.by_take_id = self
            .document
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| (item.take_id, i))
            .collect();
    }
}

/// Content errors on a freshly inserted batch report the caller's `items[i]` index.
fn rebase_batch_paths(error: ShowError, batch: Option<(usize, usize)>) -> ShowError {
    let (errors, start, count) = match (error, batch) {
        (ShowError::Invalid(errors), Some((start, count))) => (errors, start, count),
        (error, _) => return error,
    };
    ShowError::Invalid(
        errors
            .into_iter()
            .map(|mut e| {
                if let Some(rest) = e.path.strip_prefix("items[")
                    && let Some((index, tail)) = rest.split_once(']')
                    && let Ok(index) = index.parse::<usize>()
                    && (start..start + count).contains(&index)
                {
                    e.path = format!("items[{}]{tail}", index - start);
                }
                e
            })
            .collect(),
    )
}
fn validate(show: &Show) -> Result<(), ShowError> {
    let errors = show.validate();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(ShowError::Invalid(errors))
    }
}
/// Copy-on-write access to one item: only the touched item leaves the shared snapshot.
fn edit_item(show: &mut Show, i: usize) -> &mut RundownItem {
    Arc::make_mut(&mut show.items[i])
}
/// Document equality with a pointer fast path for untouched items.
fn same_document(a: &Show, b: &Show) -> bool {
    a.schema_version == b.schema_version
        && a.id == b.id
        && a.name == b.name
        && a.groups == b.groups
        && a.data_sources == b.data_sources
        && a.take_id_keys == b.take_id_keys
        && a.on_air == b.on_air
        && a.items.len() == b.items.len()
        && a.items.iter().zip(&b.items).all(|(x, y)| same_item(x, y))
}
fn same_item(a: &Arc<RundownItem>, b: &Arc<RundownItem>) -> bool {
    Arc::ptr_eq(a, b) || a == b
}
fn item_index(show: &Show, id: Uuid) -> Result<usize, ShowError> {
    show.items
        .iter()
        .position(|i| i.id == id)
        .ok_or(ShowError::ItemNotFound(id))
}
fn key_index(show: &Show, key: &str) -> Result<usize, ShowError> {
    show.take_id_keys
        .iter()
        .position(|k| k.key == key)
        .ok_or_else(|| ShowError::KeyNotFound(key.into()))
}
fn group_index(show: &Show, id: Uuid) -> Result<usize, ShowError> {
    show.groups
        .iter()
        .position(|g| g.id == id)
        .ok_or(ShowError::GroupNotFound(id))
}
fn selected_ids(show: &Show, ids: &[Uuid]) -> Result<HashSet<Uuid>, ShowError> {
    let selected: HashSet<_> = ids.iter().copied().collect();
    if selected.len() != ids.len() {
        return Err(ShowError::InvalidPosition);
    }
    let present: HashSet<_> = show.items.iter().map(|i| i.id).collect();
    if let Some(id) = ids.iter().find(|id| !present.contains(id)) {
        return Err(ShowError::ItemNotFound(*id));
    }
    Ok(selected)
}
/// Stable bucket regroup: O(items + groups), including empty groups and ungrouped tail.
fn regroup(show: &mut Show) {
    let ranks: HashMap<_, _> = show
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id, i))
        .collect();
    let mut buckets: Vec<Vec<Arc<RundownItem>>> = (0..=show.groups.len()).map(|_| vec![]).collect();
    for item in show.items.drain(..) {
        buckets[item.group_id.map_or(show.groups.len(), |g| ranks[&g])].push(item);
    }
    show.items = buckets.into_iter().flatten().collect();
}
fn insertion_index(show: &Show, position: Position) -> Result<usize, ShowError> {
    let rank = match position.group_id {
        Some(id) => show
            .groups
            .iter()
            .position(|g| g.id == id)
            .ok_or(ShowError::GroupNotFound(id))?,
        None => show.groups.len(),
    };
    if let Some(after) = position.after {
        let i = item_index(show, after)?;
        return if show.items[i].group_id == position.group_id {
            Ok(i + 1)
        } else {
            Err(ShowError::InvalidPosition)
        };
    }
    let ranks: HashMap<Uuid, usize> = show
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id, i))
        .collect();
    Ok(show
        .items
        .iter()
        .position(|i| i.group_id.map_or(show.groups.len(), |g| ranks[&g]) > rank)
        .unwrap_or(show.items.len()))
}
/// Item-level difference between two snapshots; the one home for the `Change` item sets.
struct ItemDiff {
    affected: Vec<Uuid>,
    inserted: Vec<Uuid>,
    removed: Vec<Uuid>,
    order_changed: bool,
}
fn diff_items(before: &Show, after: &Show) -> ItemDiff {
    let old: HashMap<Uuid, &Arc<RundownItem>> = before.items.iter().map(|i| (i.id, i)).collect();
    let present: HashSet<Uuid> = after.items.iter().map(|i| i.id).collect();
    let affected = after
        .items
        .iter()
        .filter(|i| !old.get(&i.id).is_some_and(|o| same_item(o, i)))
        .map(|i| i.id)
        .collect();
    let inserted = after
        .items
        .iter()
        .filter(|i| !old.contains_key(&i.id))
        .map(|i| i.id)
        .collect();
    let removed = before
        .items
        .iter()
        .filter(|i| !present.contains(&i.id))
        .map(|i| i.id)
        .collect();
    let order_changed = !before
        .items
        .iter()
        .filter(|i| present.contains(&i.id))
        .map(|i| i.id)
        .eq(after
            .items
            .iter()
            .filter(|i| old.contains_key(&i.id))
            .map(|i| i.id));
    ItemDiff {
        affected,
        inserted,
        removed,
        order_changed,
    }
}
fn taken(holder: &RundownItem, next_free: Option<u16>) -> ShowError {
    ShowError::TakeIdTaken {
        number: holder.take_id,
        holder_item_id: holder.id,
        holder_name: holder.name.clone(),
        next_free,
    }
}

pub(super) struct Allocator {
    used: HashSet<u16>,
    highest: u16,
}
impl Allocator {
    pub(super) fn new(items: &[Arc<RundownItem>]) -> Self {
        Self {
            used: items.iter().map(|i| i.take_id).collect(),
            highest: items.iter().map(|i| i.take_id).max().unwrap_or(0),
        }
    }
    /// The next number: highest + 1 scanning upward, else (G7, ADR 0117 §5 as amended) the
    /// lowest free number; `None` only when all 9999 are used. The ONE place the Take ID
    /// ceiling wraps: `Add`, `Duplicate`, paste remaps and renumber collisions all come here.
    pub(super) fn next_free(&self) -> Option<u16> {
        (self.highest + 1..=MAX_TAKE_ID)
            .find(|n| !self.used.contains(n))
            .or_else(|| (1..=MAX_TAKE_ID).find(|n| !self.used.contains(n)))
    }
    fn assign(&mut self, above: Option<u16>, rule: AssignmentRule) -> Result<u16, ShowError> {
        let next = match (rule, above) {
            (AssignmentRule::NextFreeAfterAbove, Some(n))
                if n < MAX_TAKE_ID && !self.used.contains(&(n + 1)) =>
            {
                n + 1
            }
            _ => self.next_free().ok_or(ShowError::TakeIdsExhausted)?,
        };
        self.used.insert(next);
        self.highest = self.highest.max(next);
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allocator(used: impl IntoIterator<Item = u16>) -> Allocator {
        let used: HashSet<u16> = used.into_iter().collect();
        Allocator {
            highest: used.iter().copied().max().unwrap_or(0),
            used,
        }
    }

    /// G7 (ADR 0117 §5 amendment): past 9999 the allocator wraps to the lowest free number
    /// under both rules; `TakeIdsExhausted` only when every number is used.
    #[test]
    fn take_ids_wrap_to_the_lowest_free_number_at_the_ceiling() {
        let mut a = allocator((1..=MAX_TAKE_ID).filter(|n| *n != 7));
        assert_eq!(a.next_free(), Some(7));
        assert_eq!(a.assign(Some(9999), AssignmentRule::HighestPlusOne), Ok(7));
        assert_eq!(
            a.assign(Some(7), AssignmentRule::NextFreeAfterAbove),
            Err(ShowError::TakeIdsExhausted)
        );
        let mut a = allocator((1..=MAX_TAKE_ID).filter(|n| *n != 7));
        assert_eq!(
            a.assign(Some(9999), AssignmentRule::NextFreeAfterAbove),
            Ok(7)
        );
        let a = allocator(1..=MAX_TAKE_ID);
        assert_eq!(a.next_free(), None);
        // Below the ceiling nothing changes: highest + 1 even with a gap lower down.
        let mut a = allocator([1, 2, 9]);
        assert_eq!(a.assign(None, AssignmentRule::HighestPlusOne), Ok(10));
        assert_eq!(a.assign(Some(2), AssignmentRule::NextFreeAfterAbove), Ok(3));
    }
}
