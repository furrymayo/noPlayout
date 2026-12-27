//! M4-E route tests: the real engine router over the playout service with a fake page (the
//! playout test rig), real sockets, the OGraf conformance walk, the event socket, the access
//! gate and the OpenAPI completeness check.

mod events;
mod gate;
mod import_logging;
mod library_add;
mod links;
mod m6_ports;
mod monitor_access;
mod ograf;
mod openapi;
mod rig;
mod rotation;
mod rotation_cancellation;
mod routes;
mod variables;
mod wire_fixtures;
