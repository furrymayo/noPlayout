//! The generated OpenAPI document (ADR 0027, ADR 0125 §6): `/api/openapi.json` and the Scalar
//! reference at `/api/docs`. `/api/v1` routes registered through `utoipa_axum::routes!` are in
//! the document by construction; the legacy output/internal routes and the settings routes are
//! annotated and merged here. A test asserts every `/api/v1` route answers and every expected
//! route is documented.

use axum::Router;
use axum::http::header;
use axum::response::{Html, IntoResponse};
use axum::routing::get;
use std::sync::Arc;
use utoipa::OpenApi;

/// The legacy routes of `http.rs` (M2 output controls and the loopback internal routes).
#[derive(OpenApi)]
#[openapi(
    info(
        title = "noPlayout API",
        description = "The noPlayout engine's control API (`/api/v1`) and event socket (`/ws/events`). The OGraf Server API is served at `/ograf/v1` per its own specification.",
        license(name = "Apache-2.0")
    ),
    paths(super::ndi_check, super::test_pattern, super::shutdown, super::ctl),
    components(schemas(super::ApiProblem, super::ListenerStatus, crate::diagnostics::Bundle,
        crate::show::ItemLink, noplayout_datasource::Variable,
        crate::playout::VariableChanged, crate::playout::VariablesEvent, crate::playout::VariableDeleted)),
    tags(
        (name = "health", description = "Health and diagnostics"),
        (name = "playout", description = "Playout state"),
        (name = "rundown", description = "Rundown operations and edits"),
        (name = "takeid", description = "Take ID routes (D-005, D-032)"),
        (name = "library", description = "The graphics library"),
        (name = "variables", description = "Show variables and frozen linked-field contracts (S1)"),
        (name = "media", description = "Web-linked images pinned to a local copy (ADR 0177, D-064)"),
        (name = "shows", description = "Show files"),
        (name = "restore", description = "The cold-start restore offer"),
        (name = "settings", description = "Per-computer settings (ADR 0115)"),
        (name = "outputs", description = "Output controls (M2)"),
        (name = "internal", description = "Loopback-only routes needing the launch token"),
        (name = "events", description = "The event WebSocket")
    )
)]
struct LegacyDoc;

/// The whole document: the routed paths plus the legacy and settings annotations.
pub fn document(routed: utoipa::openapi::OpenApi) -> utoipa::openapi::OpenApi {
    let mut doc = LegacyDoc::openapi();
    doc.merge(routed);
    doc.merge(crate::settings::openapi());
    doc.info.version = env!("CARGO_PKG_VERSION").into();
    doc
}

/// `/api/openapi.json` and `/api/docs`.
pub fn router(doc: utoipa::openapi::OpenApi) -> Router {
    let json = Arc::new(doc.to_json().unwrap_or_default());
    let html = Arc::new(
        utoipa_scalar::Scalar::new(doc)
            .title("noPlayout API")
            .to_html(),
    );
    Router::new()
        .route(
            "/api/openapi.json",
            get(move || {
                let json = json.clone();
                async move {
                    (
                        [(header::CONTENT_TYPE, "application/json")],
                        json.as_str().to_owned(),
                    )
                        .into_response()
                }
            }),
        )
        .route(
            "/api/docs",
            get(move || {
                let html = html.clone();
                async move { Html(html.as_str().to_owned()) }
            }),
        )
}
