//! E2 portable import route tests over HttpRig's real TCP server.
use super::rig::*;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn editor_import_missing_module_and_schema_issue_budget_are_structured() {
    let h = HttpRig::with_library_graphics(&[]).await;
    let mut files = package();
    let missing=h.post("/api/v1/editor/import/folder",Some(json!({"kind":"folder","files":[{"path":files[0].0,"bytesBase64":encode(&files[0].1)}]}))).await;
    assert_eq!(missing.status, 422, "{missing:?}");
    assert_eq!(missing.body["issues"][0]["reasonCode"], "mainMissing");
    assert_eq!(missing.body["issues"][0]["schemaPath"], "/main");
    let mut manifest: serde_json::Value = serde_json::from_slice(&files[0].1).unwrap();
    manifest["customActions"] = json!(vec![json!({"name":42,"schema":42}); 300]);
    files[0].1 = serde_json::to_vec(&manifest).unwrap();
    let bounded=h.post("/api/v1/editor/import/folder",Some(json!({"kind":"folder","files":files.iter().map(|(p,b)|json!({"path":p,"bytesBase64":encode(b)})).collect::<Vec<_>>()}))).await;
    assert_eq!(bounded.status, 422, "{bounded:?}");
    let issues = bounded.body["issues"].as_array().unwrap();
    assert_eq!(issues.len(), 256);
    assert_eq!(issues.last().unwrap()["reasonCode"], "issuesTruncated");
}
fn package() -> Vec<(String, Vec<u8>)> {
    vec![("manifest.ograf.json".into(), serde_json::to_vec(&json!({
        "$schema":crate::library::MANIFEST_SCHEMA,"id":"e2-portable","name":"Portable",
        "main":"graphic.mjs","supportsRealTime":true,"supportsNonRealTime":false,"stepCount":1
    })).unwrap()),("graphic.mjs".into(), b"export default class Graphic extends HTMLElement {}".to_vec())]
}
fn encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let word = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(TABLE[((word >> 18) & 63) as usize] as char);
        out.push(TABLE[((word >> 12) & 63) as usize] as char);
        out.push(if c.len() > 1 {
            TABLE[((word >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            TABLE[(word & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}
#[tokio::test(flavor = "multi_thread")]
async fn editor_import_declared_oversize_is_a_problem_before_reading_payload_bytes() {
    let h = HttpRig::with_library_graphics(&[]).await;
    for path in ["/api/v1/editor/import/zip", "/api/v1/editor/import/folder"] {
        let head = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            crate::http::api_v1::IMPORT_LIMIT + 1
        );
        let reply = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            exchange(h.addr(), &head, &[]),
        )
        .await
        .expect("oversize length must not wait for payload")
        .unwrap();
        assert_eq!(reply.status, 413, "{reply:?}");
        assert!(reply.is_problem());
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn editor_imports_return_ordered_schema_issues_without_echoing_invalid_values() {
    use std::io::Write;
    let h = HttpRig::with_library_graphics(&[]).await;
    let mut files = package();
    let mut manifest: serde_json::Value = serde_json::from_slice(&files[0].1).unwrap();
    manifest["stepCount"] = json!("PRIVATE_INVALID_VALUE");
    manifest["supportsRealTime"] = json!("PRIVATE_INVALID_VALUE");
    files[0].1 = serde_json::to_vec(&manifest).unwrap();
    let folder=h.post("/api/v1/editor/import/folder",Some(json!({"kind":"folder","files":files.iter().map(|(p,b)|json!({"path":p,"bytesBase64":encode(b)})).collect::<Vec<_>>()}))).await;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (path, bytes) in &files {
        zip.start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    let (ct, body) = multipart("invalid.zip", &zip.finish().unwrap().into_inner());
    let archive = request_raw(h.addr(), "POST", "/api/v1/editor/import/zip", &ct, &body).await;
    for result in [&folder, &archive] {
        assert_eq!(result.status, 422, "{result:?}");
        let issues = result.body["issues"].as_array().unwrap();
        let paths = issues
            .iter()
            .filter_map(|i| i["schemaPath"].as_str())
            .collect::<Vec<_>>();
        assert_eq!(paths, vec!["/stepCount", "/supportsRealTime"]);
        assert!(issues.iter().all(|i| i["reasonCode"] == "manifestSchema"));
        assert!(!result.raw.contains("PRIVATE_INVALID_VALUE"));
    }
    assert_eq!(folder.body["issues"], archive.body["issues"]);
    assert!(
        h.state
            .library
            .as_ref()
            .unwrap()
            .graphics()
            .unwrap()
            .is_empty()
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn editor_import_portable_folder_is_content_addressed_and_reimport_keeps_old_version() {
    let h = HttpRig::with_library_graphics(&[]).await;
    let files = package();
    let body = |files: &[(String, Vec<u8>)]| json!({"kind":"folder","files":files.iter().map(|(p,b)|json!({"path":p,"bytesBase64":encode(b)})).collect::<Vec<_>>()});
    let imported = h
        .post("/api/v1/editor/import/folder", Some(body(&files)))
        .await;
    assert_eq!(imported.status, 200, "{imported:?}");
    assert_eq!(imported.body["rows"][0]["kind"], "coded");
    assert_eq!(imported.body["issues"], json!([]));
    let lib = h.state.library.as_ref().unwrap();
    let first = lib.graphics().unwrap()[0].clone();
    assert_eq!(
        h.post("/api/v1/editor/import/folder", Some(body(&files)))
            .await
            .status,
        200
    );
    assert_eq!(lib.graphics().unwrap()[0].versions.len(), 1);
    let mut changed = files;
    changed[1].1.extend_from_slice(b"\n// version 2");
    assert_eq!(
        h.post("/api/v1/editor/import/folder", Some(body(&changed)))
            .await
            .status,
        200
    );
    let after = lib.graphics().unwrap()[0].clone();
    assert_eq!(after.id, first.id);
    assert_eq!(after.versions.len(), 2);
    assert_eq!(
        lib.read_asset(&first.current, "graphic.mjs").unwrap(),
        package()[1].1
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn editor_import_folder_refuses_traversal_aliases_bad_base64_and_host_paths() {
    let h = HttpRig::with_library_graphics(&[]).await;
    for path in [
        "../escape",
        "/absolute",
        "a/./x",
        "a\\x",
        "CON",
        "a//x",
        "a/%2e%2e/x",
    ] {
        let r = h
            .post(
                "/api/v1/editor/import/folder",
                Some(json!({"kind":"folder","files":[{"path":path,"bytesBase64":"YQ=="}]})),
            )
            .await;
        assert_eq!(r.status, 422, "{path}: {r:?}");
        assert!(r.is_problem());
        assert!(r.body["issues"].is_array());
    }
    for encoded in ["!", "YQ=", "YR==", "YQ==YQ=="] {
        let r = h
            .post(
                "/api/v1/editor/import/folder",
                Some(json!({"kind":"folder","files":[{"path":"x","bytesBase64":encoded}]})),
            )
            .await;
        assert_eq!(r.status, 422, "{encoded}: {r:?}");
    }
    let r = h
        .post(
            "/api/v1/editor/import/folder",
            Some(json!({"path":"forbidden"})),
        )
        .await;
    assert_eq!(r.status, 422);
    assert!(r.is_problem());
    assert!(
        h.state
            .library
            .as_ref()
            .unwrap()
            .graphics()
            .unwrap()
            .is_empty()
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn editor_import_zip_accepts_real_archive_and_reports_malformed_multipart() {
    use std::io::Write;
    let h = HttpRig::with_library_graphics(&[]).await;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (path, bytes) in package() {
        zip.start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&bytes).unwrap();
    }
    let zip = zip.finish().unwrap().into_inner();
    let (ct, body) = multipart("package.zip", &zip);
    let r = request_raw(h.addr(), "POST", "/api/v1/editor/import/zip", &ct, &body).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.body["rows"][0]["name"], "Portable");
    for (ct, body) in [
        ("application/json".to_string(), b"{}".to_vec()),
        multipart("invalid.zip", b"invalid"),
    ] {
        let r = request_raw(h.addr(), "POST", "/api/v1/editor/import/zip", &ct, &body).await;
        assert_eq!(r.status, 422, "{r:?}");
        assert!(r.is_problem());
        assert!(r.body["issues"].is_array());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn editor_import_own_export_restores_document_and_unknown_sidecar_warns_coded() {
    use crate::editor::{
        package::{self, Sources},
        runtime::RuntimeArtifact,
        testing::*,
    };
    let h = HttpRig::with_library_graphics(&[]).await;
    let mut doc = example_document();
    let runtime = RuntimeArtifact::from_code(PLAYABLE_RUNTIME);
    let thumbnail = solid_png(doc.raster.width, doc.raster.height, [1, 2, 3]);
    let asset = |_: &str| Some(example_asset());
    let font = |_: &str| None;
    for revision in [1, 7] {
        if revision == 7 {
            doc.name = "Re-imported".into();
        }
        let built = package::build(&Sources {
            document: &doc,
            revision,
            runtime: &runtime,
            thumbnail_png: &thumbnail,
            asset: &asset,
            font: &font,
            allow_font_fallback: true,
        })
        .unwrap();
        let expected: serde_json::Value =
            serde_json::from_slice(&built.files[package::DOCUMENT_FILE]).unwrap();
        let files = built
            .files
            .iter()
            .map(|(path, bytes)| json!({"path":path,"bytesBase64":encode(bytes)}))
            .collect::<Vec<_>>();
        let result = h
            .post(
                "/api/v1/editor/import/folder",
                Some(json!({"kind":"folder","files":files})),
            )
            .await;
        assert_eq!(result.status, 200, "{result:?}");
        assert_eq!(result.body["rows"][0]["kind"], "designed");
        assert_eq!(result.body["rows"][0]["documentId"], doc.id);
        let saved = h.get(&format!("/api/v1/editor/documents/{}", doc.id)).await;
        assert_eq!(saved.status, 200, "{saved:?}");
        assert_eq!(saved.body["document"], expected);
        assert_eq!(result.body["rows"][0]["revision"], saved.body["revision"]);
    }
    let lib = h.state.library.as_ref().unwrap();
    assert_eq!(lib.graphics().unwrap()[0].versions.len(), 2);
    assert!(
        lib.newest_publication_of(lib.graphics().unwrap()[0].id)
            .is_none(),
        "import is not Save"
    );
    let mut files = package();
    let mut manifest: serde_json::Value = serde_json::from_slice(&files[0].1).unwrap();
    manifest[package::DESIGNED_MARKER] = json!({"formatVersion":99});
    files[0].1 = serde_json::to_vec(&manifest).unwrap();
    let files = files
        .iter()
        .map(|(path, bytes)| json!({"path":path,"bytesBase64":encode(bytes)}))
        .collect::<Vec<_>>();
    let r = h
        .post(
            "/api/v1/editor/import/folder",
            Some(json!({"kind":"folder","files":files})),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.body["rows"][0]["kind"], "coded");
    assert_eq!(r.body["issues"][0]["reasonCode"], "designedSidecarInvalid");
}
