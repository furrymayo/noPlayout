//! Capture registrations share the existing preview availability gate; no new capability.
#[test]
fn frozen_capture_routes_share_the_existing_preview_availability_gate() {
    let (_, enabled) = noplayout_core::http::editor::preview_router(true).split_for_parts();
    let (_, disabled) = noplayout_core::http::editor::preview_router(false).split_for_parts();
    let enabled = serde_json::to_value(enabled).unwrap();
    let disabled = serde_json::to_value(disabled).unwrap();
    for (path, method) in [
        ("/api/v1/editor/preview/leases/{leaseId}/capture", "post"),
        (
            "/api/v1/editor/preview/leases/{leaseId}/capture-current",
            "post",
        ),
        ("/api/v1/editor/captures/{captureId}", "get"),
    ] {
        assert!(
            enabled["paths"][path][method].is_object(),
            "missing {method} {path}"
        );
        assert!(disabled["paths"][path].is_null(), "not available: {path}");
    }
}
