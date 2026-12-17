//! Playout engine tests (ADR 0122/0123): real host-bus actors with a fake graphic page that
//! answers Results, real show files through the fs layer (`FaultFs` for faults), a fake channel
//! gate. The fixture-driven smoke uses the real library.

mod channels_events;
mod edits;
pub(crate) mod links;
mod ops;
mod publication;
mod restore;
mod review2;
pub(crate) mod rig;
mod rosstalk_ops;
mod shows;
mod smoke;
mod take_sequence;
mod takeid;
mod variables;
