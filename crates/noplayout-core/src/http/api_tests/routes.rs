//! `/api/v1` route table: statuses, problem+json shape, the Take ID texts (UI.md §2.7, §2.10),
//! rundown ops and edits, shows, restore, health and diagnostics, body refusals.

use super::rig::*;
use crate::http::ListenerStatus;
use crate::playout::tests::rig::hash;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn takeid_routes_answer_the_ui_md_texts_and_statuses() {
    let h = HttpRig::start().await;
    let s = h
        .rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    let n = h.rig.take_id(s).await;

    // Unknown Take IDs (and numbers no show can have): 404, the UI.md text, nothing changes.
    let seq = h.rig.last_seq("1").await;
    let r = h.post("/api/v1/takeid/47/take", None).await;
    assert_eq!(
        (r.status, r.title()),
        (404, "No item 47 in this show"),
        "{r:?}"
    );
    assert!(r.is_problem());
    assert_eq!(r.body["type"], "about:blank");
    assert_eq!(r.body["status"], 404);
    for (path, text) in [
        ("/api/v1/takeid/0/cue", "No item 0 in this show"),
        ("/api/v1/takeid/10000/out", "No item 10000 in this show"),
        // R-E finding 13: text that is no number gets a fixed title, not the input reflected.
        (
            "/api/v1/takeid/abc/next-step",
            "No item with that number in this show",
        ),
        (
            "/api/v1/takeid/48/action/addPoints",
            "No item 48 in this show",
        ),
    ] {
        let r = h.post(path, None).await;
        assert_eq!((r.status, r.title()), (404, text), "{path}");
    }
    assert_eq!(h.rig.last_seq("1").await, seq, "nothing sent");
    let r = h.get("/api/v1/takeid/47").await;
    assert_eq!(r.status, 404);
    let r = h.get(&format!("/api/v1/takeid/{n}")).await;
    assert_eq!((r.status, r.body["name"].as_str()), (200, Some("Scorebug")));

    // Not on air: 409 "10 Scorebug isn't on air" (UI.md §2.10 b).
    let not_on_air = format!("{n} Scorebug isn't on air");
    for path in [
        format!("/api/v1/takeid/{n}/next-step"),
        format!("/api/v1/takeid/{n}/out"),
        format!("/api/v1/takeid/{n}/action/addPoints"),
    ] {
        let r = h
            .post(&path, Some(json!({"team": "home", "points": 2})))
            .await;
        assert_eq!((r.status, r.title()), (409, not_on_air.as_str()), "{path}");
        assert_eq!(r.body["kind"], "notOnAir");
    }

    // TAKE by Take ID: cue + take, 200 with the dispatch and the renderer state.
    let r = h.post(&format!("/api/v1/takeid/{n}/take"), None).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.body["takeId"], n);
    assert_eq!(r.body["channel"], "1");
    assert_eq!(r.body["play"]["renderer"], "active");
    assert!(r.body["play"]["dispatched"]["seq"].is_u64());
    h.rig.settle().await;

    // D-032 (b): payload validated, 422 with the field errors, nothing sent.
    let before = h.rig.on_layer("1", 1).await.unwrap().journal_len;
    let r = h
        .post(
            &format!("/api/v1/takeid/{n}/action/addPoints"),
            Some(json!({"team": "nobody", "points": 9})),
        )
        .await;
    assert_eq!(
        (r.status, r.title()),
        (422, "Check the highlighted fields."),
        "{r:?}"
    );
    let mut paths: Vec<&str> = r.body["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["path"].as_str().unwrap())
        .collect();
    paths.sort();
    assert_eq!(paths, vec!["/points", "/team"]);
    let r = h
        .post(&format!("/api/v1/takeid/{n}/action/bogus"), None)
        .await;
    assert_eq!(
        (r.status, r.title()),
        (422, "This graphic has no action called bogus.")
    );
    assert_eq!(h.rig.on_layer("1", 1).await.unwrap().journal_len, before);
    let r = h
        .post(
            &format!("/api/v1/takeid/{n}/action/addPoints"),
            Some(json!({"team": "home", "points": 2})),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    h.rig.settle().await;
    assert_eq!(h.rig.page("1").instance_on(1).unwrap().data["homeScore"], 2);

    // NEXT STEP at the last step: 409.
    let r = h.post(&format!("/api/v1/takeid/{n}/next-step"), None).await;
    assert_eq!((r.status, r.title()), (409, "This is the last step."));
    // OUT, then a fresh cue.
    let r = h.post(&format!("/api/v1/takeid/{n}/out"), None).await;
    assert_eq!(r.status, 200);
    h.rig.settle().await;
    assert!(h.rig.wait_gone("1", 1).await);
    let r = h.post(&format!("/api/v1/takeid/{n}/cue"), None).await;
    assert_eq!((r.status, r.body["preloaded"].as_bool()), (200, Some(true)));
    // A cue override (RossTalk's buffer:layer) is accepted; half a body is 422.
    let r = h
        .post(
            &format!("/api/v1/takeid/{n}/cue"),
            Some(json!({"channel": "2", "layer": 4})),
        )
        .await;
    assert_eq!((r.status, r.body["channel"].as_str()), (200, Some("2")));
    let r = h
        .post(
            &format!("/api/v1/takeid/{n}/cue"),
            Some(json!({"layer": 4})),
        )
        .await;
    assert_eq!(r.status, 422);
    // ADR 0125 §3: the channel's layer count bounds the override at the edge.
    let r = h
        .post(
            &format!("/api/v1/takeid/{n}/cue"),
            Some(json!({"channel": "2", "layer": 11})),
        )
        .await;
    assert_eq!(
        (r.status, r.title()),
        (422, "Channel 2 has layers 1 to 10."),
        "{r:?}"
    );

    // Health lists every unknown Take ID the engine saw (UI.md §2.7).
    let health = h.get("/api/v1/health").await;
    let unknown: Vec<u64> = health.body["playout"]["unknownTakeIds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["takeId"].as_u64().unwrap())
        .collect();
    // (`GET /takeid/47` is a look-up the API answers from the document; it is not an attempt
    // to fire, so the engine does not list it.)
    assert_eq!(unknown, vec![47, 0, 10000, 48]);
}

#[tokio::test(flavor = "multi_thread")]
async fn rundown_ops_edits_and_the_undo_guard() {
    let h = HttpRig::start().await;
    let a = h
        .rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    let m = h.rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    let m_take = h.rig.take_id(m).await;

    let r = h
        .post(&format!("/api/v1/rundown/items/{a}/cue"), None)
        .await;
    assert_eq!(
        (r.status, r.body["itemId"].as_str()),
        (200, Some(a.to_string().as_str()))
    );
    let r = h.post("/api/v1/rundown/take", None).await;
    assert_eq!(
        (r.status, r.body["fromPreload"].as_bool()),
        (200, Some(true)),
        "{r:?}"
    );
    let r = h
        .post(
            "/api/v1/rundown/take",
            Some(json!({"selector": {"by": "takeId", "takeId": m_take}})),
        )
        .await;
    assert_eq!(
        (r.status, r.body["layer"].as_u64()),
        (200, Some(2)),
        "{r:?}"
    );
    h.rig.settle().await;
    // NEXT STEP without a selector acts on the selected item (the Scorebug, one step): 409.
    let r = h.post("/api/v1/rundown/next-step", None).await;
    assert_eq!((r.status, r.title()), (409, "This is the last step."));
    let by_m = Some(json!({"selector": {"by": "takeId", "takeId": m_take}}));
    let r = h.post("/api/v1/rundown/next-step", by_m.clone()).await;
    assert_eq!(r.status, 200, "{r:?}");
    h.rig.settle().await;
    assert_eq!(h.rig.on_layer("1", 2).await.unwrap().current_step, Some(1));
    let r = h.post("/api/v1/rundown/next-step", by_m).await;
    assert_eq!((r.status, r.title()), (409, "This is the last step."));

    // Edits go through the one `Edit` route; undo/redo answer Changes.
    let r = h
        .post(
            "/api/v1/rundown/edits",
            Some(json!({"op": "renameItem", "itemId": a, "name": "Bug"})),
        )
        .await;
    assert_eq!(
        (r.status, r.body["kind"].as_str()),
        (200, Some("edit")),
        "{r:?}"
    );
    let r = h.get("/api/v1/rundown").await;
    assert_eq!(r.status, 200);
    assert!(
        r.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["name"] == "Bug")
    );
    let r = h.post("/api/v1/rundown/undo", None).await;
    assert_eq!((r.status, r.body["kind"].as_str()), (200, Some("undo")));
    let r = h.post("/api/v1/rundown/redo", None).await;
    assert_eq!((r.status, r.body["kind"].as_str()), (200, Some("redo")));
    // An edit that fails validation is 422 with the model's field errors.
    let r = h
        .post(
            "/api/v1/rundown/edits",
            Some(json!({"op": "setTakeId", "itemId": a, "takeId": m_take})),
        )
        .await;
    assert_eq!(r.status, 409, "{r:?}");
    assert!(r.title().ends_with("is already Matchup."), "{r:?}");
    assert_eq!(r.body["kind"], "conflict");
    // GAP-E1 (ADR 0137 §1): the conflict's facts ride in the 409 body so the rundown's ID
    // field can offer [Use 3 (next free)] (setTakeId) and [Swap with Matchup] (swapTakeIds).
    assert_eq!(r.body["number"], m_take, "{r:?}");
    assert_eq!(r.body["holderItemId"], m.to_string());
    assert_eq!(r.body["holderName"], "Matchup");
    let next_free = r.body["nextFree"].as_u64().expect("nextFree") as u16;
    assert!(next_free > m_take, "{r:?}");
    assert_eq!(
        r.body["options"],
        json!([format!("Use {next_free} (next free)"), "Swap with Matchup"])
    );
    // GAP-E4: the renumber preview plans without mutating; a collision is the same 409.
    let r = h
        .post(
            "/api/v1/rundown/renumber/preview",
            Some(json!({"scope": "show", "start": 10, "step": 5, "grouping": "continuous"})),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.body["assignments"][0]["itemId"], a.to_string());
    assert_eq!(r.body["assignments"][0]["to"], 10);
    assert_eq!(r.body["assignments"][1]["from"], m_take);
    assert_eq!(r.body["assignments"][1]["to"], 15);
    assert_eq!(r.body["range"], json!({"from": 10, "to": 15}));
    assert_eq!(r.body["message"], "New Take IDs: 10–15");
    let doc = h.get("/api/v1/rundown").await;
    assert_eq!(
        doc.body["items"][0]["takeId"], 1,
        "the preview changed nothing: {doc:?}"
    );
    let r = h
        .post(
            "/api/v1/rundown/renumber/preview",
            Some(json!({"scope": "show", "start": 0, "step": 1, "grouping": "continuous"})),
        )
        .await;
    assert_eq!(r.status, 422, "{r:?}");
    // GAP-E6: a paste that remapped answers the model's message; other edits carry none.
    let pasted = doc.body["items"][0].clone();
    let r = h
        .post(
            "/api/v1/rundown/edits",
            Some(json!({"op": "paste", "items": [pasted], "position": {"groupId": null, "after": null}})),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    let remapped = r.body["takeIdRemap"][0][1].as_u64().expect("remap");
    assert_eq!(
        r.body["message"],
        format!("1 pasted items got new Take IDs: 1 → {remapped}")
    );
    let dup = r.body["insertedItems"][0].as_str().unwrap().to_owned();
    let r = h
        .post(
            "/api/v1/rundown/edits",
            Some(json!({"op": "delete", "itemIds": [dup]})),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert!(r.body.get("message").is_none(), "{r:?}");
    let r = h
        .post("/api/v1/rundown/edits", Some(json!({"op": "nonsense"})))
        .await;
    assert_eq!(
        (r.status, r.title()),
        (422, "The request is missing required fields.")
    );

    // The undo guard: adding an item then taking it; undo would remove it from air.
    let c = h.rig.add("Ticker", &hash('c'), "2", 1, json!({})).await;
    let c_take = h.rig.take_id(c).await;
    let r = h.post(&format!("/api/v1/takeid/{c_take}/take"), None).await;
    assert_eq!(r.status, 200);
    h.rig.settle().await;
    let r = h.post("/api/v1/rundown/undo", None).await;
    assert_eq!(r.status, 409, "{r:?}");
    assert_eq!(
        r.title(),
        format!("Undo would remove {c_take} Ticker, which is on air.")
    );

    // PATCH data: a merge patch; null removes.
    let r = h
        .req(
            "PATCH",
            &format!("/api/v1/rundown/items/{a}/data"),
            Some(json!({"homeScore": 5, "awayScore": null})),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    let r = h
        .req(
            "PATCH",
            &format!("/api/v1/rundown/items/{a}/data"),
            Some(json!({})),
        )
        .await;
    assert_eq!(r.status, 422);
    let r = h
        .req(
            "PATCH",
            &format!("/api/v1/rundown/items/{}/data", uuid::Uuid::now_v7()),
            Some(json!({"x": 1})),
        )
        .await;
    assert_eq!((r.status, r.title()), (404, "Item not found."));
    let r = h.post("/api/v1/rundown/items/not-a-uuid/cue", None).await;
    assert_eq!((r.status, r.title()), (404, "Item not found."));

    // CLEAR LAYER needs both or neither field; CLEAR ALL leaves preloads.
    let r = h
        .post("/api/v1/rundown/clear-layer", Some(json!({"channel": "1"})))
        .await;
    assert_eq!(r.status, 422);
    let r = h
        .post(
            "/api/v1/rundown/clear-layer",
            Some(json!({"channel": "1", "layer": 2})),
        )
        .await;
    // CLEAR LAYER is a cut: Stop{skipAnimation} + Dispose, two actions for the one layer.
    assert_eq!(
        (r.status, r.body["actions"].as_array().map(Vec::len)),
        (200, Some(2)),
        "{r:?}"
    );
    let r = h
        .post(
            "/api/v1/rundown/clear-layer",
            Some(json!({"channel": "1", "layer": 999})),
        )
        .await;
    assert_eq!(
        (r.status, r.title()),
        (422, "Layer 999 is reserved for the test pattern.")
    );
    // R-E finding 9: an explicit pair is bounded by the channel's layer count at the edge
    // (ADR 0125 §3), like every other target.
    let r = h
        .post(
            "/api/v1/rundown/clear-layer",
            Some(json!({"channel": "1", "layer": 11})),
        )
        .await;
    assert_eq!(
        (r.status, r.title()),
        (422, "Channel 1 has layers 1 to 10."),
        "{r:?}"
    );
    let r = h.post("/api/v1/rundown/clear-all", None).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert!(!r.body["actions"].as_array().unwrap().is_empty());
    h.rig.settle().await;
    assert!(h.rig.wait_gone("1", 1).await && h.rig.wait_gone("2", 1).await);
    let r = h.get("/api/v1/playout").await;
    assert_eq!(r.status, 200);
    assert!(r.body["rev"].is_u64());
    assert_eq!(
        r.body["channels"]["1"]["onAir"].as_array().map(Vec::len),
        Some(0)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn held_and_stopped_channels_and_restarting_renderers_map_to_statuses() {
    let h = HttpRig::start().await;
    let s = h.rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let n = h.rig.take_id(s).await;
    // m4-wording §5.2 / W1: the held title names the channel from Health (wire unchanged:
    // 409, kind `held`, Retry-After 1).
    let mut main = crate::outputs::ChannelOutputs::new(
        "1",
        noplayout_proto::Format::HD1080P5994,
        crate::outputs::output_config("1", |_| None),
    );
    main.set_name("Main");
    h.rig.health.add_channel(main);
    h.rig.gate.hold("1", true);
    let r = h.post(&format!("/api/v1/takeid/{n}/take"), None).await;
    assert_eq!(
        (r.status, r.title()),
        (
            409,
            "Settings for Main are being applied. Try again in a moment."
        )
    );
    assert_eq!(r.header("retry-after").as_deref(), Some("1"));
    assert_eq!(r.body["kind"], "held");
    h.rig.gate.hold("1", false);
    h.rig.gate.stop("1");
    let r = h.post(&format!("/api/v1/takeid/{n}/take"), None).await;
    assert_eq!((r.status, r.title()), (404, "Channel 1 isn't running."));
    // A channel with a bus actor but no active renderer: the op is accepted, 202.
    let h2 = HttpRig_no_renderer().await;
    let t2 = h2.rig.add("Ticker", &hash('c'), "2", 3, json!({})).await;
    let tn2 = h2.rig.take_id(t2).await;
    let r = h2.post(&format!("/api/v1/takeid/{tn2}/take"), None).await;
    assert_eq!(
        (r.status, r.body["play"]["renderer"].as_str()),
        (202, Some("restarting")),
        "{r:?}"
    );
}

/// A rig whose channel 2 has no program page registered (no active renderer).
#[allow(non_snake_case)]
async fn HttpRig_no_renderer() -> HttpRig {
    use crate::playout::tests::rig::RigOptions;
    let rig = crate::playout::tests::rig::Rig::start(RigOptions {
        program_pages: vec!["1"],
        ..RigOptions::default()
    })
    .await;
    HttpRig::serve_rig(rig).await
}

#[tokio::test(flavor = "multi_thread")]
async fn shows_and_restore_routes() {
    let h = HttpRig::start().await;
    let r = h.get("/api/v1/shows").await;
    assert_eq!(r.status, 200);
    assert!(r.body["shows"].is_array());
    let first = h.get("/api/v1/rundown").await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = h
        .post("/api/v1/shows", Some(json!({"name": "Second"})))
        .await;
    assert_eq!(
        (r.status, r.body["name"].as_str()),
        (200, Some("Second")),
        "{r:?}"
    );
    let r = h.post("/api/v1/shows", Some(json!({"nope": 1}))).await;
    assert_eq!(r.status, 422);
    let s = h.rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let n = h.rig.take_id(s).await;
    assert_eq!(
        h.post(&format!("/api/v1/takeid/{n}/take"), None)
            .await
            .status,
        200
    );
    h.rig.settle().await;
    let r = h.post(&format!("/api/v1/shows/{first}/open"), None).await;
    assert_eq!(
        (r.status, r.title()),
        (
            409,
            "Clear the graphics on air before opening another show."
        )
    );
    assert_eq!(h.post("/api/v1/rundown/clear-all", None).await.status, 200);
    h.rig.settle().await;
    assert!(h.rig.wait_gone("1", 1).await);
    let r = h.post(&format!("/api/v1/shows/{first}/open"), None).await;
    assert_eq!(
        (r.status, r.body["id"].as_str()),
        (200, Some(first.as_str())),
        "{r:?}"
    );
    let r = h
        .post(
            &format!("/api/v1/shows/{}/open", uuid::Uuid::now_v7()),
            None,
        )
        .await;
    assert_eq!(
        (r.status, r.title()),
        (404, "That show isn't in the shows folder.")
    );
    let r = h.post("/api/v1/shows/nope/open", None).await;
    assert_eq!(r.status, 404);
    let r = h
        .post("/api/v1/shows/rename", Some(json!({"name": "Renamed"})))
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(h.get("/api/v1/rundown").await.body["name"], "Renamed");
    let r = h.post("/api/v1/shows/save", None).await;
    assert_eq!(r.status, 202, "{r:?}");
    assert!(r.body["state"].is_string());
    let r = h
        .post("/api/v1/shows/save-as", Some(json!({"name": "Copy"})))
        .await;
    assert_eq!(
        (r.status, r.body["name"].as_str()),
        (200, Some("Copy")),
        "{r:?}"
    );
    assert_eq!(
        h.get("/api/v1/shows").await.body["shows"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    // Restore: no offer after a clean start.
    let r = h.get("/api/v1/restore").await;
    assert_eq!((r.status, r.body["offer"].is_null()), (200, true));
    let r = h
        .post("/api/v1/restore", Some(json!({"accept": true})))
        .await;
    assert_eq!((r.status, r.title()), (404, "There is nothing to restore."));
    let r = h.post("/api/v1/restore", Some(json!({}))).await;
    assert_eq!(r.status, 422);
}

#[tokio::test(flavor = "multi_thread")]
async fn health_and_diagnostics_carry_settings_status_and_the_listener() {
    let h = HttpRig::start().await;
    let r = h.get("/api/v1/health").await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["settings"]["loadedFrom"], "defaults");
    assert_eq!(r.body["listener"]["state"], "listening");
    assert_eq!(r.body["listener"]["port"], 8686);
    assert!(r.body["engine"]["state"] == "running");
    h.listener
        .send(ListenerStatus::Failed {
            port: 8686,
            scope: crate::settings::Scope::Anyone,
            reason: "Port 8686 is already used by another program.".into(),
            suggested_port: Some(8687),
        })
        .unwrap();
    let r = h.get("/api/v1/health").await;
    assert_eq!(r.body["listener"]["state"], "failed");
    assert_eq!(r.body["listener"]["suggestedPort"], 8687);
    assert_eq!(
        r.body["listener"]["reason"],
        "Port 8686 is already used by another program."
    );
    let r = h.get("/api/v1/diagnostics").await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.body["versions"]["engine"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        r.body["settings"]["server"]["accessToken"],
        json!({"set": false})
    );
    assert!(r.body["log"].is_array());
    assert_eq!(r.body["health"]["listener"]["state"], "failed");
    assert!(!r.raw.contains("launch_token_111"));
}

#[tokio::test(flavor = "multi_thread")]
async fn bodies_are_validated_at_the_edge_and_a_starting_engine_answers_503() {
    let h = HttpRig::start().await;
    let r = request(h.addr(), "POST", "/api/v1/shows", &[], None).await;
    assert_eq!(
        (r.status, r.title()),
        (422, "The request is missing required fields.")
    );
    let raw = request_raw(
        h.addr(),
        "POST",
        "/api/v1/shows",
        "application/json",
        b"{not json",
    )
    .await;
    assert_eq!(
        (raw.status, raw.title()),
        (422, "The request body isn't valid JSON.")
    );
    let big = vec![b' '; crate::http::api_v1::BODY_LIMIT + 1];
    let raw = request_raw(
        h.addr(),
        "POST",
        "/api/v1/rundown/take",
        "application/json",
        &big,
    )
    .await;
    assert_eq!(
        (raw.status, raw.title()),
        (413, "The request is too large."),
        "{}",
        raw.headers
    );
    // Data-source routes are M4.5: absent, a plain 404 (not a stub).
    let r = h.get("/api/v1/datasources").await;
    assert_eq!(r.status, 404);
    assert!(!r.is_problem());
    // Before the playout service is up every playout route is 503 "still starting".
    let state = std::sync::Arc::new(ApiState_starting());
    let socket = crate::http::bind(0).await.unwrap();
    let addr = socket.local_addr().unwrap();
    let stop = std::sync::Arc::new(tokio::sync::Notify::new());
    tokio::spawn(crate::http::serve_router(
        socket,
        crate::http::router_with_settings(state),
        stop.clone(),
    ));
    let r = request(addr, "POST", "/api/v1/takeid/1/take", &[], None).await;
    assert_eq!(
        (r.status, r.title()),
        (503, "noPlayout is still starting. Try again in a moment.")
    );
    let r = request(addr, "GET", "/api/v1/health", &[], None).await;
    assert_eq!(r.status, 200);
    assert!(r.body["settings"].is_null());
    stop.notify_one();
}

#[allow(non_snake_case)]
fn ApiState_starting() -> crate::http::ApiState {
    crate::http::ApiState::default()
}

/// D1 review round (finding 8): CLEAR ALL attempts every channel and answers 200 with the ones
/// that refused in `failed: [{channel, note}]`; only when nothing could be cleared is it an error.
#[tokio::test(flavor = "multi_thread")]
async fn clear_all_lists_the_channels_that_refused() {
    use crate::playout::Selector;
    let h = HttpRig::start().await;
    let a = h.rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let c = h.rig.add("Ticker", &hash('c'), "2", 5, json!({})).await;
    for i in [a, c] {
        h.rig
            .handle
            .take(Selector::Item { item_id: i })
            .await
            .unwrap();
    }
    h.rig.settle().await;
    h.rig.handle.test_fail_dispatch(Some("1".into())).await;
    let r = h.post("/api/v1/rundown/clear-all", None).await;
    assert_eq!(r.status, 200, "{r:?}");
    let channels: Vec<&str> = r.body["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["channel"].as_str().unwrap())
        .collect();
    assert!(
        !channels.is_empty() && channels.iter().all(|c| *c == "2"),
        "{r:?}"
    );
    assert_eq!(
        r.body["failed"],
        json!([{"channel": "1", "note": "The channel didn't answer. Try again."}])
    );
    h.rig.settle().await;
    assert!(h.rig.wait_gone("2", 5).await);
    // Only the failing channel has anything left: nothing cleared, an error.
    let r = h.post("/api/v1/rundown/clear-all", None).await;
    assert_eq!(
        (r.status, r.title()),
        (500, "The channel didn't answer. Try again."),
        "{r:?}"
    );
    h.rig.handle.test_fail_dispatch(None).await;
    let r = h.post("/api/v1/rundown/clear-all", None).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.body["failed"], json!([]));
    assert!(!r.body["actions"].as_array().unwrap().is_empty());
    h.rig.settle().await;
    assert!(h.rig.wait_gone("1", 1).await);
}

/// D1 review round (finding 1): discarding pending changes on an item that is off air is a 409
/// with the UI.md "isn't on air" text; the operator's edited field is kept.
#[tokio::test(flavor = "multi_thread")]
async fn discard_pending_on_an_off_air_item_is_a_409() {
    use crate::playout::Selector;
    use crate::show::Edit;
    let h = HttpRig::start().await;
    let s = h
        .rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    h.rig
        .handle
        .edit(Edit::SetLiveUpdate {
            item_id: s,
            live_update: false,
        })
        .await
        .unwrap();
    h.rig
        .handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    h.rig.settle().await;
    let r = h
        .req(
            "PATCH",
            &format!("/api/v1/rundown/items/{s}/data"),
            Some(json!({"homeScore": 3})),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    h.rig
        .handle
        .out(Some(Selector::Item { item_id: s }))
        .await
        .unwrap();
    h.rig.settle().await;
    assert!(h.rig.wait_gone("1", 1).await);
    let r = h
        .post(&format!("/api/v1/rundown/items/{s}/discard-pending"), None)
        .await;
    assert_eq!(
        (r.status, r.title()),
        (409, "1 Scorebug isn't on air"),
        "{r:?}"
    );
    assert!(r.is_problem());
    let doc = h.get("/api/v1/rundown").await;
    assert_eq!(doc.body["items"][0]["data"]["homeScore"], 3);
}

/// D1 review round (finding 6): `POST /restore {accept: true}` answers the outcome with the
/// same `failed: [{channel, note}]` list as CLEAR ALL (empty when every channel was seeded).
#[tokio::test(flavor = "multi_thread")]
async fn restore_accept_answers_the_failed_list() {
    use crate::playout::Selector;
    use crate::playout::tests::rig::{Rig, RigOptions, temp_dir};
    let dir = temp_dir("http-restore");
    {
        let rig = Rig::start(RigOptions {
            dir: Some(dir.clone()),
            ..RigOptions::default()
        })
        .await;
        let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
        rig.handle
            .take(Selector::Item { item_id: s })
            .await
            .unwrap();
        rig.settle().await;
        // The journal's fsync is debounced; a kill is simulated by dropping without flush.
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        rig.handle.shutdown().await;
        std::mem::forget(rig);
    }
    let rig = Rig::start(RigOptions {
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    let h = HttpRig::serve_rig(rig).await;
    let r = h.get("/api/v1/restore").await;
    assert_eq!(r.status, 200);
    assert!(r.body["offer"].is_object(), "{r:?}");
    let r = h
        .post("/api/v1/restore", Some(json!({"accept": true})))
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.body["accepted"], true);
    assert_eq!(r.body["restored"], json!([["1", 1]]));
    assert_eq!(r.body["failed"], json!([]));
    assert!(r.body["skipped"].is_array());
}

/// Review R-E finding 2: `PATCH …/data` is one edit. A patch whose second field fails
/// validation leaves the first untouched, adds no undo entry and sends nothing; a valid
/// two-field patch is one `Change`, one undo entry and one live update.
#[tokio::test(flavor = "multi_thread")]
async fn patch_data_is_atomic_across_fields() {
    use crate::hostbus::wire::Method;
    use crate::playout::{LIVE_UPDATE_DEBOUNCE, Selector};
    let h = HttpRig::start().await;
    let a = h
        .rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    h.rig
        .handle
        .take(Selector::Item { item_id: a })
        .await
        .unwrap();
    h.rig.settle().await;
    let updates = |page: &crate::playout::tests::rig::FakePage| {
        page.methods()
            .iter()
            .filter(|m| **m == Method::UpdateAction)
            .count()
    };
    let sent_before = updates(h.rig.page("1"));
    // The second field alone pushes the item's data over the cap: the whole patch is refused.
    let big = "x".repeat(crate::show::limits::MAX_ITEM_DATA_BYTES);
    let r = h
        .req(
            "PATCH",
            &format!("/api/v1/rundown/items/{a}/data"),
            Some(json!({"homeScore": 5, "notes": big})),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.headers);
    assert!(r.is_problem());
    let doc = h.get("/api/v1/rundown").await;
    assert_eq!(doc.body["items"][0]["data"], json!({"homeScore": 0}));
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 2).await;
    h.rig.settle().await;
    assert_eq!(updates(h.rig.page("1")), sent_before, "nothing sent to air");
    // Nothing was added to the undo journal: the next undo would remove the Add itself
    // (refused because the item is on air, which proves what the top entry is).
    let r = h.post("/api/v1/rundown/undo", None).await;
    assert_eq!(
        (r.status, r.title()),
        (409, "Undo would remove 1 Scorebug, which is on air."),
        "{r:?}"
    );
    // A valid two-field patch: one Change, one undo entry, one merged live update.
    let r = h
        .req(
            "PATCH",
            &format!("/api/v1/rundown/items/{a}/data"),
            Some(json!({"homeScore": 7, "awayScore": 3})),
        )
        .await;
    assert_eq!((r.status, r.body["kind"].as_str()), (200, Some("edit")));
    assert_eq!(r.body["affectedItems"], json!([a]));
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 2).await;
    h.rig.settle().await;
    assert_eq!(updates(h.rig.page("1")), sent_before + 1, "one live update");
    let data = &h.rig.page("1").instance_on(1).unwrap().data;
    assert_eq!(
        (data["homeScore"].as_u64(), data["awayScore"].as_u64()),
        (Some(7), Some(3))
    );
    let r = h.post("/api/v1/rundown/undo", None).await;
    assert_eq!(
        (r.status, r.body["kind"].as_str()),
        (200, Some("undo")),
        "{r:?}"
    );
    let doc = h.get("/api/v1/rundown").await;
    assert_eq!(
        doc.body["items"][0]["data"],
        json!({"homeScore": 0}),
        "one undo reverts both fields"
    );
}

/// Review R-E finding 3: an upload is staged under the library's own root and removed on every
/// exit path. An aborted upload leaves nothing there and nothing in the system temp dir.
#[tokio::test(flavor = "multi_thread")]
async fn aborted_import_upload_leaves_no_file_behind() {
    use tokio::io::AsyncWriteExt;
    let started = std::time::SystemTime::now();
    let h = HttpRig::with_library().await;
    let library_root = h.rig.dir.join("library");
    let (content_type, body) = multipart("big.zip", &vec![b'z'; 64 * 1024]);
    for _ in 0..3 {
        let mut stream = tokio::net::TcpStream::connect(h.addr()).await.unwrap();
        // Declare more than is sent, write the first part, then drop the connection.
        let head = format!(
            "POST /api/v1/library/import HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
            body.len() + 1_000_000
        );
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.write_all(&body[..32 * 1024]).await.unwrap();
        stream.flush().await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        drop(stream);
    }
    // The handler notices the abort and the guard removes the staged file.
    let leftovers = || -> Vec<String> {
        std::fs::read_dir(&library_root)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with('.') && n != crate::library::INDEX_FILE)
            .collect()
    };
    let gone = h
        .rig
        .wait_until(|| std::future::ready(leftovers().is_empty()))
        .await;
    assert!(
        gone,
        "staged uploads left in the library: {:?}",
        leftovers()
    );
    let temp_leftovers: Vec<String> = std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("noplayout-import-")
                && e.metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t >= started)
        })
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        temp_leftovers.is_empty(),
        "upload files in the system temp dir: {temp_leftovers:?}"
    );
    // A complete upload of a non-zip is refused and leaves nothing either.
    let (ct, bytes) = multipart("x.zip", b"not a zip");
    let r = request_raw(h.addr(), "POST", "/api/v1/library/import", &ct, &bytes).await;
    assert_eq!(r.status, 422, "{r:?}");
    assert!(leftovers().is_empty(), "{:?}", leftovers());
}

/// Review R-E finding 7: a body-less handler (CLEAR ALL) never resets a body that arrives after
/// it answered. 64 KiB in two writes, 100 runs, every reply read; the same for the body-less
/// settings route.
#[tokio::test(flavor = "multi_thread")]
async fn late_request_bodies_are_drained_not_reset() {
    let h = HttpRig::start().await;
    let body = json!({"pad": "x".repeat(64 * 1024)}).to_string();
    let mut failures = vec![];
    for i in 0..100 {
        match request_split(
            h.addr(),
            "POST",
            "/api/v1/rundown/clear-all",
            body.as_bytes(),
        )
        .await
        {
            Ok(r) if r.status == 200 || r.status == 409 || r.status == 500 => {}
            Ok(r) => failures.push(format!("run {i}: status {}", r.status)),
            Err(e) => failures.push(format!("run {i}: {e}")),
        }
    }
    assert!(
        failures.is_empty(),
        "{}/100 failed: {failures:?}",
        failures.len()
    );
    let r = request_split(
        h.addr(),
        "POST",
        "/api/v1/settings/reapply",
        body.as_bytes(),
    )
    .await
    .unwrap();
    assert_eq!(r.status, 200, "{r:?}");
    // The cap still holds through the drain: 413 as a problem.
    let big = vec![b' '; crate::http::api_v1::BODY_LIMIT + 1];
    let r = request_split(h.addr(), "POST", "/api/v1/rundown/clear-all", &big)
        .await
        .unwrap();
    assert_eq!((r.status, r.title()), (413, "The request is too large."));
}

/// GAP-E2 (ADR 0137 §2): `{"by":"layer","channel","layer"}` on `out` and `next-step` acts on
/// whatever is on that layer, here an instance loaded through `/ograf/v1` ("API: …" on the
/// strip, no rundown item to select); TAKE refuses a layer; an empty layer is the usual 409.
#[tokio::test(flavor = "multi_thread")]
async fn out_and_next_step_by_layer_act_on_an_ograf_instance() {
    let h = HttpRig::with_library().await;
    let graphics = h.get("/api/v1/library").await;
    let matchup_id = graphics.body["graphics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| {
            g["name"]
                .as_str()
                .is_some_and(|n| n.starts_with("Basketball – Matchup"))
        })
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = h
        .post(
            "/ograf/v1/renderers/1/target/graphicInstance/load",
            Some(json!({"renderTarget": {"layer": 5}, "graphicId": matchup_id, "params": {"data": {}}})),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    let instance = r.body["graphicInstanceId"].as_str().unwrap().to_owned();
    let r = h
        .post(
            "/ograf/v1/renderers/1/target/graphicInstance/playAction",
            Some(
                json!({"renderTarget": {"layer": 5}, "graphicInstanceId": instance, "params": {}}),
            ),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    h.rig.settle().await;
    assert_eq!(h.rig.on_layer("1", 5).await.unwrap().current_step, Some(0));
    let by_layer =
        |layer: u32| Some(json!({"selector": {"by": "layer", "channel": "1", "layer": layer}}));
    // The strip shows "API: Basketball – Matchup" on layer 5 and nothing is selected.
    let s = h.get("/api/v1/playout").await;
    assert_eq!(s.body["channels"]["1"]["onAir"][0]["layer"], 5);
    assert!(
        s.body["channels"]["1"]["onAir"][0]["label"]
            .as_str()
            .unwrap()
            .starts_with("API: "),
        "{s:?}"
    );
    assert!(s.body["selected"].is_null());
    let r = h.post("/api/v1/rundown/next-step", by_layer(5)).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.body["channel"], "1");
    h.rig.settle().await;
    assert_eq!(h.rig.on_layer("1", 5).await.unwrap().current_step, Some(1));
    let r = h.post("/api/v1/rundown/take", by_layer(5)).await;
    assert_eq!(
        (r.status, r.title()),
        (422, "Choose an item to take, not a layer."),
        "{r:?}"
    );
    let r = h.post("/api/v1/rundown/out", by_layer(7)).await;
    assert_eq!(
        (r.status, r.title()),
        (409, "Nothing is on air on Channel 1 · Layer 7."),
        "{r:?}"
    );
    let r = h.post("/api/v1/rundown/out", by_layer(5)).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.body["channel"], "1");
    h.rig.settle().await;
    let s = h.get("/api/v1/playout").await;
    let selected_after = &s.body["selected"];
    assert!(
        selected_after.is_null(),
        "OUT by layer never selects: {s:?}"
    );
    assert!(
        s.body["channels"]["1"]["onAir"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["layer"] != 5 || e["phase"] != "playing"),
        "{s:?}"
    );
}
