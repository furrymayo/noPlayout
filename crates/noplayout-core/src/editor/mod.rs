//! Editor-only services; no channel/output authority or renderer timing dependency.
mod store;
pub use store::{EditorError, EditorHandle, Publication};
