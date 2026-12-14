//! E2 acceptance matrix over real TCP/actors/files. Only thumbnail capture is fake.
use super::rig::*;
use crate::{
    editor::{runtime::RuntimeArtifact, save::Saver, testing::*},
    http::ApiState,
};
use serde_json::json;
use std::{net::SocketAddr, sync::Arc};
#[tokio::test(flavor = "multi_thread")]
async fn coded_metadata_validates_nonempty_defaults_before_publishing_any_change() {
    let (h, id, hash) = super::editor_exports::coded().await;
    let lib = h.state.library.as_ref().unwrap();
    let mut manifest = lib.version(&hash).unwrap().manifest;
    manifest["schema"] = json!({"type":"object","properties":{"headline":{"type":"string","default":"Old"},"count":{"type":"number","default":3}},"required":["headline","count"]});
    std::fs::write(
        h.rig.dir.join("coded-source/manifest.ograf.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    lib.import_folder(&h.rig.dir.join("coded-source")).unwrap();
    let path = format!("/api/v1/editor/library/{id}/metadata");
    let changed = request(
        h.addr(),
        "PUT",
        &path,
        &[("If-Match", "\"2\"")],
        Some(json!({"name":"Defaults","defaults":{"headline":"New","count":5}})),
    )
    .await;
    assert_eq!(changed.status, 200, "{changed:?}");
    assert_eq!(changed.body["revision"], 3);
    let g = lib
        .graphic(uuid::Uuid::parse_str(&id).unwrap())
        .unwrap()
        .unwrap();
    let updated = lib.version(&g.current).unwrap();
    assert_eq!(
        updated.manifest["schema"]["properties"]["headline"]["default"],
        "New"
    );
    assert_eq!(
        updated.manifest["schema"]["properties"]["count"]["default"],
        5
    );
    for defaults in [
        json!({"headline":"Next","count":"wrong"}),
        json!({"headline":"Next","count":6,"unknown":true}),
    ] {
        let refused = request(
            h.addr(),
            "PUT",
            &path,
            &[("If-Match", "\"3\"")],
            Some(json!({"name":"Not committed","defaults":defaults})),
        )
        .await;
        assert_eq!(refused.status, 422, "{refused:?}");
        assert!(refused.is_problem());
        assert_eq!(lib.graphic(g.id).unwrap().unwrap().current, g.current);
    }
}
struct Matrix {
    h: HttpRig,
    addr: SocketAddr,
    stop: Arc<tokio::sync::Notify>,
    document: String,
    coded: String,
    designed: String,
}
impl Drop for Matrix {
    fn drop(&mut self) {
        self.stop.notify_one();
    }
}
async fn matrix() -> Matrix {
    let (h, coded, _) = super::editor_exports::coded().await;
    let (ct, body) = multipart("image.png", &example_asset());
    assert_eq!(
        request_raw(h.addr(), "POST", "/api/v1/editor/assets", &ct, &body)
            .await
            .status,
        200
    );
    let editor = h.state.editor.as_ref().unwrap().clone();
    let doc = example_document();
    editor.create(doc.clone()).await.unwrap();
    let lib = h.state.library.as_ref().unwrap().clone();
    let saver = Arc::new(Saver::new(
        editor.clone(),
        lib.clone(),
        h.rig.dir.join("editor/staging"),
        RuntimeArtifact::embedded(),
        Arc::new(super::editor_upload_publication::Capture),
        h.state.playout.clone(),
    ));
    let saved = saver.save(doc.id.clone(), 0, doc.clone()).await.unwrap();
    let designed = saved.graphic_id.unwrap().to_string();
    let state = Arc::new(ApiState {
        health: h.state.health.clone(),
        library: Some(lib),
        editor: Some(editor),
        data: Some(h.rig.dir.clone()),
        saver: Some(saver),
        playout: h.state.playout.clone(),
        ..ApiState::default()
    });
    let socket = crate::http::bind(0).await.unwrap();
    let addr = socket.local_addr().unwrap();
    let stop = Arc::new(tokio::sync::Notify::new());
    tokio::spawn(crate::http::serve_router(
        socket,
        crate::http::router_with_settings(state),
        stop.clone(),
    ));
    Matrix {
        h,
        addr,
        stop,
        document: doc.id,
        coded,
        designed,
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn revisioned_e2_route_matrix_requires_exact_headers_missing_resources_and_json_limits() {
    let m = matrix().await;
    let cases = [
        (
            "PATCH",
            format!("/api/v1/editor/documents/{}/name", m.document),
            Some(json!({"name":"Matrix"})),
        ),
        (
            "PATCH",
            format!("/api/v1/editor/library/{}/name", m.coded),
            Some(json!({"name":"Matrix"})),
        ),
        (
            "POST",
            format!("/api/v1/editor/library/{}/duplicate", m.coded),
            Some(json!({"name":"Copy"})),
        ),
        (
            "PUT",
            format!("/api/v1/editor/library/{}/metadata", m.coded),
            Some(json!({"name":"Matrix","defaults":{}})),
        ),
        (
            "DELETE",
            format!("/api/v1/editor/library/{}", m.coded),
            None,
        ),
        (
            "POST",
            format!("/api/v1/editor/documents/{}/export", m.document),
            Some(json!({"documentRevision":1,"requestId":"matrix","allowFontFallback":false})),
        ),
        (
            "POST",
            format!("/api/v1/editor/library/{}/export", m.coded),
            Some(json!({"graphicRevision":1,"requestId":"matrix","allowFontFallback":false})),
        ),
    ];
    let big = vec![b'x'; crate::http::editor::BODY_LIMIT + 1];
    for (method, path, body) in cases {
        let missing = request(m.addr, method, &path, &[], body.clone()).await;
        assert_eq!(missing.status, 428, "{method} {path}: {missing:?}");
        assert!(missing.is_problem());
        for header in [
            "W/\"1\"",
            "1",
            "\"no\"",
            "*",
            "\"1\", \"2\"",
            "\"18446744073709551616\"",
        ] {
            let r = request(m.addr, method, &path, &[("If-Match", header)], body.clone()).await;
            assert_eq!(r.status, 422, "{method} {path}: {r:?}");
            assert!(r.is_problem());
            assert_eq!(r.body["errors"][0]["path"], "/headers/If-Match");
        }
        let duplicate = request(
            m.addr,
            method,
            &path,
            &[("If-Match", "\"1\""), ("If-Match", "\"1\"")],
            body.clone(),
        )
        .await;
        assert_eq!(duplicate.status, 422, "{duplicate:?}");
        let stale_body = match method {
            "POST" if path.ends_with("/export") => {
                let mut b = body.clone().unwrap();
                if b.get("documentRevision").is_some() {
                    b["documentRevision"] = json!(99)
                } else {
                    b["graphicRevision"] = json!(99)
                };
                Some(b)
            }
            _ => body.clone(),
        };
        let stale = request(m.addr, method, &path, &[("If-Match", "\"99\"")], stale_body).await;
        assert_eq!(stale.status, 409, "{method} {path}: {stale:?}");
        assert_eq!(stale.body["currentRevision"], 1);
        let absent = path
            .replace(&m.document, "absent")
            .replace(&m.coded, "00000000-0000-0000-0000-000000000000");
        let r = request(m.addr, method, &absent, &[("If-Match", "\"1\"")], body).await;
        assert_eq!(r.status, 404, "{method} {absent}: {r:?}");
        assert!(r.is_problem());
        let oversized = request_raw(m.addr, method, &path, "application/json", &big).await;
        assert_eq!(oversized.status, 413, "{method} {path}: {oversized:?}");
        assert!(oversized.is_problem());
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn designed_rename_and_duplicate_routes_publish_or_keep_private_exactly_as_declared() {
    let m = matrix().await;
    let path = format!("/api/v1/editor/documents/{}/name", m.document);
    let changed = request(
        m.addr,
        "PATCH",
        &path,
        &[("If-Match", "\"1\"")],
        Some(json!({"name":"Saved rename"})),
    )
    .await;
    assert_eq!(changed.status, 200, "{changed:?}");
    assert_eq!(changed.body["revision"], 2);
    assert_eq!(changed.header("etag").as_deref(), Some("\"2\""));
    let path = format!("/api/v1/editor/library/{}/name", m.designed);
    let renamed = request(
        m.addr,
        "PATCH",
        &path,
        &[("If-Match", "\"2\"")],
        Some(json!({"name":"Library rename"})),
    )
    .await;
    assert_eq!(renamed.status, 200, "{renamed:?}");
    assert_eq!(renamed.body["revision"], 3);
    assert_eq!(renamed.body["name"], "Library rename");
    let path = format!("/api/v1/editor/library/{}/duplicate", m.designed);
    let copy = request(
        m.addr,
        "POST",
        &path,
        &[("If-Match", "\"3\"")],
        Some(json!({"name":"Private copy"})),
    )
    .await;
    assert_eq!(copy.status, 201, "{copy:?}");
    assert_eq!(copy.body["revision"], 0);
    assert_ne!(copy.body["documentId"], m.document);
    let private = request(
        m.addr,
        "GET",
        &format!(
            "/api/v1/editor/documents/{}",
            copy.body["documentId"].as_str().unwrap()
        ),
        &[],
        None,
    )
    .await;
    assert_eq!(private.status, 200, "{private:?}");
    assert_eq!(private.body["document"]["name"], "Private copy");
    let rows = request(m.addr, "GET", "/api/v1/editor/library", &[], None).await;
    assert!(
        !rows
            .body
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["documentId"] == copy.body["documentId"])
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn editor_library_delete_and_usage_count_keep_existing_rundown_refusal() {
    let m = matrix().await;
    let lib = m.h.state.library.as_ref().unwrap();
    let g = lib
        .graphic(uuid::Uuid::parse_str(&m.coded).unwrap())
        .unwrap()
        .unwrap();
    let added=m.h.post("/api/v1/rundown/edits",Some(json!({"op":"add","items":[{"name":"Used","graphic":{"id":g.id,"versionHash":g.current},"data":{},"target":{"channelId":"1","layer":1},"liveUpdate":true,"mappings":[],"pinnedActions":[]}],"position":{"groupId":null,"after":null},"rule":"nextFreeAfterAbove"}))).await;
    assert_eq!(added.status, 200, "{added:?}");
    let rows = request(m.addr, "GET", "/api/v1/editor/library", &[], None).await;
    let row = rows
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == m.coded)
        .unwrap();
    assert_eq!(row["usedInRundownItems"], 1);
    let denied = request(
        m.addr,
        "DELETE",
        &format!("/api/v1/editor/library/{}", m.coded),
        &[("If-Match", "\"1\"")],
        None,
    )
    .await;
    assert_eq!(denied.status, 409, "{denied:?}");
    assert_eq!(denied.body["kind"], "inUse");
    assert!(lib.graphic(g.id).unwrap().is_some());
}
#[tokio::test(flavor = "multi_thread")]
async fn malformed_utf8_resource_paths_return_editor_problem_json() {
    let h = HttpRig::with_library_graphics(&[]).await;
    for (method, path, body) in [
        (
            "PATCH",
            "/api/v1/editor/documents/%FF/name",
            Some(json!({"name":"Name"})),
        ),
        ("GET", "/api/v1/editor/library/%FF/location", None),
        (
            "POST",
            "/api/v1/editor/library/%FF/duplicate",
            Some(json!({"name":"Copy"})),
        ),
        (
            "PATCH",
            "/api/v1/editor/library/%FF/name",
            Some(json!({"name":"Name"})),
        ),
        (
            "PUT",
            "/api/v1/editor/library/%FF/metadata",
            Some(json!({"name":"Name","defaults":{}})),
        ),
        ("DELETE", "/api/v1/editor/library/%FF", None),
        (
            "POST",
            "/api/v1/editor/documents/%FF/export",
            Some(json!({"documentRevision":1,"requestId":"bad","allowFontFallback":false})),
        ),
        (
            "POST",
            "/api/v1/editor/library/%FF/export",
            Some(json!({"graphicRevision":1,"requestId":"bad","allowFontFallback":false})),
        ),
        ("GET", "/api/v1/editor/exports/%FF", None),
        ("GET", "/api/v1/editor/artifacts/%FF", None),
    ] {
        let r = request(h.addr(), method, path, &[("If-Match", "\"1\"")], body).await;
        assert_eq!(r.status, 422, "{method} {path}: {r:?}");
        assert!(r.is_problem());
    }
}
