use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Wire: `"show"` or `{"group":"<uuid>"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RenumberScope {
    Show,
    Group(Uuid),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GroupNumbering {
    Continuous,
    Tens,
    Hundreds,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Renumber {
    pub scope: RenumberScope,
    pub start: u16,
    pub step: u16,
    pub grouping: GroupNumbering,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenumberPreview {
    /// Every selected item, in rundown order, including unchanged numbers.
    pub assignments: Vec<(Uuid, u16, u16)>,
    pub range: Option<(u16, u16)>,
}
impl RenumberPreview {
    pub fn message(&self) -> Option<String> {
        self.range.map(|(a, b)| format!("New Take IDs: {a}–{b}"))
    }
}

pub(super) fn plan(show: &Show, spec: Renumber) -> Result<RenumberPreview, ShowError> {
    if !(1..=MAX_TAKE_ID).contains(&spec.start) || !(1..=MAX_TAKE_ID).contains(&spec.step) {
        return Err(ShowError::InvalidRenumber);
    }
    if let RenumberScope::Group(id) = spec.scope {
        if !show.groups.iter().any(|g| g.id == id) {
            return Err(ShowError::GroupNotFound(id));
        }
        if spec.grouping != GroupNumbering::Continuous {
            return Err(ShowError::InvalidRenumber);
        }
    }
    let mut assignments = vec![];
    let stride = match spec.grouping {
        GroupNumbering::Continuous => 0,
        GroupNumbering::Tens => 10_u64,
        GroupNumbering::Hundreds => 100,
    };
    let ranks: HashMap<_, _> = show
        .groups
        .iter()
        .enumerate()
        .map(|(n, g)| (Some(g.id), n))
        .chain([(None, show.groups.len())])
        .collect();
    let mut base = u64::from(spec.start);
    let mut index = 0_u64;
    let mut previous_rank = 0;
    let mut last = None;
    for item in &show.items {
        if matches!(spec.scope, RenumberScope::Group(g) if item.group_id != Some(g)) {
            continue;
        }
        let rank = ranks[&item.group_id];
        if stride != 0 && rank != previous_rank {
            // Empty groups reserve a block too. A large group spills to the next
            // available aligned block instead of colliding with the following one.
            let minimum = base + stride * (rank - previous_rank) as u64;
            let aligned = last.map_or(base, |last: u64| {
                u64::from(spec.start) + ((last - u64::from(spec.start)) / stride + 1) * stride
            });
            base = minimum.max(aligned);
            index = 0;
        }
        previous_rank = rank;
        let number = base + index * u64::from(spec.step);
        if number > u64::from(MAX_TAKE_ID) {
            return Err(ShowError::TakeIdsExhausted);
        }
        assignments.push((item.id, item.take_id, number as u16));
        last = Some(number);
        index += 1;
    }
    // Group-only renumber must not collide with untouched items. Whole-show
    // calculation is linear and strictly increasing, so it cannot self-collide.
    let selected: HashSet<_> = assignments.iter().map(|(id, _, _)| *id).collect();
    let occupied: HashMap<_, _> = show
        .items
        .iter()
        .filter(|i| !selected.contains(&i.id))
        .map(|i| (i.take_id, i))
        .collect();
    for (_, _, n) in &assignments {
        if let Some(holder) = occupied.get(n) {
            return Err(ShowError::TakeIdTaken {
                number: *n,
                holder_item_id: holder.id,
                holder_name: holder.name.clone(),
                next_free: super::model::Allocator::new(&show.items).next_free(),
            });
        }
    }
    let range = assignments
        .first()
        .zip(assignments.last())
        .map(|(a, b)| (a.2, b.2));
    Ok(RenumberPreview { assignments, range })
}

pub(super) fn apply_plan(show: &mut Show, assignments: &[(Uuid, u16, u16)]) -> Vec<(u16, u16)> {
    let by_id: HashMap<_, _> = assignments.iter().map(|(id, _, new)| (*id, *new)).collect();
    let remap: HashMap<_, _> = assignments
        .iter()
        .map(|(_, old, new)| (*old, *new))
        .collect();
    for item in &mut show.items {
        if let Some(n) = by_id.get(&item.id)
            && item.take_id != *n
        {
            std::sync::Arc::make_mut(item).take_id = *n;
        }
    }
    for key in &mut show.take_id_keys {
        if let Some(n) = remap.get(&key.take_id) {
            key.take_id = *n;
        }
    }
    assignments
        .iter()
        .filter(|(_, a, b)| a != b)
        .map(|(_, a, b)| (*a, *b))
        .collect()
}
