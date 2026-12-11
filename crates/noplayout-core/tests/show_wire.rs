//! Wire shapes of the show model's input and output types (ADR 0117 §8, R2-6).
use noplayout_core::show::*;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::fmt::Debug;
use uuid::Uuid;

fn round_trip<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T) -> Value {
    let json = serde_json::to_value(value).unwrap();
    let back: T = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(&back, value, "{json}");
    json
}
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
        data: json!({"score": 2, "nested": {"x": [1, null]}})
            .as_object()
            .unwrap()
            .clone(),
        target: Target {
            channel_id: "1".into(),
            layer: 1,
        },
        live_update: true,
        mappings: vec![json!({"future": true})],
        pinned_actions: vec!["startClock".into()],
        links: Default::default(),
        hidden_actions: vec![],
    }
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
/// Exhaustive by construction: a new variant fails to compile until it is named here.
fn op_name(edit: &Edit) -> &'static str {
    match edit {
        Edit::Add { .. } => "add",
        Edit::Insert { .. } => "insert",
        Edit::SetTakeId { .. } => "setTakeId",
        Edit::SwapTakeIds { .. } => "swapTakeIds",
        Edit::Duplicate { .. } => "duplicate",
        Edit::Paste { .. } => "paste",
        Edit::Import { .. } => "import",
        Edit::Renumber(_) => "renumber",
        Edit::PutTakeIdKey { .. } => "putTakeIdKey",
        Edit::RemoveTakeIdKey { .. } => "removeTakeIdKey",
        Edit::RenameShow { .. } => "renameShow",
        Edit::Delete { .. } => "delete",
        Edit::RenameItem { .. } => "renameItem",
        Edit::Move { .. } => "move",
        Edit::SetTarget { .. } => "setTarget",
        Edit::SetData { .. } => "setData",
        Edit::ResetData { .. } => "resetData",
        Edit::PatchData { .. } => "patchData",
        Edit::SetLinkedFields { .. } => "setLinkedFields",
        Edit::SetHiddenActions { .. } => "setHiddenActions",
        Edit::SetLiveUpdate { .. } => "setLiveUpdate",
        Edit::SetPinnedActions { .. } => "setPinnedActions",
        Edit::AddGroup { .. } => "addGroup",
        Edit::RenameGroup { .. } => "renameGroup",
        Edit::DeleteGroup { .. } => "deleteGroup",
        Edit::CollapseGroup { .. } => "collapseGroup",
        Edit::MoveGroup { .. } => "moveGroup",
    }
}

#[test]
fn position_and_item_draft_round_trip_in_camel_case() {
    let g = Uuid::now_v7();
    let a = Uuid::now_v7();
    let json = round_trip(&Position {
        group_id: Some(g),
        after: Some(a),
    });
    assert_eq!(json, json!({"groupId": g, "after": a}));
    assert_eq!(
        round_trip(&Position::end(None)),
        json!({"groupId": null, "after": null})
    );
    let json = round_trip(&draft());
    assert_eq!(json["liveUpdate"], true);
    assert_eq!(json["pinnedActions"], json!(["startClock"]));
    assert_eq!(json["target"]["channelId"], "1");
    assert!(json.get("takeId").is_none() && json.get("id").is_none());
}

#[test]
fn every_edit_variant_round_trips_as_an_op_tagged_object() {
    let id = Uuid::now_v7();
    let other = Uuid::now_v7();
    let g = Uuid::now_v7();
    let position = Position {
        group_id: Some(g),
        after: Some(id),
    };
    let edits = [
        Edit::Add {
            items: vec![draft()],
            position,
            rule: AssignmentRule::HighestPlusOne,
        },
        Edit::Insert {
            items: vec![item(5)],
            position,
        },
        Edit::SetTakeId {
            item_id: id,
            take_id: 12,
        },
        Edit::SwapTakeIds { a: id, b: other },
        Edit::Duplicate { item_id: id },
        Edit::Paste {
            items: vec![item(5), item(6)],
            position,
        },
        Edit::Import {
            items: vec![item(7)],
            position: Position::end(None),
        },
        Edit::Renumber(Renumber {
            scope: RenumberScope::Group(g),
            start: 10,
            step: 5,
            grouping: GroupNumbering::Continuous,
        }),
        Edit::PutTakeIdKey {
            replace: Some("F1".into()),
            binding: TakeIdKey {
                key: "F2".into(),
                take_id: 3,
                action: KeyAction::CueAndTake,
            },
        },
        Edit::RemoveTakeIdKey { key: "F2".into() },
        Edit::RenameShow {
            name: "Show".into(),
        },
        Edit::Delete {
            item_ids: vec![id, other],
        },
        Edit::RenameItem {
            item_id: id,
            name: "Scorebug".into(),
        },
        Edit::Move {
            item_ids: vec![id],
            position,
        },
        Edit::SetTarget {
            item_id: id,
            target: Target {
                channel_id: "2".into(),
                layer: 3,
            },
        },
        Edit::SetData {
            item_id: id,
            data: json!({"a": 1}).as_object().unwrap().clone(),
        },
        Edit::PatchData {
            item_id: id,
            field: "a".into(),
            value: Some(json!(null)),
        },
        Edit::PatchData {
            item_id: id,
            field: "a".into(),
            value: None,
        },
        Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        },
        Edit::SetPinnedActions {
            item_id: id,
            actions: vec!["startClock".into()],
        },
        Edit::AddGroup {
            group: Group {
                id: g,
                name: "G".into(),
                collapsed: true,
            },
        },
        Edit::RenameGroup {
            group_id: g,
            name: "Group".into(),
        },
        Edit::DeleteGroup { group_id: g },
        Edit::CollapseGroup {
            group_id: g,
            collapsed: false,
        },
        Edit::MoveGroup {
            group_id: g,
            index: 2,
        },
        Edit::ResetData {
            item_id: id,
            data: json!({"a": 0, "fallback": null})
                .as_object()
                .unwrap()
                .clone(),
        },
    ];
    let mut ops = std::collections::BTreeSet::new();
    for edit in &edits {
        let json = round_trip(edit);
        assert_eq!(json["op"], op_name(edit), "{json}");
        ops.insert(op_name(edit));
    }
    assert_eq!(ops.len(), 25, "one of each variant");
    // Spot checks of the flat camelCase field shape.
    assert_eq!(
        serde_json::to_value(&edits[2]).unwrap(),
        json!({"op": "setTakeId", "itemId": id, "takeId": 12})
    );
    assert_eq!(
        serde_json::to_value(&edits[7]).unwrap(),
        json!({"op": "renumber", "scope": {"group": g}, "start": 10, "step": 5, "grouping": "continuous"})
    );
    assert_eq!(
        serde_json::to_value(&edits[22]).unwrap(),
        json!({"op": "deleteGroup", "groupId": g})
    );
    // `None` and `Some(Null)` stay distinct on the wire.
    assert_eq!(
        serde_json::to_value(&edits[16]).unwrap(),
        json!({"op": "patchData", "itemId": id, "field": "a", "value": null})
    );
    // A removal omits `value`; a present `null` is stored (ADR 0118 §3).
    let removed = serde_json::to_value(&edits[17]).unwrap();
    assert_eq!(
        removed,
        json!({"op": "patchData", "itemId": id, "field": "a"})
    );
    let parsed: Edit = serde_json::from_value(removed).unwrap();
    assert_eq!(parsed, edits[17]);
}

#[test]
fn renumber_types_round_trip() {
    let g = Uuid::now_v7();
    assert_eq!(round_trip(&RenumberScope::Show), json!("show"));
    assert_eq!(round_trip(&RenumberScope::Group(g)), json!({"group": g}));
    for (mode, name) in [
        (GroupNumbering::Continuous, "continuous"),
        (GroupNumbering::Tens, "tens"),
        (GroupNumbering::Hundreds, "hundreds"),
    ] {
        assert_eq!(round_trip(&mode), json!(name));
    }
    let json = round_trip(&Renumber {
        scope: RenumberScope::Show,
        start: 10,
        step: 1,
        grouping: GroupNumbering::Tens,
    });
    assert_eq!(
        json,
        json!({"scope": "show", "start": 10, "step": 1, "grouping": "tens"})
    );
    let json = round_trip(&RenumberPreview {
        assignments: vec![(g, 1, 10)],
        range: Some((10, 10)),
    });
    assert_eq!(
        json,
        json!({"assignments": [[g, 1, 10]], "range": [10, 10]})
    );
}

#[test]
fn change_and_validation_error_round_trip() {
    let a = Uuid::now_v7();
    let b = Uuid::now_v7();
    for kind in [
        ChangeKind::Edit,
        ChangeKind::Undo,
        ChangeKind::Redo,
        ChangeKind::StoredOnAir,
        ChangeKind::Noop,
    ] {
        round_trip(&kind);
    }
    assert_eq!(round_trip(&ChangeKind::StoredOnAir), json!("storedOnAir"));
    let json = round_trip(&Change {
        revision: 7,
        kind: ChangeKind::Undo,
        affected_items: vec![a],
        inserted_items: vec![a],
        removed_items: vec![b],
        order_changed: true,
        take_id_remap: vec![(10, 1)],
    });
    assert_eq!(
        json,
        json!({
            "revision": 7, "kind": "undo", "affectedItems": [a], "insertedItems": [a],
            "removedItems": [b], "orderChanged": true, "takeIdRemap": [[10, 1]]
        })
    );
    let json = round_trip(&ValidationError {
        path: "items[0].takeId".into(),
        message: "Duplicate Take ID.".into(),
    });
    assert_eq!(
        json,
        json!({"path": "items[0].takeId", "message": "Duplicate Take ID."})
    );
}

#[test]
fn show_errors_serialize_with_kind_and_ui_text() {
    let holder = Uuid::now_v7();
    let err = ShowError::TakeIdTaken {
        number: 10,
        holder_item_id: holder,
        holder_name: "Scorebug".into(),
        next_free: Some(16),
    };
    assert_eq!(
        serde_json::to_value(&err).unwrap(),
        json!({
            "kind": "takeIdTaken",
            "number": 10,
            "holderItemId": holder,
            "holderName": "Scorebug",
            "nextFree": 16,
            "message": "10 is already Scorebug.",
            "options": ["Use 16 (next free)", "Swap with Scorebug"]
        })
    );
    let id = Uuid::now_v7();
    for (err, expected) in [
        (
            ShowError::TakeIdsExhausted,
            json!({"kind": "takeIdsExhausted", "message": "No free Take ID from 1 to 9999.", "options": []}),
        ),
        (
            ShowError::ItemNotFound(id),
            json!({"kind": "itemNotFound", "itemId": id, "message": "Item not found.", "options": []}),
        ),
        (
            ShowError::GroupNotFound(id),
            json!({"kind": "groupNotFound", "groupId": id, "message": "Group not found.", "options": []}),
        ),
        (
            ShowError::InvalidPosition,
            json!({"kind": "invalidPosition", "message": "The insertion point is not in the destination group.", "options": []}),
        ),
        (
            ShowError::Invalid(vec![ValidationError {
                path: "items[1].takeId".into(),
                message: "Duplicate Take ID.".into(),
            }]),
            json!({"kind": "invalid", "errors": [{"path": "items[1].takeId", "message": "Duplicate Take ID."}], "message": "Show changes are invalid.", "options": []}),
        ),
        (
            ShowError::InvalidRenumber,
            json!({"kind": "invalidRenumber", "message": "Use a start and step from 1 to 9999; grouped numbering applies to the whole show.", "options": []}),
        ),
        (
            ShowError::KeyNotFound("F9".into()),
            json!({"kind": "keyNotFound", "key": "F9", "message": "Take ID key not found.", "options": []}),
        ),
    ] {
        assert_eq!(serde_json::to_value(&err).unwrap(), expected);
    }
}

#[test]
fn settings_new_item_take_id_is_the_show_assignment_rule_with_unchanged_bytes() {
    use noplayout_core::settings::Settings;
    let mut serialized = vec![];
    for (rule, wire) in [
        (AssignmentRule::NextFreeAfterAbove, "nextFreeAfterAbove"),
        (AssignmentRule::HighestPlusOne, "highestPlusOne"),
    ] {
        let mut settings = Settings::default();
        settings.ui.new_item_take_id = rule;
        let text = serde_json::to_string(&settings).unwrap();
        // The pre-F1 settings format: the same bare camelCase string in the same field.
        assert!(
            text.contains(&format!("\"newItemTakeId\":\"{wire}\"")),
            "{text}"
        );
        assert_eq!(text.matches(wire).count(), 1);
        assert_eq!(serde_json::to_string(&rule).unwrap(), format!("\"{wire}\""));
        let parsed: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed.ui.new_item_take_id, rule);
        assert_eq!(parsed, settings);
        serialized.push(text);
    }
    // The two documents differ only in that one value: byte-identical otherwise.
    assert_eq!(
        serialized[0].replace("nextFreeAfterAbove", "highestPlusOne"),
        serialized[1]
    );
    assert_eq!(
        Settings::default().ui.new_item_take_id,
        AssignmentRule::default()
    );
}
