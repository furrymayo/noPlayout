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
