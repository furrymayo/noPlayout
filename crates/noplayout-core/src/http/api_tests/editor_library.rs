//! E2 real TCP routes; no CEF, NDI or native bridge claims.
use super::rig::*;
use serde_json::{Value, json};

async fn library() -> HttpRig {
    HttpRig::with_library_graphics(&["bball-lower-third"]).await
}
async fn row(h: &HttpRig) -> Value {
    let r = h.get("/api/v1/editor/library").await;
    assert_eq!(r.status, 200, "{r:?}");
    r.body.as_array().unwrap()[0].clone()
}
async fn change(h: &HttpRig, method: &str, path: &str, rev: u64, body: Option<Value>) -> Reply {
    request(
        h.addr(),
        method,
        path,
        &[("If-Match", &format!("\"{rev}\""))],
        body,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn editor_library_list_and_location_match_frozen_rows_and_resource_ids() {
    let h = library().await;
    let r = row(&h).await;
    assert_eq!(r["kind"], "coded");
    assert_eq!(r["revision"], 1);
    assert_eq!(r["warnings"], json!([]));
    assert_eq!(r["usedInRundownItems"], 0);
    let path = format!(
        "/api/v1/editor/library/{}/location",
        r["id"].as_str().unwrap()
    );
    let location = h.get(&path).await;
    assert_eq!(location.status, 200, "{location:?}");
    assert_eq!(h.get(&path).await.body, location.body);
    assert_eq!(location.body.as_object().unwrap().len(), 1);
    let id = location.body["resourceId"].as_str().unwrap();
    assert!(!id.contains('/') && !id.contains('\\'));
    let lib = h.state.library.as_ref().unwrap();
    let resolved = lib.resolve_editor_location(id).unwrap().unwrap();
    assert_eq!(
        resolved.parent().unwrap(),
        h.rig.dir.join("library").canonicalize().unwrap()
    );
    assert!(
        lib.resolve_editor_location("library-../../escape")
            .unwrap()
            .is_none()
    );
    let missing = h.get("/api/v1/editor/library/unknown/location").await;
    assert_eq!(missing.status, 404);
    assert!(missing.is_problem());
}

#[tokio::test(flavor = "multi_thread")]
async fn editor_coded_rename_metadata_and_duplicate_leave_original_code_immutable() {
    let h = library().await;
    let r = row(&h).await;
    let id = r["id"].as_str().unwrap();
    let base = format!("/api/v1/editor/library/{id}");
    let lib = h.state.library.as_ref().unwrap();
    let original = lib
        .graphic(uuid::Uuid::parse_str(id).unwrap())
        .unwrap()
        .unwrap();
    let version = lib.version(&original.current).unwrap();
    let main = version.manifest["main"].as_str().unwrap();
    let code = lib.read_asset(&original.current, main).unwrap();
    let renamed = change(
        &h,
        "PATCH",
        &format!("{base}/name"),
        1,
        Some(json!({"name":"Renamed"})),
    )
    .await;
    assert_eq!(renamed.status, 200, "{renamed:?}");
    assert_eq!(renamed.body["name"], "Renamed");
    assert_eq!(renamed.body["revision"], 2);
    let metadata = change(
        &h,
        "PUT",
        &format!("{base}/metadata"),
        2,
        Some(json!({"name":"Metadata", "defaults":{}})),
    )
    .await;
    assert_eq!(metadata.status, 200, "{metadata:?}");
    assert_eq!(metadata.body["revision"], 3);
    let duplicate = change(
        &h,
        "POST",
        &format!("{base}/duplicate"),
        3,
        Some(json!({"name":"Copy"})),
    )
    .await;
    assert_eq!(duplicate.status, 201, "{duplicate:?}");
    assert_ne!(duplicate.body["id"], r["id"]);
    assert_eq!(duplicate.body["name"], "Copy");
    let current = lib.graphic(original.id).unwrap().unwrap();
    assert_ne!(current.current, original.current);
    assert_eq!(lib.read_asset(&current.current, main).unwrap(), code);
    assert_eq!(lib.read_asset(&original.current, main).unwrap(), code);
    let deleted = change(&h, "DELETE", &base, 3, None).await;
    assert_eq!(deleted.status, 200, "{deleted:?}");
    assert_eq!(deleted.body, json!({"id":id}));
    assert_eq!(h.get(&format!("{base}/location")).await.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn editor_library_mutations_enforce_preconditions_validation_and_missing_resources() {
    let h = library().await;
    let r = row(&h).await;
    let id = r["id"].as_str().unwrap();
    for (method, suffix, body) in [
        ("PATCH", "/name", Some(json!({"name":"New"}))),
        ("POST", "/duplicate", Some(json!({"name":"Copy"}))),
        (
            "PUT",
            "/metadata",
            Some(json!({"name":"New", "defaults":{}})),
        ),
        ("DELETE", "", None),
    ] {
        let path = format!("/api/v1/editor/library/{id}{suffix}");
        let absent = h.req(method, &path, body.clone()).await;
        assert_eq!(absent.status, 428, "{method}: {absent:?}");
        let stale = change(&h, method, &path, 99, body.clone()).await;
        assert_eq!(stale.status, 409, "{method}: {stale:?}");
        assert_eq!(stale.body["currentRevision"], 1);
        let invalid = request(
            h.addr(),
            method,
            &path,
            &[("If-Match", "W/\"1\"")],
            body.clone(),
        )
        .await;
        assert_eq!(invalid.status, 422, "{invalid:?}");
        assert!(invalid.body["errors"].is_array());
        let missing = change(
            &h,
            method,
            &format!("/api/v1/editor/library/00000000-0000-0000-0000-000000000000{suffix}"),
            1,
            body,
        )
        .await;
        assert_eq!(missing.status, 404, "{missing:?}");
        assert!(missing.is_problem());
        if method != "DELETE" {
            let malformed =
                change(&h, method, &path, 1, Some(json!({"name":"", "extra":true}))).await;
            assert_eq!(malformed.status, 422, "{malformed:?}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn coded_metadata_thumbnail_embeds_uploaded_png_without_overwriting_source_files() {
    let h = library().await;
    let r = row(&h).await;
    let id = r["id"].as_str().unwrap();
    let lib = h.state.library.as_ref().unwrap();
    let original = lib
        .graphic(uuid::Uuid::parse_str(id).unwrap())
        .unwrap()
        .unwrap();
    let before = lib.editor_inventory(&original.current).unwrap();
    let png = crate::editor::testing::solid_png(32, 18, [10, 20, 30]);
    let (ct, body) = multipart("thumbnail.png", &png);
    let upload = request_raw(h.addr(), "POST", "/api/v1/editor/assets", &ct, &body).await;
    assert_eq!(upload.status, 200, "{upload:?}");
    let path = format!("/api/v1/editor/library/{id}/metadata");
    let metadata = json!({"name":"With thumbnail","defaults":{},"thumbnail":{"kind":"asset","hash":upload.body["hash"]}});
    let result = change(&h, "PUT", &path, 1, Some(metadata.clone())).await;
    assert_eq!(result.status, 200, "{result:?}");
    assert_eq!(result.body["revision"], 2);
    let current = lib.graphic(original.id).unwrap().unwrap();
    let version = lib.version(&current.current).unwrap();
    let thumbnail = version.manifest["thumbnails"][0]["file"].as_str().unwrap();
    assert_eq!(lib.read_asset(&current.current, thumbnail).unwrap(), png);
    for (file, bytes) in before {
        assert_eq!(lib.read_asset(&original.current, &file).unwrap(), bytes);
        if file != version.manifest_path {
            assert_eq!(lib.read_asset(&current.current, &file).unwrap(), bytes);
        }
    }
    assert_eq!(
        change(&h, "PUT", &path, 1, Some(metadata)).await.status,
        409
    );
    let missing = change(&h,"PUT",&path,2,Some(json!({"name":"Missing","defaults":{},"thumbnail":{"kind":"asset","hash":"a".repeat(64)}}))).await;
    assert_eq!(missing.status, 422, "{missing:?}");
    assert_eq!(missing.body["errors"][0]["path"], "/thumbnail");
}

#[tokio::test(flavor = "multi_thread")]
async fn editor_document_rename_keeps_private_draft_unpublished_and_checks_revision() {
    let h = library().await;
    let doc = crate::editor::testing::example_document();
    h.state
        .editor
        .as_ref()
        .unwrap()
        .create(doc.clone())
        .await
        .unwrap();
    let path = format!("/api/v1/editor/documents/{}/name", doc.id);
    let renamed = change(&h, "PATCH", &path, 0, Some(json!({"name":"Private"}))).await;
    assert_eq!(renamed.status, 200, "{renamed:?}");
    assert_eq!(renamed.body["document"]["name"], "Private");
    assert_eq!(renamed.header("etag").as_deref(), Some("\"0\""));
    let stale = change(&h, "PATCH", &path, 1, Some(json!({"name":"Other"}))).await;
    assert_eq!(stale.status, 409, "{stale:?}");
    assert_eq!(stale.body["currentRevision"], 0);
    assert_eq!(
        h.state.library.as_ref().unwrap().graphics().unwrap().len(),
        1
    );
    let invalid = change(&h, "PATCH", &path, 0, Some(json!({"name":""}))).await;
    assert_eq!(invalid.status, 422, "{invalid:?}");
    let missing = change(
        &h,
        "PATCH",
        "/api/v1/editor/documents/absent/name",
        0,
        Some(json!({"name":"N"})),
    )
    .await;
    assert_eq!(missing.status, 404, "{missing:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn every_e2_route_uses_the_existing_engine_access_gate_over_http() {
    use std::sync::{Arc, RwLock};
    let h = library().await;
    let socket = crate::http::bind(0).await.unwrap();
    let port = socket.local_addr().unwrap().port();
    let user_token = uuid::Uuid::now_v7().to_string();
    let policy = Arc::new(RwLock::new(server(
        h.port,
        crate::settings::Scope::Anyone,
        Some(&user_token),
    )));
    let stop = Arc::new(tokio::sync::Notify::new());
    tokio::spawn(crate::http::serve_router(
        socket,
        crate::http::private_router(h.state.clone(), policy, port),
        stop.clone(),
    ));
    let addr = (std::net::Ipv4Addr::LOCALHOST, port).into();
    let origin = format!("http://{}:{port}", std::net::Ipv4Addr::LOCALHOST);
    let (launch, _) = h.state.token.admission();
    let launch = launch.unwrap();
    for (method, path) in [
        ("PATCH", "/api/v1/editor/documents/missing/name"),
        ("GET", "/api/v1/editor/library"),
        ("POST", "/api/v1/editor/library/missing/duplicate"),
        ("PATCH", "/api/v1/editor/library/missing/name"),
        ("DELETE", "/api/v1/editor/library/missing"),
        ("PUT", "/api/v1/editor/library/missing/metadata"),
        ("GET", "/api/v1/editor/library/missing/location"),
        ("POST", "/api/v1/editor/import/zip"),
        ("POST", "/api/v1/editor/import/folder"),
        ("POST", "/api/v1/editor/documents/missing/export"),
        ("POST", "/api/v1/editor/library/missing/export"),
        ("GET", "/api/v1/editor/exports/missing"),
        ("GET", "/api/v1/editor/artifacts/missing"),
        ("GET", "/api/v1/editor/fonts"),
        ("POST", "/api/v1/editor/fonts"),
        ("POST", "/api/v1/editor/assets"),
    ] {
        let denied = request(addr, method, path, &[], None).await;
        assert_eq!(denied.status, 401, "{method} {path}: {denied:?}");
        assert!(denied.is_problem());
        if method != "GET" {
            let denied = request(
                addr,
                method,
                path,
                &[
                    ("Origin", &origin),
                    ("Authorization", &format!("Bearer {user_token}")),
                ],
                None,
            )
            .await;
            assert_eq!(
                denied.status, 403,
                "renderer-origin {method} {path}: {denied:?}"
            );
            assert!(denied.is_problem());
        }
        let admitted = request(
            addr,
            method,
            path,
            &[("x-noplayout-token", &launch), ("Origin", &origin)],
            None,
        )
        .await;
        assert!(
            ![401, 403, 405].contains(&admitted.status),
            "{method} {path}: {admitted:?}"
        );
    }
    stop.notify_one();
}

#[tokio::test(flavor = "multi_thread")]
async fn e2_json_mutations_refuse_malformed_and_oversize_bodies_as_problems() {
    let h = library().await;
    let body = vec![b'x'; crate::http::editor::BODY_LIMIT + 1];
    for (method, path) in [
        ("PATCH", "/api/v1/editor/documents/missing/name"),
        ("PATCH", "/api/v1/editor/library/missing/name"),
        ("POST", "/api/v1/editor/library/missing/duplicate"),
        ("PUT", "/api/v1/editor/library/missing/metadata"),
        ("POST", "/api/v1/editor/documents/missing/export"),
        ("POST", "/api/v1/editor/library/missing/export"),
    ] {
        let malformed = request(
            h.addr(),
            method,
            path,
            &[("If-Match", "\"1\"")],
            Some(json!({"extra":true})),
        )
        .await;
        assert_eq!(malformed.status, 422, "{method} {path}: {malformed:?}");
        assert!(malformed.is_problem());
        let oversize = request_raw(h.addr(), method, path, "application/json", &body).await;
        assert_eq!(oversize.status, 413, "{method} {path}: {oversize:?}");
        assert!(oversize.is_problem());
    }
}
