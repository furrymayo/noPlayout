//! Actual linked-field HTTP routes; real actor, sockets, shipped preset and manifest.
use super::rig::*;
use crate::playout::tests::links as playout_links;
use crate::playout::tests::links::preset;
use crate::playout::tests::rig::{MapGraphics, Rig, RigOptions, hash};
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

pub(super) async fn basketball() -> (HttpRig, Uuid) {
    let (rig, id) = preset::start(None, true).await;
    (HttpRig::serve_rig(rig).await, id)
}
fn problem(reply: &Reply, status: u16, title: &str) {
    assert_eq!(reply.status, status, "{reply:?}");
    assert!(reply.is_problem());
    assert_eq!(reply.title(), title);
}
pub(super) async fn non_scalar() -> (HttpRig, Uuid, Value) {
    let graphics = Arc::new(MapGraphics::default());
    graphics.add(
        &hash('e'),
        json!({"id":"validation", "schema":{"properties":{
            "array":{"type":"array"}, "object":{"type":"object"}, "missing":{},
            "literal/%":{"type":"integer"}
        }}}),
    );
    let rig = Rig::start(RigOptions {
        graphics: Some(graphics),
        ..RigOptions::default()
    })
    .await;
    let id = rig.add("Validation", &hash('e'), "1", 1, json!({})).await;
    let h = HttpRig::serve_rig(rig).await;
    let v = h
        .post(
            "/api/v1/variables",
            Some(json!({"name":"Score","type":"number","start":0})),
        )
        .await;
    (h, id, v.body["id"].clone())
}

#[tokio::test(flavor = "multi_thread")]
async fn reset_data_is_accepted_without_writing_variables_and_matches_set_data_body_refusals() {
    let (h, id) = basketball().await;
    h.rig.handle.variable_add("home-score", 44).await.unwrap();
    h.rig.handle.variable_add("away-score", 38).await.unwrap();
    let before = h.rig.handle.document().await.unwrap();
    let reset = h
        .post(
            "/api/v1/rundown/edits",
            Some(json!({
                "op": "resetData", "itemId": id, "data": preset::scorebug_defaults()
            })),
        )
        .await;
    assert_eq!(reset.status, 200, "{reset:?}");
    assert_eq!(reset.body["kind"], "edit");
    let after = h.rig.handle.document().await.unwrap();
    assert_eq!(after.variables, before.variables);
    let item = after.items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(item.data, preset::scorebug_defaults());
    assert_eq!(
        item.links,
        before.items.iter().find(|i| i.id == id).unwrap().links
    );
    for data in [json!([]), json!(null), json!("not an object")] {
        let mut replies = vec![];
        for op in ["setData", "resetData"] {
            let reply = h
                .post(
                    "/api/v1/rundown/edits",
                    Some(json!({"op": op, "itemId": id, "data": data})),
                )
                .await;
            assert_eq!(reply.status, 422, "{reply:?}");
            assert!(reply.is_problem());
            replies.push(reply.body);
        }
        assert_eq!(replies[0], replies[1]);
    }
    assert_eq!(h.rig.handle.document().await.unwrap(), after);
}

#[tokio::test(flavor = "multi_thread")]
async fn link_unlink_relink_and_delete_return_changes_and_keep_the_resolved_value() {
    let (h, id) = basketball().await;
    let base = format!("/api/v1/rundown/items/{id}");
    let vars = h.get("/api/v1/variables").await.body;
    let score = vars["variables"][2]["id"].clone();
    assert_eq!(
        h.post("/api/v1/variables/home-score/add", Some(json!({"by":2})))
            .await
            .status,
        200
    );
    let unlinked = h
        .req("DELETE", &format!("{base}/links/homeScore"), None)
        .await;
    assert_eq!(unlinked.status, 200);
    assert_eq!(unlinked.body["kind"], "edit");
    let revision = unlinked.body["revision"].clone();
    let noop = h
        .req("DELETE", &format!("{base}/links/homeScore"), None)
        .await;
    assert_eq!(noop.status, 200);
    assert_eq!(noop.body["kind"], "noop");
    assert_eq!(noop.body["revision"], revision);
    assert_eq!(
        h.rig.handle.document().await.unwrap().items[2].data["homeScore"],
        2
    );
    let linked = h
        .req(
            "PUT",
            &format!("{base}/links/homeScore"),
            Some(json!({"variableId":score})),
        )
        .await;
    assert_eq!(linked.status, 200, "{linked:?}");
    assert_eq!(linked.body["kind"], "edit");
    assert_eq!(
        h.req(
            "PUT",
            &format!("{base}/links/gameClock"),
            Some(json!({"variableId":vars["variables"][0]["id"],"format":"mss"}))
        )
        .await
        .status,
        200
    );
    let deleted = h.req("DELETE", "/api/v1/variables/home-score", None).await;
    assert_eq!(deleted.status, 200);
    assert_eq!(
        deleted.body,
        json!({"id":score,"unlinked":[{"itemId":id,"fieldKey":"homeScore"}]})
    );
    let doc = h.rig.handle.document().await.unwrap();
    assert_eq!(doc.items[2].data["homeScore"], 2);
    assert!(!doc.items[2].links.contains_key("homeScore"));
}

#[tokio::test(flavor = "multi_thread")]
async fn link_checks_are_ordered_and_every_refusal_has_plain_wording() {
    let (h, id) = basketball().await;
    let vars = h.get("/api/v1/variables").await.body;
    let clock = vars["variables"][0]["id"].clone();
    let base = format!("/api/v1/rundown/items/{id}");
    let before = h.rig.handle.document().await.unwrap();
    for (key, body, title) in [
        (
            "gone",
            json!({"variableId":Uuid::nil()}),
            "This graphic has no field “gone”.",
        ),
        (
            "gameClock",
            json!({"variableId":Uuid::nil()}),
            "That variable isn't in this show.",
        ),
        (
            "clockRunning",
            json!({"variableId":clock}),
            "A clock can't feed a Yes/No field.",
        ),
        (
            "gameClock",
            json!({"variableId":clock,"format":"ordinal"}),
            "That format doesn't fit this field.",
        ),
    ] {
        problem(
            &h.req("PUT", &format!("{base}/links/{key}"), Some(body))
                .await,
            422,
            title,
        );
    }
    problem(
        &h.req(
            "PUT",
            &format!("{base}/hidden-actions"),
            Some(json!({"actionIds":["gone"]})),
        )
        .await,
        422,
        "This graphic has no action called gone.",
    );
    assert_eq!(h.rig.handle.document().await.unwrap(), before);
    for (method, suffix, body) in [
        ("PUT", "links/gameClock", Some(json!({"variableId":clock}))),
        ("DELETE", "links/gameClock", None),
        ("PUT", "hidden-actions", Some(json!({"actionIds":[]}))),
    ] {
        let r = h
            .req(
                method,
                &format!("/api/v1/rundown/items/{}/{suffix}", Uuid::nil()),
                body,
            )
            .await;
        assert_eq!(r.status, 404, "{r:?}");
        assert!(r.is_problem());
    }
    let missing = h.rig.add("Missing", &hash('f'), "1", 1, json!({})).await;
    problem(
        &h.req(
            "PUT",
            &format!("/api/v1/rundown/items/{missing}/links/gameClock"),
            Some(json!({"variableId":clock})),
        )
        .await,
        404,
        "This graphic is no longer in the library.",
    );
    let (h, item, variable) = non_scalar().await;
    for key in ["array", "object", "missing"] {
        problem(
            &h.req(
                "PUT",
                &format!("/api/v1/rundown/items/{item}/links/{key}"),
                Some(json!({"variableId":variable})),
            )
            .await,
            422,
            "Lists and groups can't be linked yet.",
        );
    }
    assert_eq!(
        h.req(
            "PUT",
            &format!("/api/v1/rundown/items/{item}/links/literal%2F%25"),
            Some(json!({"variableId":variable}))
        )
        .await
        .status,
        200
    );
    assert!(
        h.rig.handle.document().await.unwrap().items[0]
            .links
            .contains_key("literal/%")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn internal_link_edits_are_not_a_generic_http_validation_bypass() {
    let (h, id) = basketball().await;
    let before = h.rig.handle.document().await.unwrap();
    for edit in [
        json!({"op":"setLinkedFields","fields":[{"itemId":id,"fieldKey":"noSuchField","link":{"variableId":Uuid::nil(),"format":"identity"},"value":null}]}),
        json!({"op":"setHiddenActions","itemId":id,"actions":["noSuchAction"]}),
    ] {
        let response = h.post("/api/v1/rundown/edits", Some(edit)).await;
        assert_eq!(response.status, 422);
        assert!(response.is_problem());
    }
    assert_eq!(h.rig.handle.document().await.unwrap(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_linked_time_and_mixed_bad_edits_are_atomic_with_field_errors() {
    let (h, id) = basketball().await;
    let path = format!("/api/v1/rundown/items/{id}/data");
    let original = h.rig.handle.document().await.unwrap().items[2].data.clone();
    assert_eq!(
        h.post("/api/v1/variables/game-clock/start", None)
            .await
            .status,
        200
    );
    let r = h
        .req("PATCH", &path, Some(json!({"gameClock":"7:43"})))
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    let variable = h.get("/api/v1/variables").await.body["variables"][0].clone();
    assert_eq!(variable["display"], "7:43");
    assert_eq!(variable["running"], true);
    assert_eq!(
        h.rig.handle.document().await.unwrap().items[2].data,
        original
    );
    let before = h.rig.handle.document().await.unwrap();
    for patch in [
        json!({"gameClock":"abc"}),
        json!({"homeAbbr":"CHANGED","homeScore":12,"gameClock":"abc"}),
        json!({"homeScore":1000}),
    ] {
        let r = h.req("PATCH", &path, Some(patch.clone())).await;
        let (key, title) = if patch.get("gameClock").is_some() {
            ("gameClock", "Type a time like 7:43 or 42.3.")
        } else {
            ("homeScore", "Highest is 999")
        };
        problem(&r, 422, title);
        assert_eq!(r.body["errors"][0]["path"], format!("/data/{key}"), "{r:?}");
        assert_eq!(h.rig.handle.document().await.unwrap(), before);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hidden_actions_deduplicate_and_still_run_through_item_and_take_id_routes() {
    let (h, id) = basketball().await;
    let path = format!("/api/v1/rundown/items/{id}/hidden-actions");
    let r = h
        .req(
            "PUT",
            &path,
            Some(json!({"actionIds":["startClock","addPoints","startClock"]})),
        )
        .await;
    assert_eq!(r.status, 200);
    assert_eq!(
        h.rig.handle.document().await.unwrap().items[2].hidden_actions,
        ["startClock", "addPoints"]
    );
    h.rig
        .handle
        .take(crate::playout::Selector::Item { item_id: id })
        .await
        .unwrap();
    for path in [
        format!("/api/v1/rundown/items/{id}/action/startClock"),
        "/api/v1/takeid/10/action/startClock".into(),
    ] {
        let r = h.post(&path, None).await;
        assert_eq!(r.status, 200, "{path}: {r:?}");
    }
    assert!(
        h.rig
            .wait_until(|| async {
                h.rig
                    .page("1")
                    .state()
                    .actions
                    .iter()
                    .filter(|a| {
                        a.method == crate::hostbus::wire::Method::CustomAction
                            && a.params["id"] == "startClock"
                    })
                    .count()
                    == 2
            })
            .await
    );
    h.rig.handle.undo().await.unwrap();
    assert_eq!(
        h.rig.handle.document().await.unwrap().items[2].hidden_actions,
        preset::document().items[2].hidden_actions
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn basketball_api_off_air_take_live_latency_and_frozen_pending() {
    use crate::playout::{Delivery, EventKind, Selector};
    use crate::show::Edit;
    use std::time::{Duration, Instant};
    let (h, id) = basketball().await;
    assert_eq!(
        h.post("/api/v1/variables/home-score/add", Some(json!({"by":2})))
            .await
            .status,
        200
    );
    h.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    h.rig.settle().await;
    assert_eq!(h.rig.page("1").instance_on(1).unwrap().data["homeScore"], 2);
    assert!(
        h.rig
            .page("1")
            .state()
            .actions
            .iter()
            .any(|a| a.method == crate::hostbus::wire::Method::Load
                && a.params["data"]["homeScore"] == 2)
    );
    assert_eq!(
        h.post("/api/v1/variables/home-score/add", Some(json!({"by":2})))
            .await
            .status,
        200
    );
    let returned = Instant::now();
    assert!(
        h.rig
            .wait_until(|| async { h.rig.page("1").instance_on(1).unwrap().data["homeScore"] == 4 })
            .await
    );
    let elapsed = returned.elapsed();
    assert!(
        elapsed <= Duration::from_millis(117),
        "score arrived after {elapsed:?}"
    );
    println!("preset HTTP score latency after response: {elapsed:?}");
    h.rig
        .handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        })
        .await
        .unwrap();
    let mut events = h.rig.handle.subscribe();
    let _ = events.next().await;
    h.post("/api/v1/variables/home-score/add", Some(json!({"by":2})))
        .await;
    let pending = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(Delivery::Event(event)) = events.next().await
                && event.kind == EventKind::Playout
                && event.payload["op"] == "pending"
            {
                break event.payload;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(pending["keys"], json!(["homeScore"]));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(h.rig.page("1").instance_on(1).unwrap().data["homeScore"], 4);
    h.rig.handle.update_now(id).await.unwrap();
    h.rig.settle().await;
    assert_eq!(h.rig.page("1").instance_on(1).unwrap().data["homeScore"], 6);
}

/// Real-time test (5.2 s). The `gameClock` floor is the per-boundary check shared with the
/// playout gate test (`assert_no_clock_boundary_skipped`), not a wall-time count (t_5bb39226,
/// option i approved by Caleb 2026-12-14); the 50 ms cadence is pinned in controlled time by
/// `shared_gate_sends_every_fifty_ms_of_actor_time`. Don't reintroduce or widen a wall-time
/// ±20% floor.
#[tokio::test(flavor = "multi_thread")]
async fn basketball_api_clock_and_twenty_ms_score_presses_share_fifty_ms_gate() {
    use crate::hostbus::wire::Method;
    use noplayout_datasource::clock::{ClockDirection, display};
    use std::time::{Duration, Instant};
    let (h, id) = basketball().await;
    assert_eq!(
        h.post(
            "/api/v1/variables/game-clock/set",
            Some(json!({"value":{"ms":30000}}))
        )
        .await
        .status,
        200
    );
    h.rig
        .handle
        .take(crate::playout::Selector::Item { item_id: id })
        .await
        .unwrap();
    let clock = h.post("/api/v1/variables/game-clock/start", None).await;
    assert_eq!(clock.status, 200);
    let anchor = clock.body["anchorServerUs"].as_i64().unwrap();
    let value_ms = clock.body["valueMs"].as_i64().unwrap();
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(5200) {
        assert_eq!(
            h.post("/api/v1/variables/home-score/add", Some(json!({"by":1})))
                .await
                .status,
            200
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    h.rig.settle().await;
    let actions = h.rig.page("1").state().actions.clone();
    let updates: Vec<_> = actions
        .iter()
        .filter(|a| a.method == Method::UpdateAction)
        .collect();
    // Action.ts is sampled by the real host bus's shared TimeSource at dispatch: UTC at
    // process start plus monotonic elapsed microseconds (ADR 0047), not page receipt time.
    let gaps: Vec<_> = updates
        .windows(2)
        .map(|a| a[1].ts.utc_us - a[0].ts.utc_us)
        .collect();
    assert!(
        gaps.iter().all(|gap| *gap >= 49_000),
        "minimum gap {:?} us",
        gaps.iter().min()
    );
    let clocks: Vec<_> = updates
        .iter()
        .filter(|a| a.params["data"].get("gameClock").is_some())
        .collect();
    assert!(
        clocks.len() >= playout_links::MIN_CLOCK_KEYS,
        "only {} clock keys in 5.2 s",
        clocks.len()
    );
    let ideal = (clocks.last().unwrap().ts.utc_us - anchor) / 100_000;
    // Upper bound only: starvation can never add clock keys. The floor is the boundary check
    // shared with the playout gate test (t_0f21e604).
    assert!(
        clocks.len() as i64 <= ideal * 12 / 10 + 1,
        "{} clock keys / {ideal} ideal",
        clocks.len()
    );
    let checked =
        playout_links::assert_no_clock_boundary_skipped(&updates, "gameClock", anchor, value_ms);
    for action in &clocks {
        let value = i128::from(value_ms) * 1000 - i128::from(action.ts.utc_us - anchor);
        assert!(
            [-100_000, 0, 100_000]
                .into_iter()
                .any(|delta| action.params["data"]["gameClock"]
                    == display((value + delta).max(0), ClockDirection::Down, true)),
            "{} at {}",
            action.params["data"],
            action.ts.utc_us
        );
    }
    println!(
        "preset HTTP gate: {} Updates, {} clock keys / {ideal} wall ideal, {checked} post-boundary Updates checked, minimum gap {} us",
        updates.len(),
        clocks.len(),
        gaps.iter().min().unwrap()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn on_air_link_put_is_prompt_and_frozen_relink_goes_pending() {
    use std::time::{Duration, Instant};
    let (h, id) = basketball().await;
    h.rig
        .handle
        .item_link_delete(id, "homeScore")
        .await
        .unwrap();
    h.rig
        .handle
        .take(crate::playout::Selector::Item { item_id: id })
        .await
        .unwrap();
    h.rig.settle().await;
    let vars = h.get("/api/v1/variables").await.body;
    h.post("/api/v1/variables/home-score/add", Some(json!({"by":2})))
        .await;
    let path = format!("/api/v1/rundown/items/{id}/links/homeScore");
    assert_eq!(
        h.req(
            "PUT",
            &path,
            Some(json!({"variableId":vars["variables"][2]["id"]}))
        )
        .await
        .status,
        200
    );
    let returned = Instant::now();
    assert!(
        h.rig
            .wait_until(|| async { h.rig.page("1").instance_on(1).unwrap().data["homeScore"] == 2 })
            .await
    );
    assert!(
        returned.elapsed() <= Duration::from_millis(117),
        "link change missed 117 ms: {:?}",
        returned.elapsed()
    );
    h.rig
        .handle
        .edit(crate::show::Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        })
        .await
        .unwrap();
    h.post("/api/v1/variables/away-score/add", Some(json!({"by":3})))
        .await;
    assert_eq!(
        h.req(
            "PUT",
            &path,
            Some(json!({"variableId":vars["variables"][3]["id"]}))
        )
        .await
        .status,
        200
    );
    assert!(h.rig.handle.snapshot().await.unwrap().pending[&id].contains(&"homeScore".into()));
    assert_eq!(h.rig.page("1").instance_on(1).unwrap().data["homeScore"], 2);
}

pub(super) async fn samples() -> Vec<(&'static str, &'static str, Value)> {
    let (h, id) = basketball().await;
    let variables = h.get("/api/v1/variables").await.body;
    let score = variables["variables"][2]["id"].clone();
    let clock = variables["variables"][0]["id"].clone();
    let base = format!("/api/v1/rundown/items/{id}");
    let mut samples = vec![];
    h.req("DELETE", &format!("{base}/links/awayScore"), None)
        .await;
    for (name, ty, method, path, body, status) in [
        (
            "itemLink",
            "Change",
            "PUT",
            format!("{base}/links/awayScore"),
            Some(json!({"variableId":score})),
            200,
        ),
        (
            "itemLinkExplicit",
            "Change",
            "PUT",
            format!("{base}/links/gameClock"),
            Some(json!({"variableId":clock,"format":"mss"})),
            200,
        ),
        (
            "itemUnlink",
            "Change",
            "DELETE",
            format!("{base}/links/awayScore"),
            None,
            200,
        ),
        (
            "itemHiddenActions",
            "Change",
            "PUT",
            format!("{base}/hidden-actions"),
            Some(json!({"actionIds":["startClock","addPoints","startClock"]})),
            200,
        ),
        (
            "linkIncompatible422",
            "ApiProblem",
            "PUT",
            format!("{base}/links/clockRunning"),
            Some(json!({"variableId":clock})),
            422,
        ),
        (
            "linkUnknownField422",
            "ApiProblem",
            "PUT",
            format!("{base}/links/gone"),
            Some(json!({"variableId":clock})),
            422,
        ),
        (
            "linkedTyping422",
            "ApiProblem",
            "PATCH",
            format!("{base}/data"),
            Some(json!({"gameClock":"abc"})),
            422,
        ),
        (
            "linkedVariableDelete",
            "VariableDeleted",
            "DELETE",
            "/api/v1/variables/home-score".into(),
            None,
            200,
        ),
    ] {
        let r = h.req(method, &path, body).await;
        assert_eq!(r.status, status, "{name}: {r:?}");
        samples.push((name, ty, r.body));
    }
    let (h, item, variable) = non_scalar().await;
    let r = h
        .req(
            "PUT",
            &format!("/api/v1/rundown/items/{item}/links/array"),
            Some(json!({"variableId":variable})),
        )
        .await;
    assert_eq!(r.status, 422);
    samples.push(("linkNonScalar422", "ApiProblem", r.body));
    samples
}
