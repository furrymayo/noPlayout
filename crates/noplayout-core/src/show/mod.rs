//! Pure show/rundown model (ADR 0117–0118, 0171). [`Show`] is the persisted v2 document;
//! [`Rundown`] owns a validated document, lookup indexes and the edit journal.
//! Wrap one `Rundown` in the playout actor: immutable `document()` / `item_by_take_id()`
//! reads, `apply(Edit)` mutations returning [`Change`], and `undo()` / `redo()`.
//! No file, network, runtime or playout actions happen here.
//!
//! `Position::end(group)` appends to that group's block; `after` inserts below an
//! item in the same block. `Edit::Add` assigns ids/numbers; `Insert` validates exact
//! numbers; `Paste`/`Import` remap conflicts. The immutable document is ready for
//! serialization. Failed edits are atomic; noops do not consume revision/history.
//! Data-panel typing uses `edit_data_field` with the actor's monotonic timestamp;
//! ordinary `apply(PatchData)` calls do not coalesce. `store_on_air` stores only the
//! opaque saved-file field and is intentionally outside editing history.
//!
//! Persistence, the actor and live playout are `crate::playout` (M4-D1, ADR 0122/0123);
//! [`limits`] holds the whole-show size caps that service applies at its trust boundary.
//! Opaque dataSources/mappings stay uninterpreted until M4.5 (STATUS.md); this module never
//! performs a graphics or data-source action.

mod document;
mod journal;
pub mod limits;
mod model;
mod numbering;
pub use document::*;
pub use journal::{DATA_COALESCE_WINDOW, UNDO_BYTES, UNDO_DEPTH};
pub use model::*;
pub use numbering::*;
