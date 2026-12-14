//! Size caps for whole-show input (R2-7 of the round-1 review; ADR 0122 §2): the file read at
//! open, and any document handed to the engine as a whole. Refusals are plain words, never
//! serde text. The caps are generous for a real show (a 300-item show is ≈ 600 KB) and stop
//! a hand-edited or hostile file from eating the 8 GB reference mini's memory.

use super::{Edit, Show};

/// Largest `.show.json` the engine opens.
pub const MAX_FILE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_ITEMS: usize = 5_000;
pub const MAX_GROUPS: usize = 200;
/// Largest serialized `data` object of one item.
pub const MAX_ITEM_DATA_BYTES: usize = 256 * 1024;

// WORDING: Usopp to confirm (UI.md has no words for a refused show file).
pub const FILE_TOO_LARGE: &str = "This show file is too large to open.";
// WORDING: Usopp to confirm.
pub const TOO_MANY_ITEMS: &str = "This show has too many items (the limit is 5,000).";
// WORDING: Usopp to confirm.
pub const TOO_MANY_GROUPS: &str = "This show has too many groups (the limit is 200).";
// WORDING: Usopp to confirm. `{item}` is "12 Scorebug".
pub const ITEM_DATA_TOO_LARGE: &str = "{item} has too much data.";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LimitError {
    #[error("{FILE_TOO_LARGE}")]
    FileTooLarge,
    #[error("{TOO_MANY_ITEMS}")]
    TooManyItems,
    #[error("{TOO_MANY_GROUPS}")]
    TooManyGroups,
    #[error("{}", ITEM_DATA_TOO_LARGE.replace("{item}", item))]
    ItemDataTooLarge { item: String },
}

/// The byte cap, checked before parsing.
pub fn check_bytes(len: usize) -> Result<(), LimitError> {
    if len > MAX_FILE_BYTES {
        return Err(LimitError::FileTooLarge);
    }
    Ok(())
}

fn data_len(data: &serde_json::Map<String, serde_json::Value>) -> usize {
    serde_json::to_vec(data).map_or(usize::MAX, |v| v.len())
}

fn item_data(item: &super::RundownItem) -> Result<(), LimitError> {
    if data_len(&item.data) > MAX_ITEM_DATA_BYTES {
        return Err(LimitError::ItemDataTooLarge {
            item: format!("{} {}", item.take_id, item.name),
        });
    }
    Ok(())
}

/// The caps an edit must respect before it is committed (the edit boundary is a trust
/// boundary once HTTP drives it): the engine never writes a show it would refuse to load.
pub fn check_edit(show: &Show, edit: &Edit) -> Result<(), LimitError> {
    let items_after = |added: usize| {
        if show.items.len() + added > MAX_ITEMS {
            Err(LimitError::TooManyItems)
        } else {
            Ok(())
        }
    };
    match edit {
        Edit::Add { items, .. } => {
            items_after(items.len())?;
            for draft in items {
                if data_len(&draft.data) > MAX_ITEM_DATA_BYTES {
                    return Err(LimitError::ItemDataTooLarge {
                        item: draft.name.clone(),
                    });
                }
            }
        }
        Edit::Insert { items, .. } | Edit::Paste { items, .. } | Edit::Import { items, .. } => {
            items_after(items.len())?;
            for item in items {
                item_data(item)?;
            }
        }
        Edit::Duplicate { .. } => items_after(1)?,
        Edit::AddGroup { .. } => {
            if show.groups.len() + 1 > MAX_GROUPS {
                return Err(LimitError::TooManyGroups);
            }
        }
        Edit::SetData { item_id, data } | Edit::ResetData { item_id, data } => {
            if data_len(data) > MAX_ITEM_DATA_BYTES {
                let item = show.items.iter().find(|i| i.id == *item_id);
                return Err(LimitError::ItemDataTooLarge {
                    item: item.map_or_else(
                        || "This item".into(),
                        |i| format!("{} {}", i.take_id, i.name),
                    ),
                });
            }
        }
        Edit::SetLinkedFields { fields } => {
            let mut candidate = show.clone();
            for field in fields {
                if let Some(item) = candidate.items.iter_mut().find(|i| i.id == field.item_id)
                    && let Some(value) = &field.value
                {
                    std::sync::Arc::make_mut(item)
                        .data
                        .insert(field.field_key.clone(), value.clone());
                }
            }
            check(&candidate)?;
        }
        Edit::PatchData {
            item_id,
            field,
            value,
        } => {
            if let Some(item) = show.items.iter().find(|i| i.id == *item_id) {
                let mut data = item.data.clone();
                match value {
                    Some(v) => {
                        data.insert(field.clone(), v.clone());
                    }
                    None => {
                        data.remove(field);
                    }
                }
                if data_len(&data) > MAX_ITEM_DATA_BYTES {
                    return Err(LimitError::ItemDataTooLarge {
                        item: format!("{} {}", item.take_id, item.name),
                    });
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// The structural caps on a parsed document.
pub fn check(show: &Show) -> Result<(), LimitError> {
    if show.items.len() > MAX_ITEMS {
        return Err(LimitError::TooManyItems);
    }
    if show.groups.len() > MAX_GROUPS {
        return Err(LimitError::TooManyGroups);
    }
    for item in &show.items {
        let len = serde_json::to_vec(&item.data).map_or(usize::MAX, |v| v.len());
        if len > MAX_ITEM_DATA_BYTES {
            return Err(LimitError::ItemDataTooLarge {
                item: format!("{} {}", item.take_id, item.name),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::show::{GraphicRef, Group, RundownItem, Target};
    use std::sync::Arc;

    fn item(n: u16) -> RundownItem {
        RundownItem {
            id: uuid::Uuid::now_v7(),
            take_id: n,
            name: format!("Item {n}"),
            group_id: None,
            graphic: GraphicRef {
                id: uuid::Uuid::now_v7(),
                version_hash: "abc".into(),
            },
            data: serde_json::Map::new(),
            target: Target {
                channel_id: "1".into(),
                layer: 1,
            },
            live_update: true,
            mappings: vec![],
            pinned_actions: vec![],
            links: Default::default(),
            hidden_actions: vec![],
        }
    }

    #[test]
    fn caps_refuse_with_plain_words_and_pass_a_realistic_show() {
        assert_eq!(check_bytes(MAX_FILE_BYTES), Ok(()));
        assert_eq!(
            check_bytes(MAX_FILE_BYTES + 1),
            Err(LimitError::FileTooLarge)
        );
        assert_eq!(LimitError::FileTooLarge.to_string(), FILE_TOO_LARGE);
        let mut show = Show::new("Demo");
        show.items = (1..=300).map(item).map(Arc::new).collect();
        assert_eq!(check(&show), Ok(()));
        show.items = (1..=MAX_ITEMS as u16 + 1).map(item).map(Arc::new).collect();
        assert_eq!(check(&show), Err(LimitError::TooManyItems));
        let mut show = Show::new("Demo");
        show.groups = (0..=MAX_GROUPS)
            .map(|i| Group {
                id: uuid::Uuid::now_v7(),
                name: format!("G{i}"),
                collapsed: false,
            })
            .collect();
        assert_eq!(check(&show), Err(LimitError::TooManyGroups));
        let mut show = Show::new("Demo");
        let mut big = item(12);
        big.name = "Scorebug".into();
        big.data.insert(
            "blob".into(),
            serde_json::Value::String("x".repeat(MAX_ITEM_DATA_BYTES)),
        );
        show.items = vec![Arc::new(big)];
        let err = check(&show).unwrap_err();
        assert_eq!(err.to_string(), "12 Scorebug has too much data.");
        assert!(!err.to_string().contains("serde"));
    }

    #[test]
    fn reset_data_has_the_same_data_caps_as_set_data() {
        let mut show = Show::new("Demo");
        show.items.push(Arc::new(item(12)));
        for size in [8, MAX_ITEM_DATA_BYTES] {
            let data = serde_json::json!({"blob": "x".repeat(size)})
                .as_object()
                .unwrap()
                .clone();
            let set = Edit::SetData {
                item_id: show.items[0].id,
                data: data.clone(),
            };
            let reset = Edit::ResetData {
                item_id: show.items[0].id,
                data,
            };
            assert_eq!(check_edit(&show, &reset), check_edit(&show, &set));
            assert_eq!(check_edit(&show, &reset).is_ok(), size == 8);
        }
    }

    /// Finding 2: the batch edits are capped before they are applied.
    #[test]
    fn edits_that_grow_the_show_are_checked_against_the_caps() {
        use crate::show::{Edit, Position};
        let mut show = Show::new("Demo");
        show.items = (1..=MAX_ITEMS as u16 - 1).map(item).map(Arc::new).collect();
        let one = vec![item(9000)];
        let two = vec![item(9001), item(9002)];
        for (edit, ok) in [
            (
                Edit::Insert {
                    items: one.clone(),
                    position: Position::end(None),
                },
                true,
            ),
            (
                Edit::Insert {
                    items: two.clone(),
                    position: Position::end(None),
                },
                false,
            ),
            (
                Edit::Paste {
                    items: two.clone(),
                    position: Position::end(None),
                },
                false,
            ),
            (
                Edit::Import {
                    items: two,
                    position: Position::end(None),
                },
                false,
            ),
            (
                Edit::Duplicate {
                    item_id: show.items[0].id,
                },
                true,
            ),
        ] {
            assert_eq!(check_edit(&show, &edit).is_ok(), ok, "{edit:?}");
        }
        let mut big = item(9003);
        big.data.insert(
            "blob".into(),
            serde_json::Value::String("x".repeat(MAX_ITEM_DATA_BYTES)),
        );
        assert_eq!(
            check_edit(
                &show,
                &Edit::Insert {
                    items: vec![big],
                    position: Position::end(None)
                }
            ),
            Err(LimitError::ItemDataTooLarge {
                item: "9003 Item 9003".into()
            })
        );
        assert!(check_edit(&show, &Edit::RenameShow { name: "x".into() }).is_ok());
    }

    /// t_1f6d104b: the actor's `edit` for `Add` runs `check_edit`, then `Rundown::apply`, then
    /// bookkeeping that cannot refuse. A single `MAX_ITEMS` batch from an empty show passes
    /// both and one more item is refused, here without the playout handle's 10 s deadline
    /// (`playout::tests::review2` reaches the cap through the actor with a smaller batch).
    #[test]
    fn a_full_cap_batch_from_empty_passes_every_add_check() {
        use crate::show::{AssignmentRule, ItemDraft, Position, Rundown};
        let add = |from: usize, n: usize| Edit::Add {
            items: (from..from + n)
                .map(|i| {
                    let template = item(1);
                    ItemDraft {
                        name: format!("I{i}"),
                        graphic: template.graphic,
                        data: template.data,
                        target: template.target,
                        live_update: true,
                        mappings: vec![],
                        pinned_actions: vec![],
                    }
                })
                .collect(),
            position: Position::end(None),
            rule: AssignmentRule::HighestPlusOne,
        };
        let mut model = Rundown::new(Show::new("Demo")).unwrap();
        assert_eq!(
            check_edit(model.document(), &add(0, MAX_ITEMS + 1)),
            Err(LimitError::TooManyItems)
        );
        let full = add(0, MAX_ITEMS);
        assert_eq!(check_edit(model.document(), &full), Ok(()));
        model.apply(full).unwrap();
        let doc = model.document();
        assert_eq!(doc.items.len(), MAX_ITEMS);
        assert_eq!(
            (doc.items[0].take_id, doc.items[MAX_ITEMS - 1].take_id),
            (1, MAX_ITEMS as u16)
        );
        assert_eq!(check(doc), Ok(()), "the engine would reopen it");
        assert_eq!(
            check_edit(doc, &add(MAX_ITEMS, 1)),
            Err(LimitError::TooManyItems)
        );
    }
}
