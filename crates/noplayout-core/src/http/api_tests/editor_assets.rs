//! E2 fonts and runtime asset upload routes over the real HTTP rig.
use super::rig::*;
use serde_json::json;
#[tokio::test(flavor = "multi_thread")]
async fn font_attestation_never_overrides_restricted_bitmap_editable_or_unknown_flags() {
    let h = HttpRig::with_library_graphics(&[]).await;
    let source = crate::editor::fonts::bundled()
        .iter()
        .find(|f| f.record.extension == crate::designed::FontExtension::Ttf)
        .unwrap();
    let count = u16::from_be_bytes(source.bytes[4..6].try_into().unwrap()) as usize;
    let table = source.bytes[12..12 + count * 16]
        .as_chunks::<16>()
        .0
        .iter()
        .find(|entry| &entry[..4] == b"OS/2")
        .unwrap();
    let offset = u32::from_be_bytes(table[8..12].try_into().unwrap()) as usize;
    for flags in [0x0002u16, 0x0004, 0x0008, 0x0200] {
        let mut bytes = source.bytes.to_vec();
        bytes[offset + 8..offset + 10].copy_from_slice(&flags.to_be_bytes());
        let (ct, body) = font_multipart(&bytes, &["true"]);
        let r = request_raw(h.addr(), "POST", "/api/v1/editor/fonts", &ct, &body).await;
        assert_eq!(r.status, 200, "{r:?}");
        assert_eq!(r.body["embedding"]["verdict"], "forbidden", "{r:?}");
    }
    let mut bytes = source.bytes.to_vec();
    bytes[offset..offset + 2].copy_from_slice(&99u16.to_be_bytes());
    let (ct, body) = font_multipart(&bytes, &["true"]);
    let unknown = request_raw(h.addr(), "POST", "/api/v1/editor/fonts", &ct, &body).await;
    assert_eq!(unknown.status, 422, "{unknown:?}");
    let (ct, mut body) = font_multipart(source.bytes, &["true"]);
    let marker = b"name=\"redistributionConfirmed\"";
    let end = body
        .windows(marker.len())
        .position(|w| w == marker)
        .unwrap()
        + marker.len();
    body.splice(end..end, b"; filename=\"claim.txt\"".iter().copied());
    assert_eq!(
        request_raw(h.addr(), "POST", "/api/v1/editor/fonts", &ct, &body)
            .await
            .status,
        422
    );
}
pub(super) fn font_multipart(bytes: &[u8], confirmations: &[&str]) -> (String, Vec<u8>) {
    let (ct, mut body) = multipart("font.ttf", bytes);
    let boundary = ct.strip_prefix("multipart/form-data; boundary=").unwrap();
    let end = format!("--{boundary}--\r\n");
    body.truncate(body.len() - end.len());
    for value in confirmations {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"redistributionConfirmed\"\r\n\r\n{value}\r\n").as_bytes());
    }
    body.extend_from_slice(end.as_bytes());
    (ct, body)
}
#[tokio::test(flavor = "multi_thread")]
async fn font_attestation_is_explicit_strict_and_persisted_by_content_hash() {
    let h = HttpRig::with_library_graphics(&[]).await;
    let font = crate::editor::fonts::bundled()
        .iter()
        .find(|f| f.record.extension == crate::designed::FontExtension::Ttf)
        .unwrap();
    let mut bytes = font.bytes.to_vec();
    bytes.push(0); // valid sfnt, no longer a reviewed byte hash
    for fields in [
        vec![],
        vec!["true", "true"],
        vec!["TRUE"],
        vec!["1"],
        vec![" true"],
        vec![""],
    ] {
        let (ct, body) = font_multipart(&bytes, &fields);
        let r = request_raw(h.addr(), "POST", "/api/v1/editor/fonts", &ct, &body).await;
        assert_eq!(r.status, 422, "{r:?}");
        assert!(r.is_problem());
    }
    for (confirmed, licence, verdict) in [
        ("false", "unknown", "forbidden"),
        ("true", "attested", "allowed"),
        ("false", "unknown", "forbidden"),
    ] {
        let (ct, body) = font_multipart(&bytes, &[confirmed]);
        let r = request_raw(h.addr(), "POST", "/api/v1/editor/fonts", &ct, &body).await;
        assert_eq!(r.status, 200, "{r:?}");
        assert_eq!(r.body["embedding"]["licence"], licence);
        assert_eq!(r.body["embedding"]["verdict"], verdict);
        let store = crate::editor::uploads::Uploads::open(&h.rig.dir.join("editor")).unwrap();
        let loaded = store
            .font(r.body["hash"].as_str().unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(serde_json::to_value(loaded.record).unwrap(), r.body);
        let listed = h.get("/api/v1/editor/fonts").await;
        assert!(listed.body.as_array().unwrap().iter().any(|f| f == &r.body));
    }
}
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
    let (ct, body) = font_multipart(font.bytes, &["true"]);
    let uploaded = request_raw(h.addr(), "POST", "/api/v1/editor/fonts", &ct, &body).await;
    assert_eq!(uploaded.status, 200, "{uploaded:?}");
    assert_eq!(uploaded.body, serde_json::to_value(&font.record).unwrap());
    for bytes in [
        b"not a font".as_slice(),
        b"wOF2corrupt".as_slice(),
        b"ttcfcorrupt".as_slice(),
    ] {
        let (ct, body) = font_multipart(bytes, &["true"]);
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
