//! Real HTTP asset upload -> default Saver sources -> immutable package (fake capture only).
use super::rig::*;
use crate::editor::{
    runtime::RuntimeArtifact,
    save::{BoxFuture, Saver, Thumbnailer},
    testing::*,
};
use std::sync::{Arc, OnceLock};
struct Capture;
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
