//! D4 contract only: no server, renderer or native capability is implemented here.
use noplayout_core::designed::api;
use serde_json::json;

#[test]
fn d4_presentation_roundtrip_requires_draft_identity_and_rejects_extras() {
    let value = json!({"kind":"setPresentation","leaseId":"lease","documentRevision":2,"requestId":"presentation","editSequence":4,"draftHash":"d".repeat(64),"hiddenElementIds":["title"]});
    let command: api::PreviewCommand = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(command).unwrap(), value);
    for key in [
        "leaseId",
        "documentRevision",
        "requestId",
        "editSequence",
        "draftHash",
        "hiddenElementIds",
    ] {
        let mut missing = value.clone();
        missing.as_object_mut().unwrap().remove(key);
        assert!(
            serde_json::from_value::<api::PreviewCommand>(missing).is_err(),
            "accepted missing {key}"
        );
    }
    for key in ["channel", "clean", "document", "referenceImage"] {
        let mut extra = value.clone();
        extra[key] = json!(true);
        assert!(
            serde_json::from_value::<api::PreviewCommand>(extra).is_err(),
            "accepted extra {key}"
        );
    }
    let mut invalid = value;
    invalid["hiddenElementIds"] = json!([12]);
    assert!(serde_json::from_value::<api::PreviewCommand>(invalid).is_err());
}

#[test]
fn d4_reference_and_presentation_routes_match_snapshot_and_preserve_clean_capture() {
    let snapshot: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/designed/contracts/routes.json"
    ))
    .unwrap();
    assert_eq!(serde_json::to_value(api::ROUTES).unwrap(), snapshot);
    for (name, method, path, content, request, response) in [
        (
            "referenceUpload",
            "POST",
            "/api/v1/editor/references",
            "multipart/form-data",
            "MultipartFile",
            "UploadedAsset",
        ),
        (
            "referenceDownload",
            "GET",
            "/api/v1/editor/references/{hash}",
            "none",
            "none",
            "PNG",
        ),
        (
            "previewPresentation",
            "POST",
            "/api/v1/editor/preview/leases/{leaseId}/presentation",
            "application/json",
            "PreviewCommand:setPresentation",
            "PreviewStatus",
        ),
    ] {
        let route = api::ROUTES
            .iter()
            .find(|r| r.name == name)
            .expect("D4 route missing");
        assert_eq!(
            (
                route.method,
                route.path,
                route.content_type,
                route.request,
                route.response
            ),
            (method, path, content, request, response)
        );
        assert!(!route.if_match);
        assert_eq!(route.transport, "http");
    }
    let clean = json!({"kind":"capture","leaseId":"lease","documentRevision":2,"requestId":"clean","editSequence":4,"draftHash":"d".repeat(64),"format":"png","segmentId":"in","timeMs":0.0,"clean":true});
    assert!(serde_json::from_value::<api::PreviewCommand>(clean.clone()).is_ok());
    let mut polluted = clean;
    polluted["hiddenElementIds"] = json!(["title"]);
    assert!(serde_json::from_value::<api::PreviewCommand>(polluted).is_err());
}
