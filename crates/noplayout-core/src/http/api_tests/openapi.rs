//! OpenAPI completeness (ADR 0027, ADR 0125 §6): every PLAN §2.9.2 M4 route is documented,
//! every documented `/api/v1` path + method is served, `/api/docs` renders, data-source routes
//! are absent (M4.5).

use super::rig::*;
use serde_json::json;

/// PLAN §2.9.2 for M4 (data sources are M4.5) plus the D-032 (b) route and this package's
/// item/show/restore routes.
const EXPECTED: &[(&str, &str)] = &[
    ("get", "/api/v1/variables"),
    ("post", "/api/v1/variables"),
    ("patch", "/api/v1/variables/{remoteName}"),
    ("delete", "/api/v1/variables/{remoteName}"),
    ("post", "/api/v1/variables/{remoteName}/set"),
    ("post", "/api/v1/variables/{remoteName}/add"),
    ("post", "/api/v1/variables/{remoteName}/start"),
    ("post", "/api/v1/variables/{remoteName}/stop"),
    ("post", "/api/v1/variables/{remoteName}/reset"),
    ("post", "/api/v1/variables/reset-all"),
    ("put", "/api/v1/rundown/items/{itemId}/links/{fieldKey}"),
    ("delete", "/api/v1/rundown/items/{itemId}/links/{fieldKey}"),
    ("put", "/api/v1/rundown/items/{itemId}/hidden-actions"),
    ("get", "/api/v1/rundown/media"),
    ("post", "/api/v1/rundown/media/refresh"),
    ("post", "/api/v1/rundown/media/use-previous"),
    ("post", "/api/v1/media/lan-hosts"),
    ("delete", "/api/v1/media/lan-hosts/{host}"),
    ("post", "/api/v1/rundown/take"),
    ("post", "/api/v1/rundown/next-step"),
    ("post", "/api/v1/rundown/take-and-advance"),
    ("post", "/api/v1/rundown/out"),
    ("post", "/api/v1/rundown/clear-layer"),
    ("post", "/api/v1/rundown/clear-all"),
    ("post", "/api/v1/rundown/items/{itemId}/cue"),
    ("patch", "/api/v1/rundown/items/{itemId}/data"),
    ("post", "/api/v1/rundown/items/{itemId}/update-now"),
    ("post", "/api/v1/rundown/items/{itemId}/discard-pending"),
    ("post", "/api/v1/rundown/items/{itemId}/action/{actionId}"),
    ("post", "/api/v1/rundown/edits"),
    ("post", "/api/v1/rundown/renumber/preview"),
    ("post", "/api/v1/rundown/undo"),
    ("post", "/api/v1/rundown/redo"),
    ("get", "/api/v1/rundown"),
    ("get", "/api/v1/playout"),
    ("get", "/api/v1/takeid/{n}"),
    ("post", "/api/v1/takeid/{n}/cue"),
    ("post", "/api/v1/takeid/{n}/take"),
    ("post", "/api/v1/takeid/{n}/next-step"),
    ("post", "/api/v1/takeid/{n}/out"),
    ("post", "/api/v1/takeid/{n}/action/{actionId}"),
    ("post", "/api/v1/library/import"),
    ("get", "/api/v1/library"),
    ("get", "/api/v1/library/{graphicId}"),
    ("delete", "/api/v1/library/{graphicId}"),
    ("get", "/api/v1/shows"),
    ("post", "/api/v1/shows"),
    ("post", "/api/v1/shows/{showId}/open"),
    ("post", "/api/v1/shows/save"),
    ("post", "/api/v1/shows/save-as"),
    ("post", "/api/v1/shows/rename"),
    ("get", "/api/v1/settings"),
    ("put", "/api/v1/settings"),
    ("post", "/api/v1/settings/reapply"),
    ("post", "/api/v1/settings/replace-newer"),
    ("get", "/api/v1/health"),
    ("get", "/api/v1/diagnostics"),
    ("post", "/api/v1/outputs/test-pattern"),
    ("post", "/api/v1/outputs/ndi/check"),
    ("get", "/api/v1/restore"),
    ("post", "/api/v1/restore"),
    ("post", "/api/v1/token/rotate"),
    ("post", "/api/v1/internal/shutdown"),
    ("post", "/api/v1/internal/ctl"),
    ("get", "/ws/events"),
];

#[tokio::test(flavor = "multi_thread")]
async fn openapi_documents_every_route_and_the_router_serves_each_documented_one() {
    let h = HttpRig::start().await;
    let doc = h.get("/api/openapi.json").await;
    assert_eq!(doc.status, 200, "{doc:?}");
    assert_eq!(doc.body["info"]["title"], "noPlayout API");
    assert_eq!(doc.body["info"]["version"], env!("CARGO_PKG_VERSION"));
    let paths = doc.body["paths"].as_object().unwrap();
    for (method, path) in EXPECTED {
        assert!(
            paths.get(*path).is_some_and(|p| p.get(*method).is_some()),
            "{method} {path} missing from /api/openapi.json"
        );
    }
    assert!(doc.body["components"]["schemas"]["ApiProblem"].is_object());
    assert!(doc.body["components"]["schemas"]["EventFrame"].is_object());
    assert!(doc.body["components"]["schemas"]["ListenerStatus"].is_object());
    // Nothing documented for M4.5 data sources.
    assert!(paths.keys().all(|p| !p.contains("datasources")));

    // Every documented /api/v1 route answers: never axum's bare 404 or a 405.
    let item = uuid::Uuid::now_v7().to_string();
    for (path, methods) in paths {
        if !path.starts_with("/api/v1") {
            continue;
        }
        for method in methods.as_object().unwrap().keys() {
            let concrete = path
                .replace("{n}", "1")
                .replace("{itemId}", &item)
                .replace("{showId}", &item)
                .replace("{graphicId}", &item)
                .replace("{actionId}", "x");
            let body = match method.as_str() {
                "post" | "put" | "patch" => Some(json!({})),
                _ => None,
            };
            let r = if path == "/api/v1/library/import" {
                let (ct, bytes) = multipart("x.zip", b"not a zip");
                request_raw(h.addr(), "POST", &concrete, &ct, &bytes).await
            } else {
                h.req(&method.to_uppercase(), &concrete, body).await
            };
            assert_ne!(r.status, 405, "{method} {path}");
            assert!(
                r.status < 400
                    || r.is_problem()
                    || path.starts_with("/api/v1/internal/")
                    || path.starts_with("/api/v1/outputs/"),
                "{method} {path}: {r:?}"
            );
            if r.status == 404 {
                assert!(
                    r.is_problem(),
                    "{method} {path} fell through the router: {r:?}"
                );
            }
        }
    }
    let docs = h.get("/api/docs").await;
    assert_eq!(docs.status, 200);
    assert!(
        docs.header("content-type")
            .is_some_and(|c| c.starts_with("text/html"))
    );
    assert!(docs.raw.contains("noPlayout API"));
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_schema_accepts_null_lan_paths_and_full_loopback_paths() {
    let h = HttpRig::start().await;
    let mut doc = h.get("/api/openapi.json").await.body;
    assert_eq!(
        doc["paths"]["/api/v1/settings"]["get"]["responses"]["200"]["content"]["application/json"]
            ["schema"]["$ref"],
        "#/components/schemas/SettingsResponse"
    );
    doc["$ref"] = json!("#/components/schemas/SettingsResponse");
    let validator = jsonschema::validator_for(&doc).unwrap();
    let data = std::path::Path::new("/outside-home/playout");
    for loopback in [false, true] {
        let body = crate::settings::snapshot_for_peer(&h.settings.snapshot(), loopback, Some(data));
        assert!(validator.is_valid(&body));
    }
    let mut invalid = crate::settings::snapshot_for_peer(&h.settings.snapshot(), false, Some(data));
    invalid["status"]["paths"] = json!(42);
    assert!(
        !validator.is_valid(&invalid),
        "paths must be an object or null"
    );
}

/// D7/D16: new client fields are documented as required structural wire fields.
#[tokio::test(flavor = "multi_thread")]
async fn ui_fix_order_and_degraded_channel_fields_are_in_the_live_openapi() {
    let h = HttpRig::start().await;
    let doc = h.get("/api/openapi.json").await.body;
    let schemas = &doc["components"]["schemas"];
    assert_eq!(
        schemas["OnAirEntry"]["properties"]["takeSeq"]["format"],
        "int64"
    );
    assert!(
        schemas["OnAirEntry"]["required"]
            .as_array()
            .unwrap()
            .contains(&json!("takeSeq"))
    );
    assert!(
        schemas["Degraded"]["required"]
            .as_array()
            .expect("structured degraded schema")
            .contains(&json!("channelId"))
    );
    assert_eq!(
        schemas["SettingsPeerStatus"]["properties"]["degraded"]["items"]["$ref"],
        "#/components/schemas/Degraded"
    );
}

/// Route/freshness guard only; field compatibility needs live response/schema tests too.
/// The UI's route guard (`web/ui/lib/routes.test.ts`, ADR 0129) reads a committed copy of
/// the document at `web/ui/lib/__fixtures__/openapi.json`, so a route the client spells
/// that the engine no longer serves fails `npm test`. This test fails when that copy is
/// stale; `NOPLAYOUT_WRITE_OPENAPI=1 cargo test -p noplayout-core openapi_snapshot` rewrites it.
#[tokio::test(flavor = "multi_thread")]
async fn openapi_snapshot_matches_the_committed_fixture() {
    let h = HttpRig::start().await;
    let doc = h.get("/api/openapi.json").await;
    assert_eq!(doc.status, 200, "{doc:?}");
    let current = format!("{}\n", serde_json::to_string_pretty(&doc.body).unwrap());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/ui/lib/__fixtures__/openapi.json");
    if std::env::var_os("NOPLAYOUT_WRITE_OPENAPI").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &current).unwrap();
        return;
    }
    assert!(
        std::fs::read_to_string(path).unwrap_or_default() == current,
        "OpenAPI fixture stale: NOPLAYOUT_WRITE_OPENAPI=1 cargo test -p noplayout-core openapi_snapshot"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn listener_schema_uses_the_live_serde_field_names() {
    let h = HttpRig::start().await;
    let doc = h.get("/api/openapi.json").await.body;
    let schema = &doc["components"]["schemas"]["ListenerStatus"];
    let value = serde_json::to_value(crate::http::ListenerStatus::Failed {
        port: 8686,
        scope: crate::settings::Scope::Anyone,
        reason: "Port 8686 is already used by another program.".into(),
        suggested_port: Some(8687),
    })
    .unwrap();
    let failed = schema["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|variant| variant["properties"]["state"]["enum"] == json!(["failed"]))
        .unwrap();
    for field in value.as_object().unwrap().keys() {
        assert!(
            failed["properties"].get(field).is_some(),
            "missing wire field {field}"
        );
    }
    assert!(failed["properties"].get("suggested_port").is_none());
    let validator = jsonschema::validator_for(schema).unwrap();
    assert!(validator.is_valid(&value));
}
