//! Pure show variable model, runtime store, clock arithmetic and field formats (ADR 0171–0173).
//! All times and generated identities come from the caller; this crate performs no I/O.
// TODO(M4.5): transports, framework and capture/replay. (STATUS.md, "Skeleton crates")
pub mod clock;
pub mod format;
pub mod store;
pub mod variable;
pub use clock::{Clock, ClockDirection};
pub use format::LinkFormat;
pub use store::VariableStore;
pub use variable::*;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod validation_tests;
