//! Real HTTP asset upload -> default Saver sources -> immutable package (fake capture only).
use super::rig::*;
use crate::editor::{
    runtime::RuntimeArtifact,
    save::{BoxFuture, Saver, Thumbnailer},
    testing::*,
};
use std::sync::{Arc, OnceLock};
pub(super) struct Capture;
#[tokio::test(flavor = "multi_thread")]
async fn attested_uploaded_font_remains_permitted_through_save_and_http_export() {
    let h = HttpRig::with_library_graphics(&[]).await;
    let font = crate::editor::fonts::bundled()
        .iter()
        .find(|f| f.record.extension == crate::designed::FontExtension::Ttf)
        .unwrap();
    let mut bytes = font.bytes.to_vec();
    bytes.push(0);
    let (ct, body) = super::editor_assets::font_multipart(&bytes, &["true"]);
    let upload = request_raw(h.addr(), "POST", "/api/v1/editor/fonts", &ct, &body).await;
    assert_eq!(upload.status, 200, "{upload:?}");
    let (ct, body) = multipart("asset.png", &example_asset());
    assert_eq!(
        request_raw(h.addr(), "POST", "/api/v1/editor/assets", &ct, &body)
            .await
            .status,
        200
    );
    let mut value = serde_json::to_value(example_document()).unwrap();
    value["fonts"] = serde_json::json!([upload.body]);
    for element in value["elements"].as_array_mut().unwrap() {
        if let Some(style) = element["properties"].get_mut("style")
            && let Some(font) = style.get_mut("font")
        {
            font["hash"] = upload.body["hash"].clone();
            font["family"] = upload.body["family"].clone();
        }
    }
    let doc: crate::designed::Document = serde_json::from_value(value).unwrap();
    let editor = h.state.editor.as_ref().unwrap();
    editor.create(doc.clone()).await.unwrap();
    let lib = h.state.library.as_ref().unwrap();
    let saver = Saver::new(
        editor.clone(),
        lib.clone(),
        h.rig.dir.join("editor/staging"),
        RuntimeArtifact::from_code(PLAYABLE_RUNTIME),
        Arc::new(Capture),
        Arc::new(OnceLock::new()),
    );
    saver.save(doc.id.clone(), 0, doc.clone()).await.unwrap();
    let exported=request(h.addr(),"POST",&format!("/api/v1/editor/documents/{}/export",doc.id),&[("If-Match","\"1\"")],Some(serde_json::json!({"documentRevision":1,"requestId":"attested-export","allowFontFallback":false}))).await;
    assert_eq!(exported.status, 200, "{exported:?}");
    assert_eq!(
        exported.body["checklist"]["fontEmbedding"], "pass",
        "{exported:?}"
    );
    assert!(exported.body["artifact"].is_object(), "{exported:?}");
}
impl Thumbnailer for Capture {
    fn capture(
        &self,
        doc: &crate::designed::Document,
    ) -> BoxFuture<'_, Result<Vec<u8>, crate::designed::api::Issue>> {
        let (w, h) = (doc.raster.width, doc.raster.height);
        Box::pin(async move { Ok(solid_png(w, h, [1, 2, 3])) })
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn uploaded_runtime_asset_reaches_the_saved_package_without_a_test_asset_resolver() {
    let h = HttpRig::with_library_graphics(&[]).await;
    let png = example_asset();
    let (ct, body) = multipart("asset.png", &png);
    let uploaded = request_raw(h.addr(), "POST", "/api/v1/editor/assets", &ct, &body).await;
    assert_eq!(uploaded.status, 200, "{uploaded:?}");
    let doc = example_document();
    let editor = h.state.editor.as_ref().unwrap();
    editor.create(doc.clone()).await.unwrap();
    let lib = h.state.library.as_ref().unwrap();
    let saver = Saver::new(
        editor.clone(),
        lib.clone(),
        h.rig.dir.join("editor").join("staging"),
        RuntimeArtifact::from_code(PLAYABLE_RUNTIME),
        Arc::new(Capture),
        Arc::new(OnceLock::new()),
    );
    let saved = saver.save(doc.id.clone(), 0, doc).await.unwrap();
    let hash = uploaded.body["hash"].as_str().unwrap();
    assert_eq!(
        lib.read_asset(&saved.package_hash, &format!("assets/{hash}.png"))
            .unwrap(),
        png
    );
}
