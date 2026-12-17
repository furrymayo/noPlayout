//! M4-E route tests: the real engine router over the playout service with a fake page (the
//! playout test rig), real sockets, the OGraf conformance walk, the event socket, the access
//! gate and the OpenAPI completeness check.

mod editor_assets;
mod editor_designed_export;
mod editor_exports;
mod editor_library;
mod editor_links;
mod editor_matrix;
mod editor_transfer;
mod editor_upload_publication;
mod events;
mod gate;
mod import_logging;
mod library_add;
mod links;
mod monitor_access;
mod ograf;
mod openapi;
mod rig;
mod rotation;
mod rotation_cancellation;
mod routes;
mod upload_drain;
mod variables;
mod wire_fixtures;
