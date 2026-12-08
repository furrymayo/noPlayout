use noplayout_core::show::*;
use serde_json::{Map, json};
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
fn add(r: &mut Rundown, name: &str, after: Option<Uuid>, rule: AssignmentRule) -> Uuid {
    r.apply(Edit::Add {
        items: vec![draft(name)],
        position: Position {
            group_id: None,
            after,
        },
        rule,
    })
    .unwrap()
    .inserted_items[0]
}
fn numbers(r: &Rundown) -> Vec<u16> {
    r.document().items.iter().map(|i| i.take_id).collect()
}

#[test]
fn add_assigns_empty_show_and_after_above_or_highest_without_quadratic_lookup() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    let a = add(&mut r, "A", None, AssignmentRule::NextFreeAfterAbove);
    assert_eq!(numbers(&r), [1]);
    r.apply(Edit::SetTakeId {
        item_id: a,
        take_id: 12,
    })
    .unwrap();
    let b = add(&mut r, "B", Some(a), AssignmentRule::NextFreeAfterAbove);
    assert_eq!(numbers(&r), [12, 13]);
    r.apply(Edit::SetTakeId {
        item_id: b,
        take_id: 15,
    })
    .unwrap();
    add(&mut r, "C", Some(a), AssignmentRule::NextFreeAfterAbove);
    assert_eq!(numbers(&r), [12, 13, 15]);
    add(&mut r, "D", Some(a), AssignmentRule::NextFreeAfterAbove);
    assert_eq!(numbers(&r), [12, 16, 13, 15]);
    add(&mut r, "E", Some(a), AssignmentRule::HighestPlusOne);
    assert_eq!(numbers(&r), [12, 17, 16, 13, 15]);
    assert_eq!(r.item_by_take_id(12).unwrap().id, a);
    assert_eq!(r.describe_take_id(12), Some("12 A".into()));
    assert_eq!(r.describe_take_id(47), None);
}

#[test]
fn direct_set_and_exact_insert_refuse_duplicates_with_ui_options_atomically() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    let a = add(&mut r, "Scorebug", None, AssignmentRule::HighestPlusOne);
    let b = add(&mut r, "B", None, AssignmentRule::HighestPlusOne);
    r.apply(Edit::SetTakeId {
        item_id: a,
        take_id: 10,
    })
    .unwrap();
    r.apply(Edit::SetTakeId {
        item_id: b,
        take_id: 15,
    })
    .unwrap();
    let before = r.document().clone();
    let err = r
        .apply(Edit::SetTakeId {
            item_id: b,
            take_id: 10,
        })
        .unwrap_err();
    assert_eq!(err.message(), "10 is already Scorebug.");
    assert_eq!(err.options(), ["Use 16 (next free)", "Swap with Scorebug"]);
    assert!(
        matches!(err, ShowError::TakeIdTaken { number: 10, holder_item_id, ref holder_name, next_free: Some(16) } if holder_item_id == a && holder_name == "Scorebug")
    );
    assert_eq!(r.document(), &before);
    let mut copied = (*before.items[0]).clone();
    copied.id = Uuid::now_v7();
    assert!(matches!(
        r.apply(Edit::Insert {
            items: vec![copied],
            position: Position::end(None)
        }),
        Err(ShowError::TakeIdTaken { .. })
    ));
    assert_eq!(r.document(), &before);
    for n in [0, 10000, u16::MAX] {
        assert!(
            r.apply(Edit::SetTakeId {
                item_id: b,
                take_id: n
            })
            .is_err()
        );
        assert_eq!(r.document(), &before);
    }
    // Idempotent exact set does not become a duplicate or a change.
    assert!(
        r.apply(Edit::SetTakeId {
            item_id: a,
            take_id: 10
        })
        .unwrap()
        .is_noop()
    );
}

#[test]
fn item_content_delete_and_group_operations_return_changes_and_preserve_invariants() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    let a = add(&mut r, "A", None, AssignmentRule::HighestPlusOne);
    let b = add(&mut r, "B", None, AssignmentRule::HighestPlusOne);
    let group = Group {
        id: Uuid::now_v7(),
        name: "First".into(),
        collapsed: false,
    };
    let g = group.id;
    let group2 = Group {
        id: Uuid::now_v7(),
        name: "Second".into(),
        collapsed: false,
    };
    let g2 = group2.id;
    r.apply(Edit::AddGroup { group }).unwrap();
    r.apply(Edit::AddGroup { group: group2 }).unwrap();
    r.apply(Edit::Move {
        item_ids: vec![a],
        position: Position::end(Some(g)),
    })
    .unwrap();
    r.apply(Edit::Move {
        item_ids: vec![b],
        position: Position::end(Some(g2)),
    })
    .unwrap();
    r.apply(Edit::MoveGroup {
        group_id: g2,
        index: 0,
    })
    .unwrap();
    assert_eq!(r.document().items[0].id, b);
    r.apply(Edit::RenameShow {
        name: "Renamed".into(),
    })
    .unwrap();
    r.apply(Edit::RenameItem {
        item_id: a,
        name: "New A".into(),
    })
    .unwrap();
    r.apply(Edit::RenameGroup {
        group_id: g,
        name: "Renamed group".into(),
    })
    .unwrap();
    r.apply(Edit::CollapseGroup {
        group_id: g,
        collapsed: true,
    })
    .unwrap();
    r.apply(Edit::SetTarget {
        item_id: a,
        target: Target {
            channel_id: "2".into(),
            layer: 998,
        },
    })
    .unwrap();
    r.apply(Edit::SetData {
        item_id: a,
        data: json!({"a": 1, "b": 2}).as_object().unwrap().clone(),
    })
    .unwrap();
    r.apply(Edit::PatchData {
        item_id: a,
        field: "a".into(),
        value: Some(json!(3)),
    })
    .unwrap();
    r.apply(Edit::PatchData {
        item_id: a,
        field: "b".into(),
        value: None,
    })
    .unwrap();
    r.apply(Edit::SetLiveUpdate {
        item_id: a,
        live_update: false,
    })
    .unwrap();
    r.apply(Edit::SetPinnedActions {
        item_id: a,
        actions: vec!["startClock".into()],
    })
    .unwrap();
    let item = r.item_by_take_id(1).unwrap();
    assert_eq!(item.name, "New A");
    assert_eq!(item.data, json!({"a": 3}).as_object().unwrap().clone());
    assert_eq!(item.target.channel_id, "2");
    assert_eq!(item.target.layer, 998);
    assert!(!item.live_update);
    assert_eq!(item.pinned_actions, ["startClock"]);
    r.apply(Edit::SetPinnedActions {
        item_id: a,
        actions: vec![],
    })
    .unwrap();
    let deleted = r.apply(Edit::DeleteGroup { group_id: g2 }).unwrap();
    assert!(deleted.affected_items.contains(&b));
    assert_eq!(r.document().items[0].id, a);
    assert_eq!(r.document().items[1].group_id, None);
    let change = r
        .apply(Edit::Delete {
            item_ids: vec![a, b],
        })
        .unwrap();
    assert_eq!(change.removed_items, [a, b]);
    assert!(change.affected_items.is_empty());
    assert!(r.document().items.is_empty());
    assert!(r.item_by_take_id(1).is_none());
    assert!(r.document().validate().is_empty());
}

#[test]
fn multi_move_preserves_rundown_selection_order_and_bad_edits_are_atomic() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    let a = add(&mut r, "A", None, AssignmentRule::HighestPlusOne);
    let b = add(&mut r, "B", None, AssignmentRule::HighestPlusOne);
    let c = add(&mut r, "C", None, AssignmentRule::HighestPlusOne);
    r.apply(Edit::Move {
        item_ids: vec![b, a],
        position: Position {
            group_id: None,
            after: Some(c),
        },
    })
    .unwrap();
    assert_eq!(
        r.document().items.iter().map(|i| i.id).collect::<Vec<_>>(),
        [c, a, b]
    );
    let before = r.document().clone();
    for edit in [
        Edit::Move {
            item_ids: vec![a],
            position: Position {
                group_id: None,
                after: Some(a),
            },
        },
        Edit::Move {
            item_ids: vec![a, a],
            position: Position::end(None),
        },
        Edit::Delete {
            item_ids: vec![a, Uuid::now_v7()],
        },
        Edit::RenameItem {
            item_id: Uuid::now_v7(),
            name: "oops".into(),
        },
        Edit::SetTarget {
            item_id: a,
            target: Target {
                channel_id: "0".into(),
                layer: 999,
            },
        },
        Edit::SetPinnedActions {
            item_id: a,
            actions: vec!["x".into(), "x".into()],
        },
        Edit::DeleteGroup {
            group_id: Uuid::now_v7(),
        },
        Edit::MoveGroup {
            group_id: Uuid::now_v7(),
            index: 0,
        },
    ] {
        assert!(r.apply(edit).is_err());
        assert_eq!(r.document(), &before);
    }
}

#[test]
fn duplicate_paste_and_import_never_copy_taken_numbers_and_report_remaps() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    let a = add(&mut r, "A", None, AssignmentRule::HighestPlusOne);
    r.apply(Edit::SetTakeId {
        item_id: a,
        take_id: 2,
    })
    .unwrap();
    let b = add(&mut r, "B", None, AssignmentRule::HighestPlusOne);
    r.apply(Edit::SetTakeId {
        item_id: b,
        take_id: 3,
    })
    .unwrap();
    let c = add(&mut r, "C", None, AssignmentRule::HighestPlusOne);
    r.apply(Edit::SetTakeId {
        item_id: c,
        take_id: 10,
    })
    .unwrap();
    let d = add(&mut r, "D", None, AssignmentRule::HighestPlusOne);
    r.apply(Edit::SetTakeId {
        item_id: d,
        take_id: 15,
    })
    .unwrap();
    let source: Vec<RundownItem> = r.document().items[..3]
        .iter()
        .map(|i| (**i).clone())
        .collect();
    let change = r
        .apply(Edit::Paste {
            items: source.clone(),
            position: Position::end(None),
        })
        .unwrap();
    assert_eq!(change.take_id_remap, [(2, 16), (3, 17), (10, 18)]);
    assert_eq!(
        change.paste_remap_message(),
        Some("3 pasted items got new Take IDs: 2 → 16, 3 → 17, 10 → 18".into())
    );
    assert_eq!(change.inserted_items.len(), 3);
    assert_ne!(change.inserted_items[0], a);
    let dup = r.apply(Edit::Duplicate { item_id: a }).unwrap();
    assert_eq!(r.document().items[1].take_id, 19);
    assert_ne!(dup.inserted_items[0], a);
    let change = r
        .apply(Edit::Import {
            items: source,
            position: Position::end(None),
        })
        .unwrap();
    assert_eq!(change.take_id_remap, [(2, 20), (3, 21), (10, 22)]);
    assert!(r.document().validate().is_empty());
}

#[test]
fn paste_reserves_free_incoming_numbers_before_remapping_conflicts() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    add(&mut r, "A", None, AssignmentRule::HighestPlusOne);
    let mut incoming = (*r.document().items[0]).clone();
    incoming.take_id = 2;
    let collision = (*r.document().items[0]).clone();
    let c = r
        .apply(Edit::Paste {
            items: vec![collision, incoming],
            position: Position::end(None),
        })
        .unwrap();
    assert_eq!(numbers(&r), [1, 3, 2]);
    assert_eq!(c.take_id_remap, [(1, 3)]);
}

#[test]
fn key_edits_swap_and_renumber_follow_numbers_with_a_nonmutating_preview() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    let a = add(&mut r, "A", None, AssignmentRule::HighestPlusOne);
    let b = add(&mut r, "B", None, AssignmentRule::HighestPlusOne);
    r.apply(Edit::PutTakeIdKey {
        replace: None,
        binding: TakeIdKey {
            key: "F1".into(),
            take_id: 1,
            action: KeyAction::Cue,
        },
    })
    .unwrap();
    r.apply(Edit::PutTakeIdKey {
        replace: None,
        binding: TakeIdKey {
            key: "F2".into(),
            take_id: 2,
            action: KeyAction::CueAndTake,
        },
    })
    .unwrap();
    r.apply(Edit::PutTakeIdKey {
        replace: None,
        binding: TakeIdKey {
            key: "F3".into(),
            take_id: 47,
            action: KeyAction::Cue,
        },
    })
    .unwrap();
    r.apply(Edit::SwapTakeIds { a, b }).unwrap();
    assert_eq!(numbers(&r), [2, 1]);
    assert_eq!(
        r.document()
            .take_id_keys
            .iter()
            .map(|k| k.take_id)
            .collect::<Vec<_>>(),
        [2, 1, 47]
    );
    let spec = Renumber {
        scope: RenumberScope::Show,
        start: 10,
        step: 5,
        grouping: GroupNumbering::Continuous,
    };
    let before = r.document().clone();
    let revision = r.revision();
    let preview = r.preview_renumber(spec).unwrap();
    assert_eq!(preview.range, Some((10, 15)));
    assert_eq!(preview.message(), Some("New Take IDs: 10–15".into()));
    assert_eq!(r.document(), &before);
    assert_eq!(r.revision(), revision);
    r.apply(Edit::Renumber(spec)).unwrap();
    assert_eq!(numbers(&r), [10, 15]);
    assert_eq!(r.item_by_take_id(10).unwrap().id, a);
    assert_eq!(
        r.document()
            .take_id_keys
            .iter()
            .map(|k| k.take_id)
            .collect::<Vec<_>>(),
        [10, 15, 47]
    );
    r.apply(Edit::PutTakeIdKey {
        replace: Some("F1".into()),
        binding: TakeIdKey {
            key: "F4".into(),
            take_id: 15,
            action: KeyAction::CueAndTake,
        },
    })
    .unwrap();
    r.apply(Edit::RemoveTakeIdKey { key: "F2".into() }).unwrap();
    assert_eq!(
        r.document()
            .take_id_keys
            .iter()
            .map(|k| k.key.as_str())
            .collect::<Vec<_>>(),
        ["F4", "F3"]
    );
    assert!(
        r.apply(Edit::PutTakeIdKey {
            replace: None,
            binding: r.document().take_id_keys[0].clone()
        })
        .is_err()
    );
}

#[test]
fn renumber_group_tens_hundreds_and_limits_are_atomic() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    for name in ["A", "B", "C", "D"] {
        add(&mut r, name, None, AssignmentRule::HighestPlusOne);
    }
    let g = Uuid::now_v7();
    let g2 = Uuid::now_v7();
    r.apply(Edit::AddGroup {
        group: Group {
            id: g,
            name: "G".into(),
            collapsed: false,
        },
    })
    .unwrap();
    r.apply(Edit::AddGroup {
        group: Group {
            id: g2,
            name: "G2".into(),
            collapsed: false,
        },
    })
    .unwrap();
    let ids: Vec<_> = r.document().items.iter().map(|i| i.id).collect();
    r.apply(Edit::Move {
        item_ids: ids[..2].to_vec(),
        position: Position::end(Some(g)),
    })
    .unwrap();
    r.apply(Edit::Move {
        item_ids: ids[2..3].to_vec(),
        position: Position::end(Some(g2)),
    })
    .unwrap();
    let spec = Renumber {
        scope: RenumberScope::Group(g),
        start: 40,
        step: 2,
        grouping: GroupNumbering::Continuous,
    };
    r.apply(Edit::Renumber(spec)).unwrap();
    assert_eq!(numbers(&r), [40, 42, 3, 4]);
    for (mode, expected) in [
        (GroupNumbering::Tens, vec![10, 11, 20, 30]),
        (GroupNumbering::Hundreds, vec![10, 11, 110, 210]),
    ] {
        r.apply(Edit::Renumber(Renumber {
            scope: RenumberScope::Show,
            start: 10,
            step: 1,
            grouping: mode,
        }))
        .unwrap();
        assert_eq!(numbers(&r), expected);
    }
    let before = r.document().clone();
    for spec in [
        Renumber {
            scope: RenumberScope::Show,
            start: 9999,
            step: 1,
            grouping: GroupNumbering::Continuous,
        },
        Renumber {
            scope: RenumberScope::Show,
            start: 1,
            step: 0,
            grouping: GroupNumbering::Continuous,
        },
        Renumber {
            scope: RenumberScope::Group(g),
            start: 110,
            step: 1,
            grouping: GroupNumbering::Continuous,
        },
    ] {
        assert!(r.preview_renumber(spec).is_err());
        assert!(r.apply(Edit::Renumber(spec)).is_err());
        assert_eq!(r.document(), &before);
    }
}

#[test]
fn deleting_a_group_appends_its_items_after_existing_ungrouped_items() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    let a = add(&mut r, "Grouped", None, AssignmentRule::HighestPlusOne);
    let b = add(&mut r, "Ungrouped", None, AssignmentRule::HighestPlusOne);
    let g = Uuid::now_v7();
    r.apply(Edit::AddGroup {
        group: Group {
            id: g,
            name: "G".into(),
            collapsed: false,
        },
    })
    .unwrap();
    r.apply(Edit::Move {
        item_ids: vec![a],
        position: Position::end(Some(g)),
    })
    .unwrap();
    let before = r.document().clone();
    r.apply(Edit::DeleteGroup { group_id: g }).unwrap();
    assert_eq!(
        r.document().items.iter().map(|i| i.id).collect::<Vec<_>>(),
        [b, a]
    );
    assert!(r.document().items.iter().all(|i| i.group_id.is_none()));
    assert!(r.document().validate().is_empty());
    r.undo().unwrap();
    assert_eq!(r.document(), &before);
    r.redo().unwrap();
    assert_eq!(r.document().items[1].id, a);
}

#[test]
fn add_batch_rolls_back_when_id_space_is_exhausted() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    let a = add(&mut r, "A", None, AssignmentRule::HighestPlusOne);
    r.apply(Edit::SetTakeId {
        item_id: a,
        take_id: 9998,
    })
    .unwrap();
    // G7 (ADR 0117 §5 amendment): past 9999 the batch wraps to the lowest free numbers.
    r.apply(Edit::Add {
        items: vec![draft("B"), draft("C")],
        position: Position::end(None),
        rule: AssignmentRule::HighestPlusOne,
    })
    .unwrap();
    assert_eq!(numbers(&r), [9998, 9999, 1]);
    // Every number used: the whole batch is refused and nothing changes.
    r.apply(Edit::Add {
        items: (0..9996).map(|n| draft(&format!("F{n}"))).collect(),
        position: Position::end(None),
        rule: AssignmentRule::HighestPlusOne,
    })
    .unwrap();
    assert_eq!(r.document().items.len(), 9999);
    let before = r.document().clone();
    assert_eq!(
        r.apply(Edit::Add {
            items: vec![draft("D"), draft("E")],
            position: Position::end(None),
            rule: AssignmentRule::NextFreeAfterAbove
        })
        .unwrap_err(),
        ShowError::TakeIdsExhausted
    );
    assert_eq!(r.document(), &before);
    assert_eq!(r.item_by_take_id(9998).unwrap().id, a);
}

#[test]
fn change_reports_content_changes_not_positional_shifts() {
    let mut r = Rundown::new(Show::new("Demo")).unwrap();
    let c = r
        .apply(Edit::Add {
            items: (0..300).map(|n| draft(&format!("Item {n}"))).collect(),
            position: Position::end(None),
            rule: AssignmentRule::HighestPlusOne,
        })
        .unwrap();
    assert_eq!(c.affected_items.len(), 300);
    assert_eq!(c.affected_items, c.inserted_items);
    assert!(c.removed_items.is_empty() && !c.order_changed);
    // Append: only the new item.
    let appended = add(&mut r, "Appended", None, AssignmentRule::HighestPlusOne);
    let g = Uuid::now_v7();
    r.apply(Edit::AddGroup {
        group: Group {
            id: g,
            name: "Top".into(),
            collapsed: false,
        },
    })
    .unwrap();
    // Add into a new first group shifts every other item's position, not its content.
    let top = r
        .apply(Edit::Add {
            items: vec![draft("Top item")],
            position: Position::end(Some(g)),
            rule: AssignmentRule::HighestPlusOne,
        })
        .unwrap();
    assert_eq!(top.affected_items, top.inserted_items);
    assert!(top.removed_items.is_empty() && !top.order_changed);
    // Delete the first item: nothing is affected, one is removed.
    let first = r.document().items[0].id;
    let deleted = r
        .apply(Edit::Delete {
            item_ids: vec![first],
        })
        .unwrap();
    assert_eq!(deleted.affected_items, Vec::<Uuid>::new());
    assert_eq!(deleted.removed_items, [first]);
    assert!(deleted.inserted_items.is_empty() && !deleted.order_changed);
    // Rename one: that one.
    let renamed = r
        .apply(Edit::RenameItem {
            item_id: appended,
            name: "Renamed".into(),
        })
        .unwrap();
    assert_eq!(renamed.affected_items, [appended]);
    assert!(renamed.removed_items.is_empty() && !renamed.order_changed);
    // Move within the same group: order only. Move into another group: content (groupId).
    let second = r.document().items[1].id;
    let moved = r
        .apply(Edit::Move {
            item_ids: vec![appended],
            position: Position {
                group_id: None,
                after: Some(second),
            },
        })
        .unwrap();
    assert!(moved.order_changed);
    assert!(moved.affected_items.is_empty() && moved.removed_items.is_empty());
    let regrouped = r
        .apply(Edit::Move {
            item_ids: vec![appended],
            position: Position::end(Some(g)),
        })
        .unwrap();
    assert_eq!(regrouped.affected_items, [appended]);
    assert!(regrouped.order_changed);
    // Undo reports the inverse sets.
    let undone = r.undo().unwrap();
    assert_eq!(undone.affected_items, [appended]);
    assert!(undone.order_changed && undone.removed_items.is_empty());
    r.undo().unwrap();
    r.undo().unwrap();
    let restored = r.undo().unwrap();
    assert_eq!(restored.inserted_items, [first]);
    assert_eq!(restored.affected_items, [first]);
    assert!(!restored.order_changed);
}

/// G7 (ADR 0117 §5 amendment, GAP-E5): with 9999 used and a gap at 7, Add under both rules
/// and Duplicate take the lowest free number instead of refusing.
#[test]
fn take_ids_wrap_to_the_lowest_free_number_past_9999() {
    let mut r = Rundown::new(Show::new("Full")).unwrap();
    let mut ids = vec![];
    for _ in 0..8 {
        ids.push(add(&mut r, "x", None, AssignmentRule::HighestPlusOne));
    }
    assert_eq!(numbers(&r), [1, 2, 3, 4, 5, 6, 7, 8]);
    // Free the gap at 7 and park the last item on 9999.
    r.apply(Edit::SetTakeId {
        item_id: ids[6],
        take_id: 9,
    })
    .unwrap();
    r.apply(Edit::SetTakeId {
        item_id: ids[7],
        take_id: 9999,
    })
    .unwrap();
    assert_eq!(numbers(&r), [1, 2, 3, 4, 5, 6, 9, 9999]);
    let a = add(&mut r, "A", None, AssignmentRule::HighestPlusOne);
    assert_eq!(
        r.document()
            .items
            .iter()
            .find(|i| i.id == a)
            .unwrap()
            .take_id,
        7
    );
    // Below 9999 (the one above) there is no next number: the lowest free one, 8.
    let b = add(
        &mut r,
        "B",
        Some(ids[7]),
        AssignmentRule::NextFreeAfterAbove,
    );
    assert_eq!(
        r.document()
            .items
            .iter()
            .find(|i| i.id == b)
            .unwrap()
            .take_id,
        8
    );
    let change = r.apply(Edit::Duplicate { item_id: ids[7] }).unwrap();
    let dup = change.inserted_items[0];
    assert_eq!(
        r.document()
            .items
            .iter()
            .find(|i| i.id == dup)
            .unwrap()
            .take_id,
        10
    );
    // Paste remaps wrap the same way.
    let mut pasted = (*r.document().items[0]).clone();
    pasted.take_id = 9999;
    let change = r
        .apply(Edit::Paste {
            items: vec![pasted],
            position: Position::end(None),
        })
        .unwrap();
    assert_eq!(change.take_id_remap, [(9999, 11)]);
}
