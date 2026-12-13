use noplayout_core::show::*;
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

#[test]
fn duplicate_paste_import_keep_hidden_actions_and_only_destination_bindings() {
    let mut show = Show::from_json(include_str!(
        "../../../fixtures/test-shows/basketball.show.json"
    ))
    .unwrap();
    let variable: noplayout_datasource::Variable = serde_json::from_value(json!({
        "id":"019b0000-0000-7000-8000-000000000101", "name":"Score", "subLabel":null, "remoteName":"score", "inPlayout":true,
        "type":"number", "start":0, "value":0, "min":null, "max":null, "steps":[-1,1]
    })).unwrap();
    show.variables.push(variable.clone());
    let item = Arc::make_mut(&mut show.items[2]);
    item.links.insert(
        "homeScore".into(),
        ItemLink {
            variable_id: variable.id,
            format: noplayout_datasource::LinkFormat::Identity,
        },
    );
    item.hidden_actions = vec!["addPoints".into(), "startClock".into()];
    let original = item.clone();
    let mut model = Rundown::new(show).unwrap();
    let dup = model
        .apply(Edit::Duplicate {
            item_id: original.id,
        })
        .unwrap()
        .inserted_items[0];
    let copied = model.document().items.iter().find(|i| i.id == dup).unwrap();
    assert_eq!(copied.links, original.links);
    assert_eq!(copied.hidden_actions, original.hidden_actions);
    for import in [false, true] {
        let mut incoming = original.clone();
        incoming.links.insert(
            "awayScore".into(),
            ItemLink {
                variable_id: Uuid::now_v7(),
                format: noplayout_datasource::LinkFormat::Identity,
            },
        );
        incoming.data.insert("awayScore".into(), json!(23));
        let edit = if import {
            Edit::Import {
                items: vec![incoming],
                position: Position::end(None),
            }
        } else {
            Edit::Paste {
                items: vec![incoming],
                position: Position::end(None),
            }
        };
        let id = model.apply(edit).unwrap().inserted_items[0];
        let copied = model.document().items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(copied.links, original.links);
        assert_eq!(copied.hidden_actions, original.hidden_actions);
        assert_eq!(copied.data["awayScore"], 23);
        assert!(model.document().validate().is_empty());
    }
}
