//! Actual linked-field HTTP routes; real actor, sockets, shipped preset and manifest.
use super::rig::*;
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
            "Only single-value fields can be linked for now.",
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
async fn typing_linked_time_and_mixed_bad_edits_are_atomic_with_field_errors() {
    let (h, id) = basketball().await;
    let path = format!("/api/v1/rundown/items/{id}/data");
    let original = h.rig.handle.document().await.unwrap().items[2].data.clone();
    let r = h
        .req("PATCH", &path, Some(json!({"gameClock":"7:43"})))
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(
        h.get("/api/v1/variables").await.body["variables"][0]["display"],
        "7:43"
    );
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
