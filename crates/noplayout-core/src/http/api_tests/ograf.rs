//! OGraf Server API conformance (ADR 0126, package decision 4): (a) the vendored YAML's hash
//! matches the JSON conversion, (b) every path + method of the spec is served by our router,
//! (c) every fixture-able happy path's live response validates against the spec's response
//! schema (`$ref`s resolved within the document and to the vendored JSON schemas), against the
//! real engine router over the playout service with a fake page and the Basketball fixture
//! through the real library. Plus the spec deviations ADR 0126 records (O13, delete 409, 550).

use super::rig::*;
use jsonschema::{Retrieve, Uri};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn spec_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/ograf/v1/specification")
}

fn spec() -> Value {
    serde_json::from_slice(&std::fs::read(spec_dir().join("open-api/server-api.json")).unwrap())
        .unwrap()
}

/// (a) The YAML is the source; the JSON must have been generated from these exact bytes.
#[test]
fn server_api_json_matches_the_vendored_yaml() {
    let yaml = std::fs::read(spec_dir().join("open-api/server-api.yaml")).unwrap();
    let digest: String = Sha256::digest(&yaml)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let recorded =
        std::fs::read_to_string(spec_dir().join("open-api/server-api.json.sha256")).unwrap();
    assert_eq!(
        digest,
        recorded.trim(),
        "server-api.yaml changed: regenerate server-api.json (third_party/ograf/v1/specification/open-api/README.md)"
    );
    let doc = spec();
    assert_eq!(doc["openapi"], "3.0.3");
    assert_eq!(doc["info"]["version"], "1.0.0");
    assert_eq!(doc["paths"].as_object().unwrap().len(), 14);
}

/// Resolves the spec's `$ref`s offline: `../json-schemas/…` beside the OpenAPI file and the
/// canonical `https://ograf.ebu.io/v1/specification/json-schemas/…` ids, both to the vendored
/// files.
struct SpecRetriever;
impl Retrieve for SpecRetriever {
    fn retrieve(
        &self,
        uri: &Uri<String>,
    ) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        let uri = uri.as_str();
        let rel = uri
            .strip_prefix("noplayout-spec:/json-schemas/")
            .or_else(|| uri.strip_prefix("https://ograf.ebu.io/v1/specification/json-schemas/"))
            .ok_or_else(|| format!("not vendored: {uri}"))?;
        let rel = rel.split('#').next().unwrap_or(rel);
        let bytes = std::fs::read(spec_dir().join("json-schemas").join(rel))?;
        Ok(serde_json::from_slice(&bytes)?)
    }
}

struct Spec(Value);
impl Spec {
    fn operation(&self, path: &str, method: &str) -> &Value {
        &self.0["paths"][path][method]
    }
    fn response_schema(&self, path: &str, method: &str, status: u16) -> Option<Value> {
        self.operation(path, method)["responses"][status.to_string()]["content"]["application/json"]
            ["schema"]
            .as_object()
            .map(|s| Value::Object(s.clone()))
    }
    /// Validate `instance` against a schema fragment of the document.
    fn validate(&self, schema: Value, instance: &Value) -> Result<(), String> {
        let mut root = schema;
        root["$id"] = json!("noplayout-spec:/open-api/server-api.json");
        root["components"] = self.0["components"].clone();
        let validator = jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .with_retriever(SpecRetriever)
            .build(&root)
            .map_err(|e| format!("schema does not compile: {e}"))?;
        let errors: Vec<String> = validator
            .iter_errors(instance)
            .map(|e| format!("{}: {e}", e.instance_path()))
            .collect();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("\n"))
        }
    }
    fn check(&self, path: &str, method: &str, reply: &Reply, status: u16) {
        assert_eq!(reply.status, status, "{method} {path}: {reply:?}");
        let schema = self
            .response_schema(path, method, status)
            .unwrap_or_else(|| panic!("{method} {path} has no {status} schema"));
        if let Err(e) = self.validate(schema, &reply.body) {
            panic!(
                "{method} {path} {status} body does not match the spec:\n{e}\nbody: {}",
                reply.body
            );
        }
    }
}

/// (b) and (c): the router serves every spec path, and the happy paths match the schemas.
#[tokio::test(flavor = "multi_thread")]
async fn every_spec_path_is_served_and_happy_paths_match_the_schemas() {
    let spec = Spec(spec());
    let h = HttpRig::with_library().await;
    let base = "/ograf/v1";
    let at = |p: &str| format!("{base}{p}");

    // Server info and graphics.
    let r = h.get(&at("/")).await;
    spec.check("/", "get", &r, 200);
    assert_eq!(r.body["name"], "noPlayout");
    let r = h.get(&at("/graphics")).await;
    spec.check("/graphics", "get", &r, 200);
    let graphics = r.body["graphics"].as_array().unwrap();
    assert_eq!(graphics.len(), 4);
    let scorebug = graphics
        .iter()
        .find(|g| g["name"] == "Basketball – Scorebug")
        .unwrap();
    let scorebug_id = scorebug["id"].as_str().unwrap().to_owned();
    assert!(
        uuid::Uuid::parse_str(&scorebug_id).is_ok(),
        "the library's stable id"
    );
    assert!(
        scorebug["thumbnails"]
            .as_array()
            .is_some_and(|t| t.len() == 2)
    );
    let r = h.get(&at(&format!("/graphics/{scorebug_id}"))).await;
    spec.check("/graphics/{graphicId}", "get", &r, 200);
    // O13: the spec requires `manifest` but lists `metadata`: both are present (ADR 0026).
    assert_eq!(r.body["graphic"]["id"], "bball-scorebug");
    assert_eq!(r.body["manifest"], r.body["graphic"]);
    assert!(
        r.body["metadata"]["createdAt"]
            .as_str()
            .unwrap()
            .ends_with('Z')
    );
    let r = h
        .get(&at(&format!("/graphics/{}", uuid::Uuid::now_v7())))
        .await;
    spec.check("/graphics/{graphicId}", "get", &r, 404);
    assert!(r.is_problem());
    let r = h
        .get(&at(&format!(
            "/graphics/{scorebug_id}/thumbnail?file=thumbnail-small.png"
        )))
        .await;
    assert_eq!(r.status, 200, "{}", r.headers);
    assert!(r.header("content-type").as_deref() == Some("image/png"));
    let r = h
        .get(&at(&format!("/graphics/{scorebug_id}/thumbnail")))
        .await;
    spec.check("/graphics/{graphicId}/thumbnail", "get", &r, 400);
    let r = h
        .get(&at(&format!(
            "/graphics/{scorebug_id}/thumbnail?file=../x.png"
        )))
        .await;
    spec.check("/graphics/{graphicId}/thumbnail", "get", &r, 404);

    // Renderers = channels.
    let r = h.get(&at("/renderers")).await;
    spec.check("/renderers", "get", &r, 200);
    assert_eq!(ids_of(&r, "renderers"), vec!["1", "2"]);
    let r = h.get(&at("/renderers/1")).await;
    spec.check("/renderers/{rendererId}", "get", &r, 200);
    let renderer = &r.body["renderer"];
    assert_eq!(renderer["renderTargets"].as_array().unwrap().len(), 10);
    assert_eq!(
        renderer["renderTargets"][2]["renderTarget"],
        json!({"layer": 3})
    );
    assert!(["OK", "WARNING", "ERROR"].contains(&renderer["status"]["status"].as_str().unwrap()));
    let r = h.get(&at("/renderers/9")).await;
    spec.check("/renderers/{rendererId}", "get", &r, 404);
    let r = h
        .get(&at(
            "/renderers/1/target?renderTarget=%7B%22layer%22%3A3%7D",
        ))
        .await;
    spec.check("/renderers/{rendererId}/target", "get", &r, 200);
    assert_eq!(r.body["renderTarget"], json!({"layer": 3}));
    let r = h
        .get(&at(
            "/renderers/1/target?renderTarget=%7B%22layer%22%3A999%7D",
        ))
        .await;
    spec.check("/renderers/{rendererId}/target", "get", &r, 404);
    let r = h
        .post(
            &at("/renderers/1/customActions/shake-it"),
            Some(json!({"payload": {}})),
        )
        .await;
    spec.check(
        "/renderers/{rendererId}/customActions/{customActionId}",
        "post",
        &r,
        404,
    );

    // Graphic instances: load → play → update → custom action → stop → clear.
    let load = "/renderers/{rendererId}/target/graphicInstance/load";
    let r = h
        .post(
            &at("/renderers/1/target/graphicInstance/load"),
            Some(json!({"renderTarget": {"layer": 1}, "graphicId": scorebug_id, "params": {"data": {"homeScore": 0}}})),
        )
        .await;
    spec.check(load, "post", &r, 200);
    assert_eq!(r.body["statusCode"], 200);
    let instance = r.body["graphicInstanceId"].as_str().unwrap().to_owned();
    h.rig.settle().await;
    // The instance shows on the renderer's target with the library's graphic id and on the
    // strip as "API: <graphic name>".
    let r = h.get(&at("/renderers/1")).await;
    spec.check("/renderers/{rendererId}", "get", &r, 200);
    let gi = &r.body["renderer"]["renderTargets"][0]["graphicInstances"][0];
    assert_eq!(gi["graphicInstanceId"], instance);
    assert_eq!(gi["graphic"]["id"], scorebug_id);
    assert_eq!(gi["graphic"]["name"], "Basketball – Scorebug");
    let snap = h.rig.handle.snapshot().await.unwrap();
    assert_eq!(
        snap.channels["1"].on_air[0].label,
        "API: Basketball – Scorebug"
    );
    // Reserved and out-of-range layers, and a layer above the channel's count (ADR 0126 §4),
    // are "No RenderTarget found".
    for layer in [0, 11, 999, 1000] {
        let r = h
            .post(
                &at("/renderers/1/target/graphicInstance/load"),
                Some(json!({"renderTarget": {"layer": layer}, "graphicId": scorebug_id, "params": {"data": {}}})),
            )
            .await;
        spec.check(load, "post", &r, 404);
    }
    let r = h
        .post(
            &at("/renderers/1/target/graphicInstance/load"),
            Some(json!({"renderTarget": {"layer": 2}, "graphicId": uuid::Uuid::now_v7(), "params": {"data": {}}})),
        )
        .await;
    spec.check(load, "post", &r, 404);
    let r = h
        .post(
            &at("/renderers/1/target/graphicInstance/load"),
            Some(json!({"renderTarget": {"layer": 2}})),
        )
        .await;
    assert_eq!(r.status, 422, "{r:?}");

    let target = json!({"layer": 1});
    let play = "/renderers/{rendererId}/target/graphicInstance/playAction";
    let r = h
        .post(
            &at("/renderers/1/target/graphicInstance/playAction"),
            Some(json!({"renderTarget": target, "graphicInstanceId": instance, "params": {}})),
        )
        .await;
    spec.check(play, "post", &r, 200);
    assert_eq!(r.body["currentStep"], 0);
    h.rig.settle().await;
    let r = h
        .post(
            &at("/renderers/1/target/graphicInstance/playAction"),
            Some(json!({"renderTarget": target, "graphicInstanceId": "graphic-instance-x", "params": {}})),
        )
        .await;
    spec.check(play, "post", &r, 404);
    let update = "/renderers/{rendererId}/target/graphicInstance/updateAction";
    let r = h
        .post(
            &at("/renderers/1/target/graphicInstance/updateAction"),
            Some(json!({"renderTarget": target, "graphicInstanceId": instance, "params": {"data": {"homeScore": 10}}})),
        )
        .await;
    spec.check(update, "post", &r, 200);
    h.rig.settle().await;
    assert_eq!(
        h.rig.page("1").instance_on(1).unwrap().data["homeScore"],
        10
    );
    let custom = "/renderers/{rendererId}/target/graphicInstance/customActions/{customActionId}";
    let r = h
        .post(
            &at("/renderers/1/target/graphicInstance/customActions/addPoints"),
            Some(json!({"renderTarget": target, "graphicInstanceId": instance, "params": {"payload": {"team": "home", "points": 3}}})),
        )
        .await;
    spec.check(custom, "post", &r, 200);
    h.rig.settle().await;
    assert_eq!(
        h.rig.page("1").instance_on(1).unwrap().data["homeScore"],
        13
    );
    let r = h
        .post(
            &at("/renderers/1/target/graphicInstance/customActions/addPoints"),
            Some(json!({"renderTarget": target, "graphicInstanceId": instance, "params": {"payload": {"team": "nobody", "points": 99}}})),
        )
        .await;
    assert_eq!(r.status, 422, "{r:?}");
    // The graphic is in use: delete is refused (ADR 0126), force or not.
    let r = h
        .req(
            "DELETE",
            &at(&format!("/graphics/{scorebug_id}?force=true")),
            None,
        )
        .await;
    assert_eq!(r.status, 409, "{r:?}");
    assert!(r.is_problem());
    let stop = "/renderers/{rendererId}/target/graphicInstance/stopAction";
    let r = h
        .post(
            &at("/renderers/1/target/graphicInstance/stopAction"),
            Some(json!({"renderTarget": target, "graphicInstanceId": instance, "params": {"skipAnimation": true}})),
        )
        .await;
    spec.check(stop, "post", &r, 200);
    h.rig.settle().await;
    // Clear by filter, then the (now empty) renderer with no filters.
    let clear = "/renderers/{rendererId}/target/graphicInstance/clear";
    let r = h
        .req(
            "PUT",
            &at("/renderers/1/target/graphicInstance/clear"),
            Some(json!({"filters": [{"graphicInstanceId": instance}]})),
        )
        .await;
    spec.check(clear, "put", &r, 200);
    assert_eq!(r.body["graphicInstances"][0]["graphicInstanceId"], instance);
    assert_eq!(
        r.body["graphicInstances"][0]["renderTarget"],
        json!({"layer": 1})
    );
    h.rig.settle().await;
    assert!(h.rig.wait_gone("1", 1).await);
    let r = h
        .req(
            "PUT",
            &at("/renderers/1/target/graphicInstance/clear"),
            Some(json!({"filters": []})),
        )
        .await;
    spec.check(clear, "put", &r, 200);
    assert_eq!(r.body["graphicInstances"].as_array().unwrap().len(), 0);
    // Nothing uses the graphic now: delete removes it and the rundown-free library forgets it.
    let r = h
        .req("DELETE", &at(&format!("/graphics/{scorebug_id}")), None)
        .await;
    spec.check("/graphics/{graphicId}", "delete", &r, 200);
    let r = h.get(&at(&format!("/graphics/{scorebug_id}"))).await;
    spec.check("/graphics/{graphicId}", "get", &r, 404);
    let r = h
        .req("DELETE", &at(&format!("/graphics/{scorebug_id}")), None)
        .await;
    spec.check("/graphics/{graphicId}", "delete", &r, 404);

    // (b) The walk: every path + method in the spec is routed (never axum's bare 404/405).
    let mut walked = 0;
    for (path, item) in spec.0["paths"].as_object().unwrap() {
        for (method, _) in item.as_object().unwrap() {
            let concrete = path
                .replace("{graphicId}", &scorebug_id)
                .replace("{rendererId}", "1")
                .replace("{customActionId}", "addPoints");
            let body = match method.as_str() {
                "post" | "put" => Some(json!({})),
                _ => None,
            };
            let r = h.req(&method.to_uppercase(), &at(&concrete), body).await;
            assert_ne!(r.status, 405, "{method} {path} not routed");
            assert!(
                r.status < 400 || r.is_problem(),
                "{method} {path}: not routed or not a problem+json error: {r:?}"
            );
            assert!(
                crate::http::ograf::PATHS
                    .iter()
                    .any(|(m, p)| m == method && p == path),
                "{method} {path} missing from ograf::PATHS"
            );
            walked += 1;
        }
    }
    assert_eq!(walked, crate::http::ograf::PATHS.len());
}

/// 550: the graphic's own method failed (its result status ≥ 400); 500: no result in time;
/// 202 while the renderer is restarting (ADR 0125 §1, ADR 0126).
#[tokio::test]
async fn instance_responses_map_the_result_statuses() {
    use crate::hostbus::state::Dispatched;
    use crate::hostbus::wire::PageResult;
    use crate::playout::{ActionOutcome, RendererState};
    let outcome = |renderer, result: Option<PageResult>| {
        let (tx, rx) = tokio::sync::oneshot::channel();
        if let Some(r) = result {
            tx.send(r).unwrap();
        } else {
            drop(tx);
        }
        ActionOutcome {
            channel: "1".into(),
            dispatched: Dispatched {
                seq: 7,
                instance_id: "i-1".into(),
                generation: 1,
                slot: None,
            },
            renderer,
            result: rx,
        }
    };
    let result = |status_code: u16| PageResult {
        seq: 7,
        instance_id: "i-1".into(),
        generation: 1,
        status_code,
        status_message: Some("because".into()),
        current_step: Some(2),
        payload: None,
        replay: false,
    };
    let body = |r: axum::response::Response| async {
        let status = r.status().as_u16();
        let ct = r
            .headers()
            .get("content-type")
            .map(|v| v.to_str().unwrap().to_owned());
        let bytes = axum::body::to_bytes(r.into_body(), 1 << 16).await.unwrap();
        (status, ct, serde_json::from_slice::<Value>(&bytes).unwrap())
    };
    let (s, _, v) = body(
        crate::http::ograf::instance_response(outcome(RendererState::Active, Some(result(200))))
            .await,
    )
    .await;
    assert_eq!(
        (s, v["statusCode"].as_u64(), v["currentStep"].as_u64()),
        (200, Some(200), Some(2))
    );
    assert_eq!(v["graphicInstanceId"], "i-1");
    let (s, ct, v) = body(
        crate::http::ograf::instance_response(outcome(RendererState::Active, Some(result(500))))
            .await,
    )
    .await;
    assert_eq!(s, 550);
    assert_eq!(ct.as_deref(), Some("application/problem+json"));
    assert_eq!(v["statusCode"], 500);
    assert_eq!(v["detail"], "because");
    assert_eq!(v["graphicInstanceId"], "i-1");
    let (s, _, v) =
        body(crate::http::ograf::instance_response(outcome(RendererState::Restarting, None)).await)
            .await;
    assert_eq!((s, v["renderer"].as_str()), (202, Some("restarting")));
    let (s, _, v) =
        body(crate::http::ograf::instance_response(outcome(RendererState::Active, None)).await)
            .await;
    assert_eq!(
        (s, v["title"].as_str()),
        (500, Some("The graphic didn't answer in time."))
    );
}

/// Decision 15 (D1 review round): the instance ops pass the `graphicInstanceId` and generation
/// the route saw on the layer; a re-take between that look-up and the dispatch is refused
/// (404, D1's text) and nothing reaches the page, instead of acting on the new instance.
#[tokio::test(flavor = "multi_thread")]
async fn a_re_take_between_the_snapshot_and_the_call_is_refused() {
    use crate::http::problem::ApiProblem;
    use crate::playout::ErrorKind;
    let h = HttpRig::with_library().await;
    let graphics = h.get("/ograf/v1/graphics").await;
    let scorebug_id = graphics.body["graphics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["name"] == "Basketball – Scorebug")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let load = "/ograf/v1/renderers/1/target/graphicInstance/load";
    let load_body =
        json!({"renderTarget": {"layer": 1}, "graphicId": scorebug_id, "params": {"data": {}}});
    let r = h.post(load, Some(load_body.clone())).await;
    assert_eq!(r.status, 200, "{r:?}");
    let stale = r.body["graphicInstanceId"].as_str().unwrap().to_owned();
    h.rig.settle().await;

    // The route's own look-up, exactly as the action handlers do it before dispatching.
    let c = crate::http::ograf::channel(&h.state, "1").await.unwrap();
    let (layer, expect) = crate::http::ograf::target_instance(
        &h.state,
        &c,
        &json!({"renderTarget": {"layer": 1}, "graphicInstanceId": stale}),
    )
    .await
    .unwrap();
    assert_eq!(layer, 1);
    assert_eq!(
        expect.as_ref().map(|(id, _)| id.as_str()),
        Some(stale.as_str())
    );

    // A re-take lands on the layer in between.
    let r = h.post(load, Some(load_body)).await;
    assert_eq!(r.status, 200, "{r:?}");
    let fresh = r.body["graphicInstanceId"].as_str().unwrap().to_owned();
    assert_ne!(fresh, stale);
    h.rig.settle().await;
    let sent = h.rig.page("1").methods().len();

    let e = h
        .rig
        .handle
        .instance_play("1", layer, None, None, false, expect)
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (
            ErrorKind::NotFound,
            "That graphic instance is no longer on air."
        )
    );
    let p = ApiProblem::from(e);
    assert_eq!(
        (p.status, p.title.as_str()),
        (404, "That graphic instance is no longer on air.")
    );
    h.rig.settle().await;
    assert_eq!(h.rig.page("1").methods().len(), sent, "nothing was sent");
    assert_eq!(
        h.rig.page("1").instance_on(1).unwrap().step,
        None,
        "the new instance was not played"
    );

    // Over HTTP the stale id is refused the same way, nothing sent.
    for path in [
        "/ograf/v1/renderers/1/target/graphicInstance/playAction",
        "/ograf/v1/renderers/1/target/graphicInstance/stopAction",
        "/ograf/v1/renderers/1/target/graphicInstance/updateAction",
        "/ograf/v1/renderers/1/target/graphicInstance/customActions/addPoints",
    ] {
        let r = h
            .post(
                path,
                Some(
                    json!({"renderTarget": {"layer": 1}, "graphicInstanceId": stale,
                    "params": {"data": {}, "payload": {"team": "home", "points": 1}}}),
                ),
            )
            .await;
        assert_eq!(r.status, 404, "{path}: {r:?}");
    }
    h.rig.settle().await;
    assert_eq!(h.rig.page("1").methods().len(), sent, "nothing was sent");
    // The fresh instance still answers.
    let r = h
        .post(
            "/ograf/v1/renderers/1/target/graphicInstance/playAction",
            Some(json!({"renderTarget": {"layer": 1}, "graphicInstanceId": fresh, "params": {}})),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
}

/// Review R-E finding 5: the library index lives in memory. A load through the actor (its
/// `graphicId` is the library id) scans no directory, and listing a renderer with on-air
/// instances reads the index from memory, once.
#[tokio::test(flavor = "multi_thread")]
async fn ograf_load_and_renderer_listing_scan_no_library_directory() {
    let h = HttpRig::with_library().await;
    let library = h.state.library.clone().unwrap();
    let r = h.get("/ograf/v1/graphics").await;
    let ids: Vec<String> = ids_of(&r, "graphics");
    assert_eq!(ids.len(), 4);
    let scans = library.index_scans();
    for (layer, id) in ids.iter().enumerate() {
        let r = h
            .post(
                "/ograf/v1/renderers/1/target/graphicInstance/load",
                Some(json!({"renderTarget": {"layer": layer + 1}, "graphicId": id, "params": {"data": {}}})),
            )
            .await;
        assert_eq!(r.status, 200, "{r:?}");
    }
    h.rig.settle().await;
    assert_eq!(library.index_scans(), scans, "a load scanned the library");
    let r = h.get("/ograf/v1/renderers/1").await;
    assert_eq!(r.status, 200);
    let occupied = r.body["renderer"]["renderTargets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| !t["graphicInstances"].as_array().unwrap().is_empty())
        .count();
    assert_eq!(occupied, 4);
    assert_eq!(
        library.index_scans(),
        scans,
        "the listing scanned the library"
    );
    // An import still reconciles the index against the directories (one scan).
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/basketball-ograf-package");
    library
        .import_folder(&fixtures.join("bball-scorebug"))
        .unwrap();
    assert_eq!(library.index_scans(), scans + 1);
}
