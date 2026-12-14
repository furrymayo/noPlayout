//! Designed HTTP export -> immutable artifact -> HTTP re-import, with real package validation.
use super::rig::*;
use crate::editor::{
    package::{self, Sources},
    runtime::RuntimeArtifact,
    testing::*,
};
use serde_json::json;
#[tokio::test(flavor = "multi_thread")]
async fn designed_export_download_reimport_preserves_the_saved_playback_document_and_schema() {
    let h = HttpRig::with_library_graphics(&[]).await;
    let original = example_document();
    let runtime = RuntimeArtifact::from_code(PLAYABLE_RUNTIME);
    let thumb = solid_png(original.raster.width, original.raster.height, [1, 2, 3]);
    let asset = |_: &str| Some(example_asset());
    let font = |_: &str| None;
    let built = package::build(&Sources {
        document: &original,
        revision: 1,
        runtime: &runtime,
        thumbnail_png: &thumb,
        asset: &asset,
        font: &font,
        allow_font_fallback: true,
    })
    .unwrap();
    let document = crate::designed::parse_document(&built.files[package::DOCUMENT_FILE]).unwrap();
    let lib = h.state.library.as_ref().unwrap();
    let version = package::publish(&built, &h.rig.dir.join("staging"), lib).unwrap();
    let editor = h.state.editor.as_ref().unwrap();
    editor.create(document.clone()).await.unwrap();
    editor
        .commit(
            document.id.clone(),
            0,
            document.clone(),
            version.content_hash,
        )
        .await
        .unwrap();
    let path = format!("/api/v1/editor/documents/{}/export", document.id);
    let body = json!({"documentRevision":1,"requestId":"designed-test","allowFontFallback":false});
    let r = request(
        h.addr(),
        "POST",
        &path,
        &[("If-Match", "\"1\"")],
        Some(body),
    )
    .await;
    assert_eq!(r.status, 200, "{r:?}");
    let url = r.body["artifact"]["downloadUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("no artifact: {r:?}"));
    let (status, bytes, _) = super::editor_exports::binary(&h, url).await;
    assert_eq!(status, 200);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let mut exported = Vec::new();
    std::io::Read::read_to_end(
        &mut zip.by_name(package::DOCUMENT_FILE).unwrap(),
        &mut exported,
    )
    .unwrap();
    assert_eq!(
        crate::designed::parse_document(&exported).unwrap(),
        document
    );
    let mut manifest = Vec::new();
    std::io::Read::read_to_end(
        &mut zip.by_name(package::MANIFEST_FILE).unwrap(),
        &mut manifest,
    )
    .unwrap();
    let manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
    assert_eq!(manifest["schema"], built.manifest["schema"]);
    let (ct, body) = multipart("designed.zip", &bytes);
    let imported = request_raw(h.addr(), "POST", "/api/v1/editor/import/zip", &ct, &body).await;
    assert_eq!(imported.status, 200, "{imported:?}");
    assert_eq!(imported.body["rows"][0]["kind"], "designed");
    let saved = h
        .get(&format!("/api/v1/editor/documents/{}", document.id))
        .await;
    assert_eq!(
        saved.body["document"],
        serde_json::to_value(&document).unwrap()
    );
    let mut changed = document.clone();
    changed.name = "Changed after preparation".into();
    let base = saved.body["revision"].as_u64().unwrap();
    let next = package::build(&Sources {
        document: &changed,
        revision: base + 1,
        runtime: &runtime,
        thumbnail_png: &thumb,
        asset: &asset,
        font: &font,
        allow_font_fallback: false,
    })
    .unwrap();
    let next = package::publish(&next, &h.rig.dir.join("staging"), lib).unwrap();
    editor
        .commit(document.id.clone(), base, changed, next.content_hash)
        .await
        .unwrap();
    assert_eq!(
        h.get(&format!("/api/v1/editor/documents/{}", document.id))
            .await
            .body["revision"],
        base + 1
    );
    assert_eq!(super::editor_exports::binary(&h, url).await.1, bytes);
}
