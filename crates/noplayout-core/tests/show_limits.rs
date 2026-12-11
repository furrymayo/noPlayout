use noplayout_core::show::*;
use serde_json::{Map, json};
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

fn item(n: u16) -> RundownItem {
    RundownItem {
        id: Uuid::now_v7(),
        take_id: n,
        name: format!("Item {n}"),
        group_id: None,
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
        links: Default::default(),
        hidden_actions: vec![],
    }
}
fn model(numbers: impl IntoIterator<Item = u16>) -> Rundown {
    let mut show = Show::new("Demo");
    show.items = numbers.into_iter().map(item).map(Arc::new).collect();
    Rundown::new(show).unwrap()
}
fn draft() -> ItemDraft {
    let i = item(1);
    ItemDraft {
        name: i.name,
        graphic: i.graphic,
        data: i.data,
        target: i.target,
        live_update: i.live_update,
        mappings: i.mappings,
        pinned_actions: i.pinned_actions,
    }
}

#[test]
fn three_hundred_items_batch_renumber_index_and_history_stay_fast() {
    let started = Instant::now();
    let mut r = Rundown::new(Show::new("Large show")).unwrap();
    let c = r
        .apply(Edit::Add {
            items: (0..300).map(|_| draft()).collect(),
            position: Position::end(None),
            rule: AssignmentRule::NextFreeAfterAbove,
        })
        .unwrap();
    assert_eq!(c.inserted_items.len(), 300);
    for start in 10..20 {
        let spec = Renumber {
            scope: RenumberScope::Show,
            start,
            step: 2,
            grouping: GroupNumbering::Continuous,
        };
        assert_eq!(r.preview_renumber(spec).unwrap().assignments.len(), 300);
        r.apply(Edit::Renumber(spec)).unwrap();
        r.undo().unwrap();
        r.redo().unwrap();
    }
    for n in 0..100_000 {
        let index = n % 300;
        assert_eq!(
            r.item_by_take_id(19 + index as u16 * 2).unwrap().id,
            c.inserted_items[index]
        );
    }
    assert!(r.document().validate().is_empty());
    // Gross regression guard, not a broadcast timing benchmark. Complexity is also
    // established by the hash-index / single-pass planner (ADR 0117).
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn free_number_rules_at_the_ceiling_and_total_exhaustion_are_atomic() {
    for rule in [
        AssignmentRule::NextFreeAfterAbove,
        AssignmentRule::HighestPlusOne,
    ] {
        // D-054 / G7 supersedes the old overflow refusal: both rules wrap to the lowest gap.
        let mut r = model([9999]);
        let added = r
            .apply(Edit::Add {
                items: vec![draft()],
                position: Position::end(None),
                rule,
            })
            .unwrap();
        assert_eq!(r.item_by_take_id(1).unwrap().id, added.inserted_items[0]);
        assert_eq!(r.document().items[0].take_id, 9999);
        assert_eq!(r.revision(), 1);
        r.undo().unwrap();
        assert_eq!(r.document().items.len(), 1);
        assert_eq!(r.document().items[0].take_id, 9999);
    }
    let mut r = model([9999]);
    let before = r.document().clone();
    // Duplicate/paste's next-free allocation wraps to a gap as well.
    r.apply(Edit::Duplicate {
        item_id: before.items[0].id,
    })
    .unwrap();
    assert_eq!(r.document().items[1].take_id, 1);
    let mut r = model(1..=9999);
    let before = r.document().clone();
    let id = before.items[0].id;
    let err = r
        .apply(Edit::SetTakeId {
            item_id: id,
            take_id: 10,
        })
        .unwrap_err();
    assert!(matches!(
        err,
        ShowError::TakeIdTaken {
            next_free: None,
            ..
        }
    ));
    assert_eq!(err.options(), ["Swap with Item 10"]);
    for edit in [
        Edit::Duplicate { item_id: id },
        Edit::Paste {
            items: vec![(*before.items[0]).clone()],
            position: Position::end(None),
        },
        Edit::Import {
            items: vec![(*before.items[0]).clone()],
            position: Position::end(None),
        },
    ] {
        assert_eq!(r.apply(edit), Err(ShowError::TakeIdsExhausted));
        assert_eq!(r.document(), &before);
        assert_eq!(r.history_depths(), (0, 0));
        assert_eq!(r.revision(), 0);
    }
}

#[test]
fn duplicate_incoming_numbers_are_remapped_but_free_numbers_and_existing_keys_are_kept() {
    let mut r = model([2, 15]);
    r.apply(Edit::PutTakeIdKey {
        replace: None,
        binding: TakeIdKey {
            key: "F1".into(),
            take_id: 2,
            action: KeyAction::Cue,
        },
    })
    .unwrap();
    let before = r.document().clone();
    let c = r
        .apply(Edit::Paste {
            items: vec![item(2), item(3), item(3)],
            position: Position::end(None),
        })
        .unwrap();
    assert_eq!(c.take_id_remap, [(2, 16), (3, 17)]);
    assert_eq!(
        r.document()
            .items
            .iter()
            .map(|i| i.take_id)
            .collect::<Vec<_>>(),
        [2, 15, 16, 3, 17]
    );
    assert_eq!(r.document().take_id_keys, before.take_id_keys);
    r.undo().unwrap();
    assert_eq!(r.document(), &before);
    r.redo().unwrap();
    assert_eq!(r.item_by_take_id(17).unwrap().id, c.inserted_items[2]);
}

#[test]
fn direct_batch_duplicates_and_invalid_content_leave_document_index_and_journal_unchanged() {
    let mut r = model([1]);
    let before = r.document().clone();
    let mut invalid = item(5);
    invalid.target.layer = 999;
    for edit in [
        Edit::Insert {
            items: vec![item(2), item(2)],
            position: Position::end(None),
        },
        Edit::Insert {
            items: vec![invalid.clone()],
            position: Position::end(None),
        },
        Edit::Paste {
            items: vec![invalid],
            position: Position::end(None),
        },
        Edit::PutTakeIdKey {
            replace: None,
            binding: TakeIdKey {
                key: "".into(),
                take_id: 1,
                action: KeyAction::Cue,
            },
        },
        Edit::RemoveTakeIdKey {
            key: "missing".into(),
        },
        Edit::Move {
            item_ids: vec![before.items[0].id],
            position: Position::end(Some(Uuid::now_v7())),
        },
    ] {
        assert!(r.apply(edit).is_err());
        assert_eq!(r.document(), &before);
        assert_eq!(r.item_by_take_id(1), Some(&*before.items[0]));
        assert_eq!(r.history_depths(), (0, 0));
        assert_eq!(r.revision(), 0);
    }
}

#[test]
fn grouped_numbering_reserves_empty_blocks_and_spills_large_groups_without_collision() {
    let mut show = Show::new("Demo");
    let groups: Vec<_> = (0..3)
        .map(|n| Group {
            id: Uuid::now_v7(),
            name: format!("G{n}"),
            collapsed: false,
        })
        .collect();
    show.items = (1..=13)
        .map(|n| {
            let mut i = item(n);
            i.group_id = Some(if n <= 12 { groups[0].id } else { groups[2].id });
            Arc::new(i)
        })
        .collect();
    show.groups = groups;
    let mut r = Rundown::new(show).unwrap();
    let spec = Renumber {
        scope: RenumberScope::Show,
        start: 10,
        step: 1,
        grouping: GroupNumbering::Tens,
    };
    let p = r.preview_renumber(spec).unwrap();
    assert_eq!(p.assignments[11].2, 21);
    assert_eq!(p.assignments[12].2, 30);
    r.apply(Edit::Renumber(spec)).unwrap();
    assert!(r.document().validate().is_empty());
    // Empty show previews and swaps of an item with itself are nonmutating.
    let r = model([]);
    assert_eq!(r.preview_renumber(spec).unwrap().message(), None);
    let mut r = model([1]);
    let id = r.document().items[0].id;
    assert!(
        r.apply(Edit::SwapTakeIds { a: id, b: id })
            .unwrap()
            .is_noop()
    );
    assert_eq!(r.history_depths(), (0, 0));
}

#[test]
fn validation_reports_invalid_id_versions_pin_sets_and_key_ranges_together() {
    let mut show = model([1]).document().clone();
    let g = Group {
        id: Uuid::nil(),
        name: "G".into(),
        collapsed: false,
    };
    show.groups.push(g);
    let first = Arc::make_mut(&mut show.items[0]);
    first.id = Uuid::nil();
    first.take_id = 0;
    first.pinned_actions = vec!["".into(), "x".into(), "x".into()];
    show.take_id_keys = vec![TakeIdKey {
        key: " ".into(),
        take_id: 10000,
        action: KeyAction::Cue,
    }];
    let errors = show.validate();
    for p in [
        "groups[0].id",
        "items[0].id",
        "items[0].takeId",
        "items[0].pinnedActions",
        "takeIdKeys[0].key",
        "takeIdKeys[0].takeId",
    ] {
        assert!(
            errors.iter().any(|e| e.path == p),
            "missing {p}: {errors:?}"
        );
    }
    assert!(Rundown::new(show).is_err());
    // Missing required fields and unknown group fields also have precise load paths.
    let mut value = serde_json::to_value(model([1]).document()).unwrap();
    value.as_object_mut().unwrap().remove("items");
    assert!(
        Show::from_json(&value.to_string())
            .unwrap_err()
            .iter()
            .any(|e| e.path == "items")
    );
    value["items"] = json!([]);
    value["groups"] = json!([{"id": Uuid::now_v7(),"name":"G","collapsed":false,"extra":1}]);
    assert!(
        Show::from_json(&value.to_string())
            .unwrap_err()
            .iter()
            .any(|e| e.path == "groups[0].extra")
    );
}

/// A realistic item: 20 data fields of ~45 characters and 5 opaque mapping objects.
fn realistic(n: u16) -> RundownItem {
    let mut i = item(n);
    i.data = (0..20)
        .map(|f| {
            (
                format!("field{f:02}"),
                json!(format!(
                    "Lorem ipsum dolor sit amet, consectetur {n:04}-{f:02}"
                )),
            )
        })
        .collect();
    i.mappings = (0..5)
        .map(|m| {
            json!({
                "field": format!("field{m:02}"),
                "source": format!("source-{n}"),
                "path": format!("$.rows[{m}].value"),
                "transform": {"kind": "text", "format": "{value}"},
            })
        })
        .collect();
    i
}

#[test]
fn undo_journal_stays_inside_the_byte_budget_on_a_realistic_show() {
    let mut show = Show::new("Realistic");
    show.items = (1..=300).map(realistic).map(Arc::new).collect();
    let mut r = Rundown::new(show).unwrap();
    let snapshot_bytes = serde_json::to_vec(r.document()).unwrap().len();
    assert!(snapshot_bytes > 400 * 1024, "{snapshot_bytes}");
    // Whole-show edits replace every item, so each entry newly owns a full snapshot.
    for n in 0..250u16 {
        r.apply(Edit::Renumber(Renumber {
            scope: RenumberScope::Show,
            start: 10 + n,
            step: 1,
            grouping: GroupNumbering::Continuous,
        }))
        .unwrap();
    }
    let (depth, _) = r.history_depths();
    assert!(depth <= UNDO_DEPTH);
    assert!(
        depth * snapshot_bytes <= UNDO_BYTES,
        "depth {depth} × {snapshot_bytes} B exceeds the budget"
    );
    assert!(r.history_bytes() <= UNDO_BYTES, "{}", r.history_bytes());
    assert!(r.history_bytes() > UNDO_BYTES - 2 * snapshot_bytes);
    assert!(depth >= 24, "budget evicts too aggressively: depth {depth}");
    // Undo still reaches the oldest retained entry, and no further.
    for _ in 0..depth {
        assert!(r.undo().is_some());
    }
    assert!(r.undo().is_none());
    assert_eq!(
        r.document().items[0].take_id,
        10 + (249 - depth) as u16,
        "oldest retained entry"
    );
}

fn invalid_paths(err: ShowError) -> Vec<String> {
    match err {
        ShowError::Invalid(errors) => errors.into_iter().map(|e| e.path).collect(),
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[test]
fn batch_errors_use_the_callers_item_index_and_never_name_a_holder_outside_the_show() {
    let mut r = model([1]);
    let before = r.document().clone();
    // Batch-internal duplicates are refused with the batch index, not as TakeIdTaken by an
    // item that is not in the show.
    let err = r
        .apply(Edit::Insert {
            items: vec![item(2), item(2)],
            position: Position::end(None),
        })
        .unwrap_err();
    assert_eq!(
        err,
        ShowError::Invalid(vec![ValidationError {
            path: "items[1].takeId".into(),
            message: "Duplicate Take ID.".into(),
        }])
    );
    // Content errors report the input batch index (candidate index would be one higher).
    let mut bad = draft();
    bad.target.layer = 999;
    let err = r
        .apply(Edit::Add {
            items: vec![draft(), bad],
            position: Position::end(None),
            rule: AssignmentRule::HighestPlusOne,
        })
        .unwrap_err();
    assert_eq!(invalid_paths(err), ["items[1].target.layer"]);
    let mut bad = item(5);
    bad.target.layer = 999;
    let err = r
        .apply(Edit::Insert {
            items: vec![bad.clone()],
            position: Position::end(None),
        })
        .unwrap_err();
    assert_eq!(invalid_paths(err), ["items[0].target.layer"]);
    let err = r
        .apply(Edit::Paste {
            items: vec![item(5), item(0)],
            position: Position::end(None),
        })
        .unwrap_err();
    assert_eq!(invalid_paths(err), ["items[1].takeId"]);
    let err = r
        .apply(Edit::Paste {
            items: vec![item(5), bad],
            position: Position::end(None),
        })
        .unwrap_err();
    assert_eq!(invalid_paths(err), ["items[1].target.layer"]);
    assert_eq!(r.document(), &before);
    assert_eq!(r.history_depths(), (0, 0));
}

#[test]
fn a_single_field_edit_costs_the_journal_only_the_item_it_changed() {
    let mut show = Show::new("Realistic");
    show.items = (1..=300).map(realistic).map(Arc::new).collect();
    let mut r = Rundown::new(show).unwrap();
    let item = r.document().items[150].id;
    // The first edit also pays for the shared before snapshot; measure a steady-state edit.
    r.apply(Edit::RenameShow {
        name: "Warm".into(),
    })
    .unwrap();
    let before = r.history_bytes();
    r.apply(Edit::PatchData {
        item_id: item,
        field: "field07".into(),
        value: Some(json!("Edited once")),
    })
    .unwrap();
    let per_entry = r.history_bytes() - before;
    assert!(per_entry < 10 * 1024, "{per_entry} B for one field edit");
    // 200 single-field edits stay far below the budget; whole-show edits are bounded by it.
    for n in 0..200u16 {
        let id = r.document().items[(n % 300) as usize].id;
        r.apply(Edit::PatchData {
            item_id: id,
            field: "field00".into(),
            value: Some(json!(format!("edit {n}"))),
        })
        .unwrap();
    }
    assert!(r.history_bytes() < 4 * 1024 * 1024, "{}", r.history_bytes());
    assert_eq!(r.history_depths().0, UNDO_DEPTH);
}
