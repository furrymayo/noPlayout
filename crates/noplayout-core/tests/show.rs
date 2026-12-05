use noplayout_core::show::*;
use serde_json::{Value, json};
use uuid::Uuid;

fn id() -> Uuid {
    Uuid::now_v7()
}

fn document() -> Value {
    json!({
        "schemaVersion": 1, "id": id(), "name": "Demo", "groups": [],
        "items": [{"id": id(), "takeId": 10, "name": "Scorebug", "groupId": null,
            "graphic": {"id": id(), "versionHash": "abc"}, "data": {"score": 2},
            "target": {"channelId": "1", "layer": 1}, "liveUpdate": true,
            "mappings": [{"future": [1, null, {"x": true}]}],
            "pinnedActions": ["startClock", "stopClock"]}],
        "dataSources": [{"future": {"n": 1.5, "s": "opaque"}}],
        "takeIdKeys": [{"key": "F1", "takeId": 47, "action": "cueAndTake"}],
        "onAir": {"future": [false, {"nested": "preserved"}]}
    })
}

#[test]
fn validation_collects_all_semantic_errors_and_load_refuses_them() {
    let mut show = Show::from_json(&document().to_string()).unwrap();
    let group = Group {
        id: id(),
        name: "First".into(),
        collapsed: false,
    };
    show.groups = vec![group.clone(), group.clone()];
    show.schema_version = 2;
    show.id = Uuid::nil();
    let mut other = show.items[0].clone();
    other.target = Target {
        channel_id: "5".into(),
        layer: 999,
    };
    other.group_id = Some(id());
    show.items.push(other);
    show.items[0].target.layer = 0;
    show.items[0].graphic.id = Uuid::nil();
    show.items[0].graphic.version_hash.clear();
    show.take_id_keys.push(show.take_id_keys[0].clone());
    show.take_id_keys[0].take_id = 0;
    let paths: Vec<_> = show.validate().into_iter().map(|e| e.path).collect();
    for path in [
        "schemaVersion",
        "id",
        "groups[1].id",
        "items[1].id",
        "items[1].takeId",
        "items[1].groupId",
        "items[0].target.layer",
        "items[1].target.layer",
        "items[1].target.channelId",
        "items[0].graphic.id",
        "items[0].graphic.versionHash",
        "takeIdKeys[0].takeId",
        "takeIdKeys[1].key",
    ] {
        assert!(paths.contains(&path.into()), "missing {path}: {paths:?}");
    }
    assert!(Show::from_json(&serde_json::to_string(&show).unwrap()).is_err());
    for n in [0, 10_000, u16::MAX] {
        let mut show = Show::from_json(&document().to_string()).unwrap();
        show.items[0].take_id = n;
        assert!(show.validate().iter().any(|e| e.path == "items[0].takeId"));
    }
}

#[test]
fn unknown_fields_are_rejected_with_their_exact_nested_paths() {
    for (pointer, path) in [
        ("/surprise", "surprise"),
        ("/items/0/surprise", "items[0].surprise"),
        ("/items/0/graphic/surprise", "items[0].graphic.surprise"),
        ("/items/0/target/surprise", "items[0].target.surprise"),
        ("/takeIdKeys/0/surprise", "takeIdKeys[0].surprise"),
    ] {
        let mut value = document();
        let (parent, key) = pointer.rsplit_once('/').unwrap();
        value
            .pointer_mut(parent)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert(key.into(), json!(true));
        let errors = Show::from_json(&value.to_string()).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.path == path && e.message.contains("Unknown field")),
            "{errors:?}"
        );
    }
    for (pointer, value) in [
        ("/items/0/data", json!([])),
        ("/onAir", json!([])),
        ("/items/0/takeId", json!(1.5)),
        ("/items/0/takeId", json!(-1)),
    ] {
        let mut v = document();
        *v.pointer_mut(pointer).unwrap() = value;
        assert!(Show::from_json(&v.to_string()).is_err());
    }
}

#[test]
fn malformed_typed_fields_report_the_field_not_the_document_root() {
    for (pointer, value, path) in [
        ("/items/0/id", json!("not-a-uuid"), "items[0].id"),
        ("/items/0/groupId", json!("not-a-uuid"), "items[0].groupId"),
        (
            "/items/0/graphic/id",
            json!("not-a-uuid"),
            "items[0].graphic.id",
        ),
        ("/items/0/takeId", json!(65536), "items[0].takeId"),
        (
            "/items/0/target/layer",
            json!(4294967296_u64),
            "items[0].target.layer",
        ),
        (
            "/takeIdKeys/0/action",
            json!("take"),
            "takeIdKeys[0].action",
        ),
        (
            "/items/0/pinnedActions",
            json!([7]),
            "items[0].pinnedActions[0]",
        ),
    ] {
        let mut v = document();
        *v.pointer_mut(pointer).unwrap() = value;
        let errors = Show::from_json(&v.to_string()).unwrap_err();
        assert!(
            errors.iter().any(|e| e.path == path),
            "missing {path}: {errors:?}"
        );
    }
}

#[test]
fn groups_are_contiguous_in_group_order_then_ungrouped_tail() {
    let mut show = Show::from_json(&document().to_string()).unwrap();
    let a = Group {
        id: id(),
        name: "A".into(),
        collapsed: false,
    };
    let b = Group {
        id: id(),
        name: "B".into(),
        collapsed: false,
    };
    show.groups = vec![a.clone(), b.clone()];
    let mut second = show.items[0].clone();
    second.id = id();
    second.take_id = 11;
    show.items.push(second);
    show.items[0].group_id = Some(b.id);
    show.items[1].group_id = Some(a.id);
    assert!(show.validate().iter().any(|e| e.path == "items[1].groupId"));
    show.items[0].group_id = None;
    assert!(show.validate().iter().any(|e| e.path == "items[1].groupId"));
}

#[test]
fn document_round_trip_preserves_opaque_values_and_missing_key_targets() {
    let value = document();
    let show = Show::from_json(&value.to_string()).unwrap();
    assert!(show.validate().is_empty());
    assert_eq!(serde_json::to_value(&show).unwrap(), value);
    assert_eq!(Show::new("Empty").schema_version, 1);
}
