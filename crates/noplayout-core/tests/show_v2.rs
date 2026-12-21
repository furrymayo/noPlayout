use noplayout_core::show::*;
use noplayout_datasource::{LinkFormat, VariableStore};
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;
const M4: &str = include_str!("../../../fixtures/test-shows/basketball.show.json");
#[test]
fn real_m4_migrates_to_v3_preserving_every_old_field() {
    let original: serde_json::Value = serde_json::from_str(M4).unwrap();
    assert_eq!(original["schemaVersion"], 1);
    let show = Show::from_json(M4).unwrap();
    assert_eq!(show.schema_version, 3);
    assert!(show.variables.is_empty());
    assert!(show.media_pins.is_empty());
    assert!(
        show.items
            .iter()
            .all(|i| i.links.is_empty() && i.hidden_actions.is_empty())
    );
    let mut upgraded = serde_json::to_value(&show).unwrap();
    upgraded["schemaVersion"] = json!(1);
    upgraded.as_object_mut().unwrap().remove("variables");
    upgraded.as_object_mut().unwrap().remove("mediaPins");
    for item in upgraded["items"].as_array_mut().unwrap() {
        item.as_object_mut().unwrap().remove("links");
        item.as_object_mut().unwrap().remove("hiddenActions");
    }
    assert_eq!(original, upgraded);
}
fn v2() -> Show {
    let mut show = Show::from_json(M4).unwrap();
    let mut store = VariableStore::default();
    let mut leader = None;
    for (i, draft) in [
        json!({"name":"Score","type":"number","start":0,"value":44}),
        json!({"name":"Period","type":"text","start":"1ST","quickValues":["2ND"]}),
        json!({"name":"Visible","type":"yesNo","start":true}),
        json!({"name":"Game","type":"clock","direction":"down","resetValuesMs":[1200000]}),
    ]
    .into_iter()
    .enumerate()
    {
        let id = Uuid::now_v7();
        store
            .create(serde_json::from_value(draft).unwrap(), id, 100, 1000)
            .unwrap();
        if i == 3 {
            leader = Some(id);
        }
    }
    store.create(serde_json::from_value(json!({"name":"Shot","type":"clock","direction":"down","resetValuesMs":[30000,20000],"follows":leader})).unwrap(),Uuid::now_v7(),100,1000).unwrap();
    store.start("game", 100, 1000).unwrap();
    show.variables = store.to_persisted();
    let item = Arc::make_mut(&mut show.items[0]);
    item.links.insert(
        "score".into(),
        ItemLink {
            variable_id: show.variables[0].id,
            format: LinkFormat::Identity,
        },
    );
    item.hidden_actions = vec!["addPoints".into()];
    show
}
#[test]
fn v3_round_trip_v1_refuses_v3_and_v4_refused() {
    let show = v2();
    let saved = serde_json::to_string(&show).unwrap();
    assert_eq!(Show::from_json(&saved).unwrap(), show);
    let value: serde_json::Value = serde_json::from_str(&saved).unwrap();
    // main at 0b9e8a2: schemaVersion != 1 is always refused, never downgraded.
    let v1_refuses = |v: &serde_json::Value| v["schemaVersion"].as_u64() != Some(1);
    assert!(v1_refuses(&value));
    let mut newer = value;
    newer["schemaVersion"] = json!(4);
    assert_eq!(
        Show::from_json(&newer.to_string()).unwrap_err(),
        vec![ValidationError {
            path: "schemaVersion".into(),
            message: "This show was saved by a newer noPlayout. Update noPlayout to open it."
                .into()
        }]
    );
    for version in [json!(0), json!(null)] {
        newer["schemaVersion"] = version;
        assert!(Show::from_json(&newer.to_string()).is_err());
    }
}
#[test]
fn required_keys_and_structure_only_link_checks() {
    let value = serde_json::to_value(v2()).unwrap();
    {
        let key = "variables";
        let mut v = value.clone();
        v.as_object_mut().unwrap().remove(key);
        assert!(
            Show::from_json(&v.to_string())
                .unwrap_err()
                .iter()
                .any(|e| e.path == key)
        );
    }
    for key in ["links", "hiddenActions"] {
        let mut v = value.clone();
        v["items"][0].as_object_mut().unwrap().remove(key);
        assert!(
            Show::from_json(&v.to_string())
                .unwrap_err()
                .iter()
                .any(|e| e.path == format!("items[0].{key}"))
        );
    }
    let mut v = value.clone();
    v["items"][0]["links"]["score"]["variableId"] = json!(Uuid::now_v7());
    assert!(
        Show::from_json(&v.to_string())
            .unwrap_err()
            .iter()
            .any(|e| e.message == "Linked variable not found.")
    );
    v = value.clone();
    v["variables"][3]["name"] = json!("");
    assert!(
        Show::from_json(&v.to_string())
            .unwrap_err()
            .iter()
            .any(|e| e.path == "variables[3].name")
    );
    v = value.clone();
    v["items"][0]["links"]["score"]["format"] = json!("unknown");
    assert!(Show::from_json(&v.to_string()).is_err());
    v = value;
    v["items"][0]["hiddenActions"] = json!(["x", "x"]);
    assert!(Show::from_json(&v.to_string()).is_err());
}
#[test]
fn variables_stay_outside_revision_and_undo() {
    let mut show = v2();
    let vars = show.variables.clone();
    let mut r = Rundown::new(show.clone()).unwrap();
    r.apply(Edit::RenameShow { name: "New".into() }).unwrap();
    let rev = r.revision();
    if let noplayout_datasource::VariableData::Number { value, .. } = &mut show.variables[0].data {
        *value = 46;
    }
    assert!(r.store_variables(show.variables.clone()).unwrap());
    assert_eq!(r.revision(), rev);
    assert_eq!(r.history_depths(), (1, 0));
    r.undo().unwrap();
    assert_eq!(r.document().variables, show.variables);
    assert_ne!(r.document().variables, vars);
    r.redo().unwrap();
    assert_eq!(r.document().variables, show.variables);
}
