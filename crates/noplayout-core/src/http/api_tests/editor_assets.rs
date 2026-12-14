//! E2 fonts and runtime asset upload routes over the real HTTP rig.
use super::rig::*;
use serde_json::json;
#[tokio::test(flavor = "multi_thread")]
async fn editor_asset_upload_decodes_png_and_refuses_truncation_crc_and_trailing_data() {
    let h = HttpRig::with_library_graphics(&[]).await;
    let png = crate::editor::testing::solid_png(16, 16, [3, 4, 5]);
    let mut bad_crc = png.clone();
    bad_crc[32] ^= 1;
    let mut trailing = png.clone();
    trailing.extend_from_slice(b"extra");
    for bytes in [
        png[..33].to_vec(),
        png[..png.len() - 12].to_vec(),
        bad_crc,
        trailing,
    ] {
        let (ct, body) = multipart("image.png", &bytes);
        let result = request_raw(h.addr(), "POST", "/api/v1/editor/assets", &ct, &body).await;
        assert_eq!(result.status, 422, "{result:?}");
        assert!(result.is_problem());
        let hash = crate::editor::fonts::sha256(&bytes);
        assert!(
            !h.rig
                .dir
                .join("editor/uploads")
                .join(format!("{hash}.bin"))
                .exists()
        );
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn editor_fonts_list_and_upload_use_bundled_verdicts_and_refuse_woff2_and_corruption() {
    let h = HttpRig::with_library_graphics(&[]).await;
    let fonts = h.get("/api/v1/editor/fonts").await;
    assert_eq!(fonts.status, 200, "{fonts:?}");
    assert_eq!(
        fonts.body.as_array().unwrap().len(),
        crate::editor::fonts::bundled().len()
    );
    let font = crate::editor::fonts::bundled()
        .iter()
        .find(|f| f.record.extension == crate::designed::FontExtension::Ttf)
        .unwrap();
    let (ct, body) = multipart("font.ttf", font.bytes);
    let uploaded = request_raw(h.addr(), "POST", "/api/v1/editor/fonts", &ct, &body).await;
    assert_eq!(uploaded.status, 200, "{uploaded:?}");
    assert_eq!(uploaded.body, serde_json::to_value(&font.record).unwrap());
    for bytes in [
        b"not a font".as_slice(),
        b"wOF2corrupt".as_slice(),
        b"ttcfcorrupt".as_slice(),
    ] {
        let (ct, body) = multipart("font.ttf", bytes);
        let r = request_raw(h.addr(), "POST", "/api/v1/editor/fonts", &ct, &body).await;
        assert_eq!(r.status, 422, "{r:?}");
        assert!(r.is_problem());
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn editor_asset_upload_returns_declared_content_identity_and_rejects_invalid_dimensions() {
    let h = HttpRig::with_library_graphics(&[]).await;
    let png = crate::editor::testing::solid_png(16, 16, [2, 3, 4]);
    let (ct, body) = multipart("image.png", &png);
    let r = request_raw(h.addr(), "POST", "/api/v1/editor/assets", &ct, &body).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(
        r.body,
        json!({"hash":crate::editor::fonts::sha256(&png),"asset":{"mediaType":"image/png","extension":"png"}})
    );
    assert_eq!(
        request_raw(h.addr(), "POST", "/api/v1/editor/assets", &ct, &body)
            .await
            .body,
        r.body
    );
    let mut invalid = png.clone();
    invalid[16..20].copy_from_slice(&8193u32.to_be_bytes());
    for bytes in [b"garbage".to_vec(), invalid] {
        let (ct, body) = multipart("image.png", &bytes);
        let r = request_raw(h.addr(), "POST", "/api/v1/editor/assets", &ct, &body).await;
        assert_eq!(r.status, 422, "{r:?}");
        assert!(r.is_problem());
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn editor_uploads_bound_files_and_return_problems_for_non_multipart() {
    let h = HttpRig::with_library_graphics(&[]).await;
    for path in ["/api/v1/editor/fonts", "/api/v1/editor/assets"] {
        let missing = h.post(path, Some(json!({}))).await;
        assert_eq!(missing.status, 422, "{missing:?}");
        assert!(missing.is_problem());
        let bytes = vec![0; 16 * 1024 * 1024 + 1];
        let (ct, body) = multipart("oversize", &bytes);
        let r = request_raw(h.addr(), "POST", path, &ct, &body).await;
        assert_eq!(r.status, 413, "{r:?}");
        assert!(r.is_problem());
    }
}
