//! S1 route round trips, including refusal paths and the frozen S1-links contracts.
use super::rig::*;
use serde_json::json;
type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
async fn frame(socket: &mut Socket, kind: &str) -> serde_json::Value {
    use futures_util::StreamExt;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while let Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text))) =
            socket.next().await
        {
            let frame: serde_json::Value = serde_json::from_str(&text).unwrap();
            if frame["kind"] == kind {
                return frame;
            }
        }
        panic!("event socket closed before {kind}");
    })
    .await
    .expect("bounded S1 event")
}
#[tokio::test(flavor = "multi_thread")]
async fn variable_events_snapshot_followers_delete_reset_and_show_switch_use_frozen_shapes() {
    let h = HttpRig::start().await;
    let leader = h
        .post(
            "/api/v1/variables",
            Some(
                json!({"name":"Game","type":"clock","direction":"down","resetValuesMs":[1200000]}),
            ),
        )
        .await;
    h.post("/api/v1/variables",Some(json!({"name":"Shot","type":"clock","direction":"down","resetValuesMs":[30000],"follows":leader.body["id"]}))).await;
    let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://{}/ws/events", h.addr()))
        .await
        .unwrap();
    let snap = frame(&mut socket, "snapshot").await;
    assert_eq!(snap["payload"]["variables"].as_array().unwrap().len(), 2);
    assert!(snap["payload"]["serverNow"]["utcUs"].is_i64());
    h.post("/api/v1/variables/game/start", None).await;
    let a = frame(&mut socket, "variableChanged").await;
    let b = frame(&mut socket, "variableChanged").await;
    assert_eq!(a["payload"]["id"], leader.body["id"]);
    assert!(b["rev"].as_u64().unwrap() > a["rev"].as_u64().unwrap());
    assert_eq!(a["payload"]["serverNow"], b["payload"]["serverNow"]);
    assert_eq!(
        a["payload"]["variable"]["anchorServerUs"],
        b["payload"]["variable"]["anchorServerUs"]
    );
    assert_eq!(b["payload"]["variable"]["running"], true);
    assert!(b["payload"]["variable"].get("anchorUtcMs").is_none());
    h.post("/api/v1/variables/game/stop", None).await;
    for _ in 0..2 {
        let stopped = frame(&mut socket, "variableChanged").await;
        assert_eq!(stopped["payload"]["variable"]["running"], false);
    }
    h.req("DELETE", "/api/v1/variables/game", None).await;
    let cleared = frame(&mut socket, "variableChanged").await;
    assert_eq!(
        cleared["payload"]["variable"]["follows"],
        serde_json::Value::Null
    );
    let deleted = frame(&mut socket, "variableDeleted").await;
    assert_eq!(
        deleted["payload"],
        json!({"id":leader.body["id"],"unlinked":[]})
    );
    h.post("/api/v1/variables/reset-all", None).await;
    let reset = frame(&mut socket, "variables").await;
    assert_eq!(reset["payload"]["variables"].as_array().unwrap().len(), 1);
    h.rig.handle.new_show("Next").await.unwrap();
    let opened = frame(&mut socket, "variables").await;
    assert_eq!(opened["payload"]["variables"], json!([]));
}
impl Reply {
    fn problem(&self, status: u16, title: &str) {
        assert_eq!(self.status, status, "{self:?}");
        assert!(self.is_problem(), "{self:?}");
        assert_eq!(self.title(), title);
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn variables_every_route_round_trip_and_plain_refusals() {
    let h = HttpRig::start().await;
    assert_eq!(
        h.get("/api/v1/variables").await.body["variables"],
        json!([])
    );
    let created = h
        .post(
            "/api/v1/variables",
            Some(json!({"name":"Home score","type":"number","start":0,"min":0,"max":999})),
        )
        .await;
    assert_eq!(created.status, 201, "{created:?}");
    assert_eq!(created.body["remoteName"], "home-score");
    assert_eq!(created.body["display"], "0");
    let r = h
        .post("/api/v1/variables/home-score/add", Some(json!({"by":1001})))
        .await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["value"], 999);
    assert_eq!(r.body["clamped"], true);
    assert_eq!(r.body["variable"]["display"], "999");
    let r = h
        .post(
            "/api/v1/variables/home-score/set",
            Some(json!({"value":1000})),
        )
        .await;
    r.problem(422, "Highest is 999");
    let r = h
        .post(
            "/api/v1/variables/home-score/set",
            Some(json!({"value":-1})),
        )
        .await;
    r.problem(422, "Lowest is 0");
    let r = h
        .post(
            "/api/v1/variables/home-score/set",
            Some(json!({"value":44})),
        )
        .await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["value"], 44);
    let r = h
        .req(
            "PATCH",
            "/api/v1/variables/home-score",
            Some(json!({"name":"Renamed","max":20})),
        )
        .await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["value"], 20);
    assert_eq!(r.body["remoteName"], "home-score");
    for (op, msg) in [
        ("start", "Start works on clocks only."),
        ("stop", "Stop works on clocks only."),
        ("reset", "Reset works on clocks only."),
    ] {
        h.post(
            &format!("/api/v1/variables/home-score/{op}"),
            Some(json!({})),
        )
        .await
        .problem(422, msg);
    }
    h.req(
        "PATCH",
        "/api/v1/variables/home-score",
        Some(json!({"remoteName":"reset-all"})),
    )
    .await
    .problem(422, "That remote name is reserved.");
    h.post(
        "/api/v1/variables",
        Some(json!({"name":"Period","type":"text","start":"1ST","quickValues":["2ND"]})),
    )
    .await;
    h.post("/api/v1/variables/period/add", Some(json!({"by":1})))
        .await
        .problem(422, "Add works on numbers only.");
    assert_eq!(
        h.post("/api/v1/variables/period/set", Some(json!({"value":"2ND"})))
            .await
            .body["value"],
        "2ND"
    );
    h.post(
        "/api/v1/variables",
        Some(json!({"name":"Visible","type":"yesNo","start":true})),
    )
    .await;
    assert_eq!(
        h.post(
            "/api/v1/variables/visible/set",
            Some(json!({"value":false}))
        )
        .await
        .body["display"],
        "No"
    );
    let game = h
        .post(
            "/api/v1/variables",
            Some(
                json!({"name":"Game","type":"clock","direction":"down","resetValuesMs":[1200000]}),
            ),
        )
        .await;
    assert_eq!(game.status, 201);
    let follower=h.post("/api/v1/variables",Some(json!({"name":"Shot","type":"clock","direction":"down","resetValuesMs":[30000,20000],"follows":game.body["id"]}))).await;
    assert_eq!(follower.status, 201);
    let start = h.post("/api/v1/variables/game/start", None).await;
    assert_eq!(start.status, 200);
    let start2 = h
        .post("/api/v1/variables/game/start", Some(json!({})))
        .await;
    assert_eq!(start.body["anchorServerUs"], start2.body["anchorServerUs"]);
    let reset = h
        .post("/api/v1/variables/shot/reset", Some(json!({"to":1})))
        .await;
    assert_eq!(reset.status, 200);
    assert_eq!(reset.body["valueMs"], 20000);
    assert_eq!(reset.body["running"], true);
    h.post("/api/v1/variables/shot/reset", Some(json!({"to":2})))
        .await
        .problem(422, "Choose a reset value from this clock.");
    for (input, ms) in [
        (json!("7:43"), 463000),
        (json!("42.3"), 42300),
        (json!({"ms":463000}), 463000),
        (json!(42.3), 42300),
    ] {
        let r = h
            .post("/api/v1/variables/game/set", Some(json!({"value":input})))
            .await;
        assert_eq!(r.status, 200);
        assert_eq!(r.body["valueMs"], ms);
        assert_eq!(r.body["running"], true);
        assert!(r.body.get("anchorUtcMs").is_none());
    }
    h.post("/api/v1/variables/game/set", Some(json!({"value":"bad"})))
        .await
        .problem(422, "Type a time like 7:43 or 42.3.");
    let stop = h.post("/api/v1/variables/game/stop", None).await;
    let stop2 = h.post("/api/v1/variables/game/stop", Some(json!({}))).await;
    assert_eq!(stop.body, stop2.body);
    assert_eq!(stop.body["running"], false);
    h.post("/api/v1/variables/game/start", None).await;
    let reset = h.post("/api/v1/variables/reset-all", None).await;
    assert_eq!(reset.status, 200);
    let vars = reset.body["variables"].as_array().unwrap();
    assert_eq!(vars[0]["value"], 0);
    assert_eq!(vars[1]["value"], "1ST");
    assert_eq!(vars[2]["value"], true);
    assert!(vars[3..].iter().all(|v| v["running"] == false));
    // No-show 409 cannot be reached: Playout::start always installs an Untitled show and
    // there is no close-show operation. Both production and this rig enforce that invariant.
    assert!(!h.rig.handle.snapshot().await.unwrap().show.name.is_empty());
    let r = h.req("DELETE", "/api/v1/variables/home-score", None).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body, json!({"id":created.body["id"],"unlinked":[]}));
    for (method, path, body) in [
        ("PATCH", "", Some(json!({"name":"X"}))),
        ("DELETE", "", None),
        ("POST", "/set", Some(json!({"value":1}))),
        ("POST", "/add", Some(json!({"by":1}))),
        ("POST", "/start", None),
        ("POST", "/stop", None),
        ("POST", "/reset", Some(json!({}))),
    ] {
        h.req(method, &format!("/api/v1/variables/home-score{path}"), body)
            .await
            .problem(404, "No variable home-score in this show.");
    }
    let bad=exchange(h.addr(),"POST /api/v1/variables HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 4\r\n\r\n",&[b"{bad"]).await.unwrap();
    bad.problem(400, "The request body isn't valid JSON.");
}
#[tokio::test(flavor = "multi_thread")]
async fn linked_delete_and_frozen_item_routes_are_501_without_changing_document() {
    let h = HttpRig::start().await;
    let v = h
        .post(
            "/api/v1/variables",
            Some(json!({"name":"Score","type":"number","start":0})),
        )
        .await;
    let mut show = h.rig.handle.document().await.unwrap();
    show.id = uuid::Uuid::now_v7();
    let item = h
        .rig
        .add(
            "I",
            &crate::playout::tests::rig::hash('a'),
            "1",
            1,
            json!({}),
        )
        .await;
    show.items = h.rig.handle.document().await.unwrap().items;
    std::sync::Arc::make_mut(&mut show.items[0]).links.insert(
        "score".into(),
        crate::show::ItemLink {
            variable_id: serde_json::from_value(v.body["id"].clone()).unwrap(),
            format: noplayout_datasource::LinkFormat::Identity,
        },
    );
    let path = h
        .rig
        .dir
        .join("shows")
        .join(format!("{}{}", show.id, crate::playout::SHOW_SUFFIX));
    std::fs::write(path, serde_json::to_vec(&show).unwrap()).unwrap();
    h.rig.handle.open_show(show.id).await.unwrap();
    h.req("DELETE", "/api/v1/variables/score", None)
        .await
        .problem(
            501,
            "Deleting a linked variable arrives with linked fields.",
        );
    h.req(
        "PATCH",
        "/api/v1/variables/score",
        Some(json!({"type":"text","start":"x"})),
    )
    .await
    .problem(422, "Make a new variable instead");
    let before = h.rig.handle.document().await.unwrap();
    for (method, suffix, body) in [
        (
            "PUT",
            "links/score",
            Some(json!({"variableId":v.body["id"]})),
        ),
        ("DELETE", "links/score", None),
        (
            "PUT",
            "hidden-actions",
            Some(json!({"actionIds":["addPoints"]})),
        ),
    ] {
        h.req(
            method,
            &format!("/api/v1/rundown/items/{item}/{suffix}"),
            body,
        )
        .await
        .problem(501, "Not implemented until linked fields (S1-links)");
    }
    assert_eq!(h.rig.handle.document().await.unwrap(), before);
}
#[tokio::test(flavor = "multi_thread")]
async fn variable_responses_validate_against_their_openapi_schema() {
    let h = HttpRig::start().await;
    let doc = h.get("/api/openapi.json").await.body;
    for draft in [
        json!({"name":"N","type":"number","start":0}),
        json!({"name":"T","type":"text","start":"x"}),
        json!({"name":"B","type":"yesNo","start":false}),
        json!({"name":"C","type":"clock","direction":"up","resetValuesMs":[0]}),
    ] {
        let response = h.post("/api/v1/variables", Some(draft.clone())).await;
        assert_eq!(response.status, 201);
        for (name, value) in [("VariableView", response.body), ("VariableDraft", draft)] {
            let mut schema = doc.clone();
            schema["$ref"] = json!(format!("#/components/schemas/{name}"));
            let validator = jsonschema::validator_for(&schema).unwrap();
            assert!(
                validator.is_valid(&value),
                "{name}: {:?}",
                validator
                    .iter_errors(&value)
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
            );
        }
    }
    let mut schema = doc;
    schema["$ref"] = json!("#/components/schemas/VariablesResponse");
    assert!(
        jsonschema::validator_for(&schema)
            .unwrap()
            .is_valid(&h.get("/api/v1/variables").await.body)
    );
}
