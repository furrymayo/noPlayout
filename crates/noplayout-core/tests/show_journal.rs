use noplayout_core::show::*;
use serde_json::{Map, json};
use std::time::Duration;
use uuid::Uuid;

fn draft(name: &str) -> ItemDraft {
    ItemDraft {
        name: name.into(),
        graphic: GraphicRef {
            id: Uuid::now_v7(),
            version_hash: "abc".into(),
        },
        data: Map::new(),
        target: Target {
            channel_id: "1".into(),
            layer: 1,
        },
        live_update: true,
        mappings: vec![],
        pinned_actions: vec![],
    }
}
fn checked(r: &mut Rundown, edit: Edit) -> Change {
    let before = r.document().clone();
    let change = r.apply(edit).unwrap();
    assert!(!change.is_noop());
    let after = r.document().clone();
    let undo = r.undo().unwrap();
    assert_eq!(undo.kind, ChangeKind::Undo);
    assert_eq!(r.document(), &before);
    for item in &before.items {
        assert_eq!(r.item_by_take_id(item.take_id).unwrap(), &**item);
    }
    let redo = r.redo().unwrap();
    assert_eq!(redo.kind, ChangeKind::Redo);
    assert_eq!(r.document(), &after);
    for item in &after.items {
        assert_eq!(r.item_by_take_id(item.take_id).unwrap(), &**item);
    }
    assert!(redo.revision > undo.revision && undo.revision > change.revision);
    change
}

#[test]
fn every_edit_variant_undoes_and_redoes_exactly_including_keys_and_remaps() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    let add = checked(
        &mut r,
        Edit::Add {
            items: vec![draft("A"), draft("B")],
            position: Position::end(None),
            rule: AssignmentRule::HighestPlusOne,
        },
    );
    let a = add.inserted_items[0];
    let b = add.inserted_items[1];
    let g = Uuid::now_v7();
    let g2 = Uuid::now_v7();
    checked(
        &mut r,
        Edit::AddGroup {
            group: Group {
                id: g,
                name: "G".into(),
                collapsed: false,
            },
        },
    );
    checked(
        &mut r,
        Edit::AddGroup {
            group: Group {
                id: g2,
                name: "G2".into(),
                collapsed: false,
            },
        },
    );
    for edit in [
        Edit::RenameShow {
            name: "New show".into(),
        },
        Edit::RenameItem {
            item_id: a,
            name: "Renamed".into(),
        },
        Edit::SetTakeId {
            item_id: a,
            take_id: 10,
        },
        Edit::RenameGroup {
            group_id: g,
            name: "New group".into(),
        },
        Edit::CollapseGroup {
            group_id: g,
            collapsed: true,
        },
        Edit::CollapseGroup {
            group_id: g,
            collapsed: false,
        },
        Edit::Move {
            item_ids: vec![a],
            position: Position::end(Some(g)),
        },
        Edit::Move {
            item_ids: vec![b],
            position: Position::end(Some(g2)),
        },
        Edit::MoveGroup {
            group_id: g2,
            index: 0,
        },
        Edit::SetTarget {
            item_id: a,
            target: Target {
                channel_id: "4".into(),
                layer: 998,
            },
        },
        Edit::SetData {
            item_id: a,
            data: json!({"n": "saved"}).as_object().unwrap().clone(),
        },
        Edit::PatchData {
            item_id: a,
            field: "n".into(),
            value: Some(json!("new")),
        },
        Edit::PatchData {
            item_id: a,
            field: "n".into(),
            value: None,
        },
        Edit::PatchData {
            item_id: a,
            field: "null".into(),
            value: Some(json!(null)),
        },
        Edit::SetLiveUpdate {
            item_id: a,
            live_update: false,
        },
        Edit::SetPinnedActions {
            item_id: a,
            actions: vec!["startClock".into(), "stopClock".into()],
        },
        Edit::SetPinnedActions {
            item_id: a,
            actions: vec![],
        },
        Edit::PutTakeIdKey {
            replace: None,
            binding: TakeIdKey {
                key: "F1".into(),
                take_id: 10,
                action: KeyAction::Cue,
            },
        },
        Edit::PutTakeIdKey {
            replace: Some("F1".into()),
            binding: TakeIdKey {
                key: "F2".into(),
                take_id: 10,
                action: KeyAction::CueAndTake,
            },
        },
        Edit::SwapTakeIds { a, b },
        Edit::Renumber(Renumber {
            scope: RenumberScope::Show,
            start: 50,
            step: 5,
            grouping: GroupNumbering::Continuous,
        }),
        Edit::Renumber(Renumber {
            scope: RenumberScope::Group(g),
            start: 90,
            step: 1,
            grouping: GroupNumbering::Continuous,
        }),
        Edit::RemoveTakeIdKey { key: "F2".into() },
        Edit::Duplicate { item_id: a },
    ] {
        checked(&mut r, edit);
    }
    let source: Vec<RundownItem> = r.document().items.iter().map(|i| (**i).clone()).collect();
    checked(
        &mut r,
        Edit::Paste {
            items: source.clone(),
            position: Position::end(None),
        },
    );
    checked(
        &mut r,
        Edit::Import {
            items: source,
            position: Position::end(None),
        },
    );
    let mut exact = (*r.document().items[0]).clone();
    exact.id = Uuid::now_v7();
    exact.take_id = 9999;
    checked(
        &mut r,
        Edit::Insert {
            items: vec![exact],
            position: Position::end(None),
        },
    );
    checked(&mut r, Edit::DeleteGroup { group_id: g });
    checked(
        &mut r,
        Edit::Delete {
            item_ids: vec![a, b],
        },
    );
}

#[test]
fn redo_clears_only_after_successful_non_noop_edit_and_depth_is_bounded() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    assert!(r.undo().is_none());
    assert!(r.redo().is_none());
    for n in 0..(UNDO_DEPTH + 3) {
        r.apply(Edit::RenameShow {
            name: format!("{n}"),
        })
        .unwrap();
    }
    assert_eq!(r.history_depths(), (UNDO_DEPTH, 0));
    for _ in 0..UNDO_DEPTH {
        assert!(r.undo().is_some());
    }
    assert!(r.undo().is_none());
    assert_eq!(r.document().name, "2");
    let original = r.document().name.clone();
    r.apply(Edit::RenameShow { name: original }).unwrap();
    assert_eq!(r.history_depths(), (0, UNDO_DEPTH));
    assert!(
        r.apply(Edit::DeleteGroup {
            group_id: Uuid::now_v7()
        })
        .is_err()
    );
    assert_eq!(r.history_depths(), (0, UNDO_DEPTH));
    r.apply(Edit::RenameShow {
        name: "Branch".into(),
    })
    .unwrap();
    assert_eq!(r.history_depths(), (1, 0));
    assert!(r.redo().is_none());
}

#[test]
fn typed_fields_coalesce_only_for_adjacent_same_item_field_inside_500ms() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    let change = r
        .apply(Edit::Add {
            items: vec![draft("A"), draft("B")],
            position: Position::end(None),
            rule: AssignmentRule::HighestPlusOne,
        })
        .unwrap();
    let a = change.inserted_items[0];
    let b = change.inserted_items[1];
    let field = |r: &mut Rundown, id, f: &str, s: &str, ms| {
        r.edit_data_field(id, f.into(), Some(json!(s)), Duration::from_millis(ms))
            .unwrap()
    };
    field(&mut r, a, "text", "A", 0);
    field(&mut r, a, "text", "AB", 499);
    field(&mut r, a, "text", "ABC", 998);
    assert_eq!(r.history_depths(), (2, 0));
    r.undo().unwrap();
    assert!(!r.item_by_take_id(1).unwrap().data.contains_key("text"));
    r.redo().unwrap();
    assert_eq!(r.item_by_take_id(1).unwrap().data["text"], "ABC");
    field(&mut r, a, "text", "ABCD", 1000);
    assert_eq!(r.history_depths(), (3, 0)); // redo closes a typing group
    field(&mut r, a, "text", "ABCDE", 1501);
    assert_eq!(r.history_depths(), (4, 0));
    field(&mut r, a, "other", "x", 1502);
    field(&mut r, b, "other", "y", 1503);
    assert_eq!(r.history_depths(), (6, 0));
    r.apply(Edit::RenameShow {
        name: "Other op".into(),
    })
    .unwrap();
    field(&mut r, b, "other", "z", 1504);
    assert_eq!(r.history_depths(), (8, 0));
    // A clock regression must not accidentally coalesce.
    field(&mut r, b, "other", "q", 1000);
    assert_eq!(r.history_depths(), (9, 0));
}

#[test]
fn undo_never_restores_an_old_opaque_on_air_snapshot_or_emits_playout_actions() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    r.store_on_air(Some(json!({"saved": 1}).as_object().unwrap().clone()));
    r.apply(Edit::RenameShow {
        name: "Renamed".into(),
    })
    .unwrap();
    let air = json!({"saved": 2, "opaque": [1,null]})
        .as_object()
        .unwrap()
        .clone();
    r.store_on_air(Some(air.clone()));
    r.undo().unwrap();
    assert_eq!(r.document().on_air, Some(air.clone()));
    r.redo().unwrap();
    assert_eq!(r.document().on_air, Some(air));
    assert_eq!(r.history_depths(), (1, 0));
}

#[test]
fn peek_and_preview_show_what_undo_redo_would_do_without_mutating() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    assert!(r.peek_undo().is_none() && r.peek_redo().is_none());
    assert!(r.preview_undo().is_none() && r.preview_redo().is_none());
    let before_add = r.document().clone();
    let added = r
        .apply(Edit::Add {
            items: vec![draft("Scorebug"), draft("Lower third")],
            position: Position::end(None),
            rule: AssignmentRule::HighestPlusOne,
        })
        .unwrap();
    let scorebug = added.inserted_items[0];
    r.store_on_air(Some(json!({"takeId": 1}).as_object().unwrap().clone()));
    let revision = r.revision();
    let depths = r.history_depths();
    let current = r.document().clone();
    // Peek shows the snapshot undo would restore (no onAir: the service owns it).
    let peeked = r.peek_undo().unwrap().clone();
    assert_eq!(peeked, before_add);
    assert!(peeked.on_air.is_none());
    // The predicted Change names the on-air item as removed, so the service can refuse.
    let predicted = r.preview_undo().unwrap();
    assert_eq!(predicted.kind, ChangeKind::Undo);
    assert_eq!(predicted.removed_items, added.inserted_items);
    assert!(predicted.removed_items.contains(&scorebug));
    assert_eq!(r.revision(), revision);
    assert_eq!(r.history_depths(), depths);
    assert_eq!(r.document(), &current);
    assert!(r.peek_redo().is_none() && r.preview_redo().is_none());
    // The real undo returns exactly the predicted Change.
    let undone = r.undo().unwrap();
    assert_eq!(undone, predicted);
    // Redo preview mirrors it: the items come back and the current onAir is preserved.
    let redo_doc = r.peek_redo().unwrap().clone();
    assert_eq!(redo_doc.items, current.items);
    let predicted = r.preview_redo().unwrap();
    assert_eq!(predicted.kind, ChangeKind::Redo);
    assert_eq!(predicted.inserted_items, added.inserted_items);
    assert_eq!(r.redo().unwrap(), predicted);
    assert_eq!(r.document().on_air, current.on_air);
    // Remaps are predicted too, in the direction the step would apply them.
    r.apply(Edit::Renumber(Renumber {
        scope: RenumberScope::Show,
        start: 10,
        step: 10,
        grouping: GroupNumbering::Continuous,
    }))
    .unwrap();
    let predicted = r.preview_undo().unwrap();
    assert_eq!(predicted.take_id_remap, [(10, 1), (20, 2)]);
    assert_eq!(r.undo().unwrap(), predicted);
    let predicted = r.preview_redo().unwrap();
    assert_eq!(predicted.take_id_remap, [(1, 10), (2, 20)]);
    assert_eq!(r.redo().unwrap(), predicted);
}
