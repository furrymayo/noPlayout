//! One error shape for every `PlayoutHandle` method (ADR 0123 §1): a `kind` package E maps to
//! an HTTP status without string matching, and a plain message in UI.md rev 4's words. Field
//! errors (a custom action payload that fails its schema) ride along for the 422 body.

use serde::Serialize;
use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// No such item, Take ID, show or running channel (404).
    NotFound,
    /// The engine's state refuses it: on air when it must be clear, last item, undo guard (409).
    Conflict,
    /// The request is malformed: reserved layer, unknown action, payload fails its schema (422).
    Invalid,
    /// The op needs an on-air instance and there is none (409 in E; UI.md §2.10 wording).
    NotOnAir,
    /// The channel is being changed by a settings transaction (409/503, E's choice).
    Held,
    /// The engine cannot take playout ops yet: the restore prompt is unanswered (409/503).
    Busy,
    /// Something the engine could not do: a channel that did not answer, a save that failed.
    Failed,
    /// A frozen S1-links contract that has no implementation yet (501).
    NotImplemented,
}

/// One field of a payload or document that failed, by JSON path (`/points`).
pub type FieldError = crate::show::ValidationError;

#[derive(Debug, Clone, PartialEq, Serialize, thiserror::Error)]
#[error("{message}")]
pub struct PlayoutError {
    pub kind: ErrorKind,
    pub message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldError>,
    /// Structured facts a client acts on without parsing `message` (GAP-E1, ADR 0137 §1): a
    /// Take ID conflict carries `{number, holderItemId, holderName, nextFree?, options[]}` so the
    /// rundown can offer "Use 16 (next free)" and "Swap with Scorebug". Flattened into the
    /// problem body by `ApiProblem`. Never paths, tokens or raw error text.
    #[serde(flatten, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

impl PlayoutError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            fields: vec![],
            extra: Map::new(),
        }
    }
    pub fn with_fields(mut self, fields: Vec<FieldError>) -> Self {
        self.fields = fields;
        self
    }
    pub fn with_extra(mut self, key: &str, value: Value) -> Self {
        self.extra.insert(key.to_owned(), value);
        self
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, message)
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Conflict, message)
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Invalid, message)
    }
    pub fn not_on_air(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotOnAir, message)
    }
    pub fn held(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Held, message)
    }
    pub fn busy(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Busy, message)
    }
    pub fn failed(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Failed, message)
    }
}

impl From<crate::show::ShowError> for PlayoutError {
    fn from(e: crate::show::ShowError) -> Self {
        use crate::show::ShowError as S;
        let kind = match &e {
            S::ItemNotFound(_) | S::GroupNotFound(_) | S::KeyNotFound(_) => ErrorKind::NotFound,
            S::TakeIdTaken { .. } | S::TakeIdsExhausted => ErrorKind::Conflict,
            S::InvalidPosition | S::Invalid(_) | S::InvalidRenumber => ErrorKind::Invalid,
        };
        let fields = match &e {
            S::Invalid(errors) => errors.clone(),
            _ => vec![],
        };
        let mut error = Self::new(kind, e.message()).with_fields(fields);
        if let S::TakeIdTaken {
            number,
            holder_item_id,
            holder_name,
            next_free,
        } = &e
        {
            error = error
                .with_extra("number", Value::from(*number))
                .with_extra("holderItemId", Value::from(holder_item_id.to_string()))
                .with_extra("holderName", Value::from(holder_name.clone()))
                .with_extra("options", Value::from(e.options()));
            if let Some(n) = next_free {
                error = error.with_extra("nextFree", Value::from(*n));
            }
        }
        error
    }
}

/// User-facing words. UI.md rev 4 texts are quoted as written; the rest carry
/// `// WORDING: Usopp to confirm`.
pub mod wording {

    pub const NO_OPEN_SHOW: &str = "No show is open."; // WORDING: S1 brief
    /// UI.md §2.7 / §2.10, `{n}` is the Take ID.
    pub const NO_ITEM_IN_SHOW: &str = "No item {n} in this show";
    /// UI.md §6 Events line, `{n}` is the Take ID.
    pub const TAKE_ID_NOT_FOUND: &str = "Take ID {n} not found (nothing taken)";
    /// UI.md §2.10, `{item}` is "10 Scorebug".
    pub const ITEM_NOT_ON_AIR: &str = "{item} isn't on air";
    /// UI.md §2.5 (a rundown row whose graphic the library no longer has).
    pub const GRAPHIC_MISSING: &str = "This graphic is no longer in the library.";
    /// Package decision 3.
    pub const CLEAR_BEFORE_OPEN: &str = "Clear the graphics on air before opening another show."; // WORDING: Usopp to confirm
    /// Package decision 5.
    pub const ANSWER_RESTORE_FIRST: &str = "Answer the restore prompt first."; // WORDING: Usopp to confirm
    /// Package decision 7 (TAKE & ADVANCE at the last item; UI.md §2.2 "Disabled on the last item").
    pub const LAST_ITEM: &str = "This is the last item."; // WORDING: Usopp to confirm
    /// Package decision 12, `{n}` is the channel id.
    pub const CHANNEL_HELD: &str = "Channel {n} is being changed. Try again in a moment."; // WORDING: Usopp to confirm
    /// Package decision 12, `{n}` is the channel id.
    pub const CHANNEL_NOT_RUNNING: &str = "Channel {n} isn't running."; // WORDING: Usopp to confirm
    /// Package decision 11, `{item}` is "10 Scorebug"; `{op}` is Undo or Redo.
    pub const UNDO_WOULD_REMOVE: &str = "{op} would remove {item}, which is on air."; // WORDING: Usopp to confirm
    pub const UNDO_WOULD_CHANGE: &str = "{op} would change {item}, which is on air."; // WORDING: Usopp to confirm
    pub const NOTHING_SELECTED: &str = "Nothing is selected."; // WORDING: Usopp to confirm
    /// Package R (`UP` / `DOWN` on an empty show).
    pub const SHOW_EMPTY: &str = "This show has no items."; // WORDING: Usopp to confirm
    /// `{n}` is the channel id.
    pub const NOTHING_CUED: &str = "Nothing is cued on Channel {n}."; // WORDING: Usopp to confirm
    pub const NOTHING_ON_AIR: &str = "Nothing is on air."; // WORDING: Usopp to confirm
    /// `{n}` channel id, `{layer}` layer number.
    pub const NOTHING_ON_LAYER: &str = "Nothing is on air on Channel {n} · Layer {layer}."; // WORDING: Usopp to confirm
    /// UI.md §2.3 "NEXT STEP disabled on the last step".
    pub const LAST_STEP: &str = "This is the last step."; // WORDING: Usopp to confirm
    /// TAKE with a layer selector (GAP-E2): a layer is an on-air occupant, not an item.
    pub const LAYER_IS_NOT_AN_ITEM: &str = "Choose an item to take, not a layer."; // WORDING: Usopp to confirm
    pub const LAYER_RESERVED: &str = "Layer 999 is reserved for the test pattern."; // WORDING: Usopp to confirm
    /// `{id}` is the action id.
    pub const NO_SUCH_ACTION: &str = "This graphic has no action called {id}."; // WORDING: Usopp to confirm
    pub const CHECK_FIELDS: &str = "Check the highlighted fields."; // WORDING: Usopp to confirm
    pub const SHOW_NOT_FOUND: &str = "That show isn't in the shows folder."; // WORDING: Usopp to confirm
    pub const SHOW_FILE_UNREADABLE: &str = "This show file can't be read."; // WORDING: Usopp to confirm
    pub const SHOW_FILE_INVALID: &str = "This show file isn't a valid noPlayout show."; // WORDING: Usopp to confirm
    pub const SHOW_NAME_EMPTY: &str = "Enter a show name."; // WORDING: Usopp to confirm
    pub const SAVE_FAILED: &str = "The show couldn't be saved. noPlayout keeps trying."; // WORDING: Usopp to confirm
    pub const CHANNEL_NOT_ANSWERING: &str = "The channel didn't answer. Try again."; // WORDING: Usopp to confirm
    pub const ENGINE_NOT_ANSWERING: &str = "noPlayout didn't answer. Try again."; // WORDING: Usopp to confirm
    pub const ENGINE_STOPPED: &str = "noPlayout has stopped."; // WORDING: Usopp to confirm
    pub const NO_PENDING_CHANGES: &str = "There are no changes to send."; // WORDING: Usopp to confirm
    pub const ACTIONS_UNKNOWN: &str = "This graphic's actions aren't known to noPlayout."; // WORDING: Usopp to confirm
    /// Restore offer note for a channel that is not running, `{n}` channel id.
    pub const CHANNEL_SKIPPED: &str = "Channel {n} isn't running, so its graphics can't come back."; // WORDING: Usopp to confirm
    /// An OGraf Server API call named an instance the layer no longer holds (decision 15).
    pub const INSTANCE_GONE: &str = "That graphic instance is no longer on air."; // WORDING: Usopp to confirm
    /// Restore outcome note for a channel that could not be seeded, `{n}` channel id.
    pub const CHANNEL_NOT_RESTORED: &str =
        "Channel {n} couldn't bring its graphics back. They're offered again at the next start."; // WORDING: Usopp to confirm
    /// PLAN §2.13.2 Health warning above 50,000 journal entries; `{name}`, `{s}` seconds.
    pub const RESTORE_WOULD_TAKE: &str = "Restoring {name} after a crash would take about {s} s";
    /// Default show name at start (package decision 2).
    pub const UNTITLED_SHOW: &str = "Untitled show";
    /// On-air strip name of an instance not from the rundown (PLAN §2.9.1); `{name}` graphic name.
    pub const API_INSTANCE: &str = "API: {name}";

    pub fn fill(template: &str, pairs: &[(&str, &str)]) -> String {
        let mut s = template.to_owned();
        for (k, v) in pairs {
            s = s.replace(&format!("{{{k}}}"), v);
        }
        s
    }

    /// Web images (D-064, ADR 0177). Plain placeholders until Usopp's approved copy is applied
    /// verbatim; none of them ever carries an address or a response body (§4.7). Vocabulary:
    /// the thing is a "web image" and what was typed is a "web address"; "linked" means a
    /// variable link (S1), never this.
    pub mod media {
        /// Amber delivery warning; `{label}` is the field's label (quoted when it is the key).
        // TODO(D-064 wording: Usopp t_47902514)
        pub const NOT_SAVED: &str = "{label}: this web image isn't saved for offline use yet.";
        /// Red delivery warning: the web address isn't allowed and the field was blanked.
        // TODO(D-064 wording: Usopp t_47902514)
        pub const REFUSED: &str =
            "{label}: this web image's address isn't allowed, so it shows nothing.";
        /// Red delivery warning: the website's answer wasn't a usable image (wrong type, too
        /// large, unsafe SVG) and there is no saved copy, so the field was blanked.
        // TODO(D-064 wording: Usopp t_47902514)
        pub const REJECTED: &str = "{label}: this web image can't be used, so it shows nothing.";
        /// Soft warning on a saved copy above 2048 × 2048 (§4.5).
        // TODO(D-064 wording: Usopp t_47902514)
        pub const LARGE_IMAGE: &str = "This web image is large; the show computer may slow down.";
        /// Show open found different bytes behind a saved copy (§6.2a).
        // TODO(D-064 wording: Usopp t_47902514)
        pub const CHANGED_SINCE_SAVED: &str = "The web image changed since the show was saved.";
        /// The preflight line at show open (§6.2d); `{saved}` and `{total}` are counts.
        // TODO(D-064 wording: Usopp t_47902514)
        pub const PREFLIGHT: &str = "{saved} of {total} web images are saved for offline use.";
        /// 403 on the LAN approval routes for a remote scope client (§5.3).
        // TODO(D-064 wording: Usopp t_47902514)
        pub const APPROVE_ON_PLAYOUT_COMPUTER: &str =
            "Allow this local-network device on the playout computer.";
        /// 404: refresh / use-previous for a web address no item uses (§4.8).
        // TODO(D-064 wording: Usopp t_47902514)
        pub const ADDRESS_NOT_IN_SHOW: &str = "That web address isn't in this show.";
        /// 409: "Use previous image" without a previous copy.
        // TODO(D-064 wording: Usopp t_47902514)
        pub const NO_PREVIOUS_IMAGE: &str = "There is no previous image to use.";
        /// 409: the previous copy is not on this computer any more.
        // TODO(D-064 wording: Usopp t_47902514)
        pub const PREVIOUS_COPY_MISSING: &str =
            "The previous image isn't on this computer anymore.";
        /// 422: a local-network device entry that is not `host:port`.
        // TODO(D-064 wording: Usopp t_47902514)
        pub const LAN_HOST_INVALID: &str = "Enter the device as host:port.";
        /// Settings validation for `media.lanImageHosts`.
        // TODO(D-064 wording: Usopp t_47902514)
        pub const LAN_HOSTS_TOO_MANY: &str =
            "Too many allowed local-network devices (the limit is 64).";
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_serialize_camel_case_and_show_errors_map_to_kinds() {
        let e = PlayoutError::not_found(wording::fill(wording::NO_ITEM_IN_SHOW, &[("n", "47")]));
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["kind"], "notFound");
        assert_eq!(v["message"], "No item 47 in this show");
        assert!(v.get("fields").is_none());
        let e: PlayoutError = crate::show::ShowError::Invalid(vec![FieldError {
            path: "items[0].takeId".into(),
            message: "Duplicate Take ID.".into(),
        }])
        .into();
        assert_eq!(e.kind, ErrorKind::Invalid);
        assert_eq!(e.fields.len(), 1);
        let e: PlayoutError = crate::show::ShowError::ItemNotFound(uuid::Uuid::now_v7()).into();
        assert_eq!(
            (e.kind, e.message.as_str()),
            (ErrorKind::NotFound, "Item not found.")
        );
        assert_eq!(
            wording::fill(wording::ITEM_NOT_ON_AIR, &[("item", "10 Scorebug")]),
            "10 Scorebug isn't on air"
        );
    }

    /// GAP-E1: a Take ID conflict keeps its holder, the next free number and the options
    /// through `PlayoutError`, flattened beside `kind` and `message`.
    #[test]
    fn take_id_conflicts_keep_their_options_as_structured_extra() {
        let holder = uuid::Uuid::now_v7();
        let e: PlayoutError = crate::show::ShowError::TakeIdTaken {
            number: 10,
            holder_item_id: holder,
            holder_name: "Scorebug".into(),
            next_free: Some(16),
        }
        .into();
        assert_eq!(e.kind, ErrorKind::Conflict);
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["message"], "10 is already Scorebug.");
        assert_eq!(v["number"], 10);
        assert_eq!(v["holderItemId"], holder.to_string());
        assert_eq!(v["holderName"], "Scorebug");
        assert_eq!(v["nextFree"], 16);
        assert_eq!(
            v["options"],
            serde_json::json!(["Use 16 (next free)", "Swap with Scorebug"])
        );
        // Without a free number there is no `nextFree` and one option.
        let e: PlayoutError = crate::show::ShowError::TakeIdTaken {
            number: 10,
            holder_item_id: holder,
            holder_name: "Scorebug".into(),
            next_free: None,
        }
        .into();
        let v = serde_json::to_value(&e).unwrap();
        assert!(v.get("nextFree").is_none());
        assert_eq!(v["options"], serde_json::json!(["Swap with Scorebug"]));
        // Other errors carry no extra at all.
        let v = serde_json::to_value(PlayoutError::not_found("x")).unwrap();
        assert_eq!(v.as_object().unwrap().len(), 2, "{v}");
    }
}
