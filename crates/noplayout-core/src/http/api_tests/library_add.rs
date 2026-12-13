//! The server half of the library picker's Add: full JSON defaults, not just scalar fields.

use super::rig::HttpRig;
use serde_json::{Value, json};

const GRAPHICS: [&str; 6] = [
    "bball-scorebug",
    "bball-lower-third",
    "bball-matchup",
    "bball-ticker",
    "bball-stat-card",
    "bball-sponsor-bug",
];

#[tokio::test(flavor = "multi_thread")]
async fn all_six_basketball_graphics_add_full_defaults_and_cue() {
    let h = HttpRig::with_library_graphics(&GRAPHICS).await;
    let library = h.get("/api/v1/library").await;
    assert_eq!(library.status, 200, "{library:?}");
    let entries = library.body["graphics"].as_array().unwrap();
    assert_eq!(entries.len(), GRAPHICS.len());
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/basketball-ograf-package");

    for (index, graphic) in GRAPHICS.iter().enumerate() {
        let manifest: Value = serde_json::from_slice(
            &std::fs::read(fixtures.join(graphic).join(format!("{graphic}.ograf.json"))).unwrap(),
        )
        .unwrap();
        let entry = entries
            .iter()
            .find(|g| g["manifestId"] == manifest["id"])
            .unwrap_or_else(|| panic!("missing library entry for {graphic}: {library:?}"));
        let defaults: serde_json::Map<String, Value> = manifest["schema"]["properties"]
            .as_object()
            .unwrap()
            .iter()
            .filter_map(|(key, property)| property.get("default").map(|d| (key.clone(), d.clone())))
            .collect();
        let data = Value::Object(defaults);
        let draft = json!({
            "name": manifest["name"],
            "graphic": {"id": entry["id"], "versionHash": entry["current"]},
            "data": data,
            "target": {"channelId": "1", "layer": index + 1},
            "liveUpdate": true, "mappings": [], "pinnedActions": [],
        });
        let added = h
            .post(
                "/api/v1/rundown/edits",
                Some(json!({"op": "add", "items": [draft],
                    "position": {"groupId": null, "after": null}, "rule": "nextFreeAfterAbove"})),
            )
            .await;
        assert_eq!(added.status, 200, "{graphic} add: {added:?}");
        let inserted = added.body["insertedItems"].as_array().unwrap();
        assert_eq!(inserted.len(), 1, "{graphic}: {added:?}");
        let id = inserted[0].as_str().unwrap();
        let doc = h.get("/api/v1/rundown").await;
        assert_eq!(doc.status, 200, "{graphic}: {doc:?}");
        let items = doc.body["items"].as_array().unwrap();
        assert_eq!(items.len(), index + 1, "{graphic}: {doc:?}");
        let item = items.iter().find(|item| item["id"] == id).unwrap();
        assert_eq!(item["data"], data, "{graphic}: full defaults stored");
        assert_eq!(item["graphic"]["id"], entry["id"]);
        let cued = h
            .post(&format!("/api/v1/rundown/items/{id}/cue"), None)
            .await;
        assert_eq!(cued.status, 200, "{graphic} cue: {cued:?}");
        assert_eq!(cued.body["itemId"], id, "{graphic}: {cued:?}");
        assert_eq!(cued.body["preloaded"], true, "{graphic}: {cued:?}");
    }
}
