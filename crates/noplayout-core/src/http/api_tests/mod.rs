//! M4-E route tests: the real engine router over the playout service with a fake page (the
//! playout test rig), real sockets, the OGraf conformance walk, the event socket, the access
//! gate and the OpenAPI completeness check.

mod events;
mod gate;
mod ograf;
mod openapi;
mod rig;
mod routes;
mod wire_fixtures;
