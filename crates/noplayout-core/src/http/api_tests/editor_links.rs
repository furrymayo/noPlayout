//! `POST /api/v1/editor/documents/{id}/link-impact` over the real router: a Designed document
//! in the editor store, published through the library, placed in the rundown and linked over
//! the real link routes; the draft comes in as the request body (UI.md §3.6, ADR 0157).
use super::rig::*;
use crate::editor::EditorHandle;
use crate::editor::links::tests::{field_mut, saved, with_fields};
use crate::editor::package::{Sources, build, publish};
use crate::editor::runtime::RuntimeArtifact;
use crate::editor::testing::{PLAYABLE_RUNTIME, example_asset, solid_png, temp_dir};
use serde_json::{Value, json};
use std::sync::Arc;

/// The rig with the saved document in the editor store and published to the library; one
/// rundown item uses it with `homeScore` → Number and `period` → Text (match-choice) links.
async fn designed_in_rundown() -> (HttpRig, String, Value) {
    let document = saved();
    let editor = EditorHandle::open(temp_dir("editor"), Arc::new(crate::settings::fs::RealFs))
        .await
        .unwrap();
    editor.create(document.clone()).await.unwrap();
    let h = HttpRig::with_library_graphics_and_editor(&[], Some(editor)).await;
    let runtime = RuntimeArtifact::from_code(PLAYABLE_RUNTIME);
    let thumbnail = solid_png(1920, 1080, [10, 20, 30]);
    let asset = |_: &str| Some(example_asset());
    let font = |_: &str| None;
    let built = build(&Sources {
        document: &document,
        revision: 1,
        runtime: &runtime,
        thumbnail_png: &thumbnail,
        asset: &asset,
        font: &font,
        allow_font_fallback: true,
    })
    .unwrap();
    let library = h.state.library.clone().unwrap();
    publish(&built, &temp_dir("staging"), &library).unwrap();
    let entry = h.get("/api/v1/library").await.body["graphics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["manifestId"] == document.id)
        .unwrap()
        .clone();
    let draft = json!({
        "name": "Scorebug", "graphic": {"id": entry["id"], "versionHash": entry["current"]},
        "data": {}, "target": {"channelId": "1", "layer": 1},
        "liveUpdate": true, "mappings": [], "pinnedActions": [],
    });
    let added = h
        .post(
            "/api/v1/rundown/edits",
            Some(json!({"op": "add", "items": [draft],
                "position": {"groupId": null, "after": null}, "rule": "nextFreeAfterAbove"})),
        )
        .await;
    assert_eq!(added.status, 200, "{added:?}");
    let item = added.body["insertedItems"][0].as_str().unwrap().to_owned();
    let score = h
        .post(
            "/api/v1/variables",
            Some(json!({"name": "Home score", "type": "number", "start": 0})),
        )
        .await;
    assert_eq!(score.status, 201, "{score:?}");
    let period = h
        .post(
            "/api/v1/variables",
            Some(json!({"name": "Period", "type": "text", "start": "1ST", "quickValues": ["1ST", "2ND"]})),
        )
        .await;
    assert_eq!(period.status, 201, "{period:?}");
    for (key, body) in [
        ("homeScore", json!({"variableId": score.body["id"]})),
        (
            "period",
            json!({"variableId": period.body["id"], "format": "match-choice"}),
        ),
    ] {
        let linked = h
            .req(
                "PUT",
                &format!("/api/v1/rundown/items/{item}/links/{key}"),
                Some(body),
            )
            .await;
        assert_eq!(linked.status, 200, "{key}: {linked:?}");
    }
    (
        h,
        item,
        json!({"score": score.body["id"], "period": period.body["id"]}),
    )
}
fn route(id: &str) -> String {
    format!("/api/v1/editor/documents/{id}/link-impact")
}

#[tokio::test(flavor = "multi_thread")]
async fn link_impact_lists_the_open_shows_links_and_codes_the_breaks_the_draft_would_cause() {
    let (h, item, variables) = designed_in_rundown().await;
    let id = saved().id.clone();
    // The unchanged document: two uses, nothing breaks.
    let same = h.post(&route(&id), Some(json!({"draft": saved()}))).await;
    assert_eq!(same.status, 200, "{same:?}");
    assert!(same.body["showId"].is_string());
    assert_eq!(same.body["breaks"], json!([]));
    let uses = same.body["uses"].as_array().unwrap();
    assert_eq!(uses.len(), 2, "{uses:?}");
    let score = uses.iter().find(|u| u["fieldId"] == "homeScore").unwrap();
    assert_eq!(score["itemId"], item);
    assert_eq!(score["itemName"], "Scorebug");
    assert_eq!(score["takeId"], 1);
    assert_eq!(score["fieldLabel"], "Home score");
    assert_eq!(score["variableId"], variables["score"]);
    assert_eq!(score["variableName"], "Home score");
    assert_eq!(score["variableType"], "number");
    assert_eq!(score["format"], "identity");
    assert_eq!(score["resolves"], true);
    // Rename the field id and drop the period's current choice: two breaks, two codes.
    let draft = with_fields(|fields| {
        field_mut(fields, "homeScore")["id"] = json!("home_score");
        field_mut(fields, "period")["choices"] = json!([{"value": "2ND", "label": "2nd"}]);
        field_mut(fields, "period")["default"] = json!("2ND");
    });
    let changed = h.post(&route(&id), Some(json!({"draft": draft}))).await;
    assert_eq!(changed.status, 200, "{changed:?}");
    assert_eq!(changed.body["uses"].as_array().unwrap().len(), 2);
    let breaks = changed.body["breaks"].as_array().unwrap();
    assert_eq!(breaks.len(), 2, "{breaks:?}");
    let by_key = |key: &str| breaks.iter().find(|b| b["fieldId"] == key).unwrap();
    assert_eq!(by_key("homeScore")["control"], "id");
    assert_eq!(by_key("homeScore")["detail"], "home_score");
    assert_eq!(by_key("homeScore")["fieldKind"], Value::Null);
    assert_eq!(by_key("period")["control"], "choices");
    assert_eq!(by_key("period")["detail"], "1ST");
    assert_eq!(by_key("period")["fieldKind"], "choice");
    assert_eq!(by_key("period")["variableName"], "Period");
    // No sentences anywhere: every string is an id, a name, a code or a machine detail.
    for b in breaks {
        for (k, v) in b.as_object().unwrap() {
            if let Some(s) = v.as_str() {
                assert!(!s.ends_with('.'), "{k} looks like wording: {s:?}");
            }
        }
    }
    // Unlinking is reflected immediately (read-only over the live show).
    let unlinked = h
        .req(
            "DELETE",
            &format!("/api/v1/rundown/items/{item}/links/homeScore"),
            None,
        )
        .await;
    assert_eq!(unlinked.status, 200);
    let after = h.post(&route(&id), Some(json!({"draft": draft}))).await;
    assert_eq!(after.body["uses"].as_array().unwrap().len(), 1);
    assert_eq!(after.body["breaks"].as_array().unwrap().len(), 1);
    assert_eq!(after.body["breaks"][0]["fieldId"], "period");
}

#[tokio::test(flavor = "multi_thread")]
async fn link_impact_refuses_unknown_documents_and_invalid_drafts_as_problems() {
    let (h, _, _) = designed_in_rundown().await;
    let id = saved().id.clone();
    let missing = h
        .post(&route("no-such-document"), Some(json!({"draft": saved()})))
        .await;
    assert_eq!(missing.status, 404, "{missing:?}");
    assert!(missing.is_problem());
    let not_a_request = h.post(&route(&id), Some(json!({}))).await;
    assert_eq!(not_a_request.status, 422, "{not_a_request:?}");
    assert!(not_a_request.is_problem());
    let mut invalid: Value = serde_json::to_value(saved()).unwrap();
    invalid["fields"][0]["id"] = json!("");
    let invalid = h.post(&route(&id), Some(json!({"draft": invalid}))).await;
    assert_eq!(invalid.status, 422, "{invalid:?}");
    assert!(invalid.is_problem());
    // Extra top-level keys are a contract violation, like every editor body.
    let extra = h
        .post(
            &route(&id),
            Some(json!({"draft": saved(), "wording": "no"})),
        )
        .await;
    assert_eq!(extra.status, 422, "{extra:?}");
}

/// Recorded link-impact bodies for U2 (franky, round 4 item 4): the real route on the API rig
/// for every shape the fields panel must render, written as JSON under
/// `web/ui/edit/fields/__fixtures__/link-impact/` and compared on every run. Only identity
/// values (uuids) are normalised, in order of first appearance, so a fixture is stable across
/// runs and still passes `decodeLinkImpact`'s uuid checks. `NOPLAYOUT_WRITE_LINK_IMPACT=1 cargo
/// test -p noplayout-core link_impact_fixtures` regenerates.
#[tokio::test(flavor = "multi_thread")]
async fn link_impact_fixtures_for_the_fields_panel_match_the_real_route() {
    fn normalize(value: &mut Value, ids: &mut std::collections::BTreeMap<String, String>) {
        match value {
            Value::String(s) if uuid::Uuid::parse_str(s).is_ok() => {
                let next = format!("00000000-0000-7000-8000-{:012x}", ids.len() + 1);
                *s = ids.entry(s.clone()).or_insert(next).clone();
            }
            Value::Array(a) => a.iter_mut().for_each(|v| normalize(v, ids)),
            Value::Object(o) => o.values_mut().for_each(|v| normalize(v, ids)),
            _ => {}
        }
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/ui/edit/fields/__fixtures__/link-impact");
    let write = std::env::var_os("NOPLAYOUT_WRITE_LINK_IMPACT").is_some();
    if write {
        std::fs::create_dir_all(&dir).unwrap();
    }
    let mut stale = Vec::new();
    let mut record = |name: &str, path: &str, request: Value, reply: &Reply| {
        let mut ids = std::collections::BTreeMap::new();
        let mut fixture = json!({
            "case": name,
            "request": {"method": "POST", "path": path, "body": request},
            "response": {"status": reply.status, "body": reply.body},
        });
        normalize(&mut fixture, &mut ids);
        let text = format!("{}\n", serde_json::to_string_pretty(&fixture).unwrap());
        let file = dir.join(format!("{name}.json"));
        if write {
            std::fs::write(&file, &text).unwrap();
        } else if std::fs::read_to_string(&file).unwrap_or_default() != text {
            stale.push(name.to_owned());
        }
    };
    let id = saved().id.clone();

    // No playout service yet: no show is open, nothing can link the graphic.
    {
        let editor = EditorHandle::open(temp_dir("editor"), Arc::new(crate::settings::fs::RealFs))
            .await
            .unwrap();
        editor.create(saved()).await.unwrap();
        let h = HttpRig::with_library_graphics_editor_and_playout(&[], Some(editor), false).await;
        let request = json!({"draft": saved()});
        let reply = h.post(&route(&id), Some(request.clone())).await;
        assert_eq!(reply.status, 200, "{reply:?}");
        assert_eq!(reply.body["showId"], Value::Null);
        record("no-show-open", &route(&id), request, &reply);
    }

    let (h, _item, _variables) = designed_in_rundown().await;
    let cases: Vec<(&str, Value)> = vec![
        ("linked-resolving", serde_json::to_value(saved()).unwrap()),
        (
            "break-id",
            serde_json::to_value(with_fields(|fields| {
                field_mut(fields, "homeScore")["id"] = json!("home_score");
            }))
            .unwrap(),
        ),
        (
            "break-kind",
            serde_json::to_value(with_fields(|fields| {
                *field_mut(fields, "homeScore") = json!({"kind": "text", "id": "homeScore",
                    "label": "Home score", "required": true, "default": "0", "multiline": false});
            }))
            .unwrap(),
        ),
        (
            "break-choices",
            serde_json::to_value(with_fields(|fields| {
                field_mut(fields, "period")["choices"] = json!([{"value": "2ND", "label": "2nd"}]);
                field_mut(fields, "period")["default"] = json!("2ND");
            }))
            .unwrap(),
        ),
        (
            "break-deleted",
            serde_json::to_value(with_fields(|fields| {
                fields.retain(|f| f["id"] != "homeScore");
            }))
            .unwrap(),
        ),
    ];
    for (name, draft) in cases {
        let request = json!({"draft": draft});
        let reply = h.post(&route(&id), Some(request.clone())).await;
        assert_eq!(reply.status, 200, "{name}: {reply:?}");
        let breaks = reply.body["breaks"].as_array().unwrap();
        match name {
            "linked-resolving" => assert!(breaks.is_empty(), "{breaks:?}"),
            other => {
                let code = other.strip_prefix("break-").unwrap();
                assert_eq!(breaks.len(), 1, "{name}: {breaks:?}");
                assert_eq!(breaks[0]["control"], code, "{name}: {breaks:?}");
            }
        }
        record(name, &route(&id), request, &reply);
    }
    let request = json!({"draft": saved()});
    let missing = h
        .post(&route("no-such-document"), Some(request.clone()))
        .await;
    assert_eq!(missing.status, 404);
    record("not-found", &route("no-such-document"), request, &missing);
    let invalid = h.post(&route(&id), Some(json!({}))).await;
    assert_eq!(invalid.status, 422);
    record("invalid-request", &route(&id), json!({}), &invalid);

    assert!(
        stale.is_empty(),
        "link-impact fixtures stale or missing: {stale:?}; NOPLAYOUT_WRITE_LINK_IMPACT=1 cargo test -p noplayout-core link_impact_fixtures"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn link_impact_without_a_library_graphic_reports_no_uses() {
    let editor = EditorHandle::open(temp_dir("editor"), Arc::new(crate::settings::fs::RealFs))
        .await
        .unwrap();
    editor.create(saved()).await.unwrap();
    let h = HttpRig::with_library_graphics_and_editor(&[], Some(editor)).await;
    let reply = h
        .post(&route(&saved().id), Some(json!({"draft": saved()})))
        .await;
    assert_eq!(reply.status, 200, "{reply:?}");
    assert!(reply.body["showId"].is_string());
    assert_eq!(reply.body["uses"], json!([]));
    assert_eq!(reply.body["breaks"], json!([]));
}
