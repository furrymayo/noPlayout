//! E2 export HTTP tests. Binary downloads are read without UTF-8 conversion.
use super::rig::*;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(super) async fn binary(h: &HttpRig, path: &str) -> (u16, Vec<u8>, String) {
    let mut s = tokio::net::TcpStream::connect(h.addr()).await.unwrap();
    s.write_all(
        format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").as_bytes(),
    )
    .await
    .unwrap();
    let mut bytes = Vec::new();
    s.read_to_end(&mut bytes).await.unwrap();
    let at = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8(bytes[..at].to_vec()).unwrap();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, bytes[at + 4..].to_vec(), head)
}
pub(super) async fn coded() -> (HttpRig, String, String) {
    let h = HttpRig::with_library_graphics(&[]).await;
    let dir = h.rig.dir.join("coded-source");
    std::fs::create_dir(&dir).unwrap();
    let code = "export default class Graphic extends HTMLElement {}";
    std::fs::write(dir.join("graphic.mjs"), code).unwrap();
    std::fs::write(
        dir.join("thumbnail.png"),
        crate::editor::testing::solid_png(16, 16, [1, 2, 3]),
    )
    .unwrap();
    std::fs::write(dir.join("manifest.ograf.json"),serde_json::to_vec(&json!({"$schema":crate::library::MANIFEST_SCHEMA,"id":"e2-export-coded","name":"Code / unsafe", "main":"graphic.mjs","supportsRealTime":true,"supportsNonRealTime":false,"stepCount":1,"thumbnails":[{"file":"thumbnail.png"}]})).unwrap()).unwrap();
    let lib = h.state.library.as_ref().unwrap();
    let v = lib.import_folder(&dir).unwrap();
    let id = lib
        .graphic_id_of(&v.content_hash)
        .unwrap()
        .unwrap()
        .to_string();
    (h, id, v.content_hash)
}
async fn prepare(h: &HttpRig, id: &str, rev: u64) -> Reply {
    request(
        h.addr(),
        "POST",
        &format!("/api/v1/editor/library/{id}/export"),
        &[("If-Match", &format!("\"{rev}\""))],
        Some(json!({"graphicRevision":rev,"requestId":"export-1","allowFontFallback":false})),
    )
    .await
}
#[tokio::test(flavor = "multi_thread")]
async fn editor_coded_export_download_is_revision_bound_and_original_code_identical() {
    let (h, id, hash) = coded().await;
    let result = prepare(&h, &id, 1).await;
    assert_eq!(result.status, 200, "{result:?}");
    assert_eq!(result.body["graphicId"], id);
    assert_eq!(result.body["graphicRevision"], 1);
    assert_eq!(result.body["requestId"], "export-1");
    let state = h
        .get(&format!(
            "/api/v1/editor/exports/{}",
            result.body["jobId"].as_str().unwrap()
        ))
        .await;
    assert_eq!(state.body, result.body);
    let url = result.body["artifact"]["downloadUrl"].as_str().unwrap();
    let (status, zip, headers) = binary(&h, url).await;
    assert_eq!(status, 200, "{headers}");
    assert!(headers.contains("application/zip"));
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("content-disposition: attachment; filename=\"")
    );
    assert_eq!(
        crate::editor::fonts::sha256(&zip),
        result.body["artifact"]["hash"]
    );
    let lib = h.state.library.as_ref().unwrap();
    let original = lib.read_asset(&hash, "graphic.mjs").unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&zip)).unwrap();
    let mut code = Vec::new();
    std::io::Read::read_to_end(&mut archive.by_name("graphic.mjs").unwrap(), &mut code).unwrap();
    assert_eq!(code, original);
    let rename = request(
        h.addr(),
        "PATCH",
        &format!("/api/v1/editor/library/{id}/name"),
        &[("If-Match", "\"1\"")],
        Some(json!({"name":"Later"})),
    )
    .await;
    assert_eq!(rename.status, 200, "{rename:?}");
    assert_eq!(binary(&h, url).await.1, zip);
    assert_eq!(lib.read_asset(&hash, "graphic.mjs").unwrap(), original);
    let (ct, body) = multipart("export.zip", &zip);
    let imported = request_raw(h.addr(), "POST", "/api/v1/editor/import/zip", &ct, &body).await;
    assert_eq!(imported.status, 200, "{imported:?}");
}
#[tokio::test(flavor = "multi_thread")]
async fn editor_exports_enforce_revisions_missing_jobs_and_strict_bodies() {
    let (h, id, _) = coded().await;
    let path = format!("/api/v1/editor/library/{id}/export");
    let body = json!({"graphicRevision":1,"requestId":"req","allowFontFallback":false});
    assert_eq!(h.post(&path, Some(body.clone())).await.status, 428);
    let stale = prepare(&h, &id, 99).await;
    assert_eq!(stale.status, 409, "{stale:?}");
    assert_eq!(stale.body["currentRevision"], 1);
    let malformed = request(
        h.addr(),
        "POST",
        &path,
        &[("If-Match", "\"1\"")],
        Some(json!({})),
    )
    .await;
    assert_eq!(malformed.status, 422, "{malformed:?}");
    assert!(malformed.is_problem());
    assert_eq!(
        prepare(&h, "00000000-0000-0000-0000-000000000000", 1)
            .await
            .status,
        404
    );
    for path in [
        "/api/v1/editor/exports/absent",
        "/api/v1/editor/artifacts/absent",
    ] {
        let r = h.get(path).await;
        assert_eq!(r.status, 404, "{r:?}");
        assert!(r.is_problem());
    }
    let doc = crate::editor::testing::example_document();
    h.state
        .editor
        .as_ref()
        .unwrap()
        .create(doc.clone())
        .await
        .unwrap();
    let r = request(
        h.addr(),
        "POST",
        &format!("/api/v1/editor/documents/{}/export", doc.id),
        &[("If-Match", "\"0\"")],
        Some(json!({"documentRevision":0,"requestId":"draft","allowFontFallback":false})),
    )
    .await;
    assert_eq!(r.status, 422, "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn coded_export_rechecks_hash_bound_font_attestation_without_rewriting_source() {
    let (h, id, _) = coded().await;
    let source = crate::editor::fonts::bundled()
        .iter()
        .find(|f| f.record.extension == crate::designed::FontExtension::Ttf)
        .unwrap();
    let mut bytes = source.bytes.to_vec();
    bytes.push(0);
    std::fs::write(h.rig.dir.join("coded-source/font.ttf"), &bytes).unwrap();
    h.state
        .library
        .as_ref()
        .unwrap()
        .import_folder(&h.rig.dir.join("coded-source"))
        .unwrap();
    let refused = prepare(&h, &id, 2).await;
    assert_eq!(refused.status, 200, "{refused:?}");
    assert_eq!(refused.body["checklist"]["fontEmbedding"], "fail");
    let (ct, body) = super::editor_assets::font_multipart(&bytes, &["true"]);
    assert_eq!(
        request_raw(h.addr(), "POST", "/api/v1/editor/fonts", &ct, &body)
            .await
            .status,
        200
    );
    let allowed = prepare(&h, &id, 2).await;
    assert_eq!(allowed.status, 200, "{allowed:?}");
    assert_eq!(
        allowed.body["checklist"]["fontEmbedding"], "pass",
        "{allowed:?}"
    );
    let (status, zip, _) = binary(
        &h,
        allowed.body["artifact"]["downloadUrl"].as_str().unwrap(),
    )
    .await;
    assert_eq!(status, 200);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    let mut packed = Vec::new();
    std::io::Read::read_to_end(&mut zip.by_name("font.ttf").unwrap(), &mut packed).unwrap();
    assert_eq!(packed, bytes);
}
