//! One error model for `/api/v1` and `/ograf/v1` (ADR 0125 §1): RFC 7807 `application/problem+json`
//! `{type, title, status, detail?, errors?}` whose `title` is the plain UI.md message. The
//! `PlayoutError.kind` → status mapping lives here and nowhere else; `/ograf/v1` adds its 550
//! for a graphic-method failure on top (`ApiProblem::graphic_failed`).

use crate::playout::{ErrorKind, FieldError, PlayoutError};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::{Map, Value};

/// `Retry-After` (seconds) a `Held` refusal carries: the settings transaction holding the
/// channel is short.
pub const HELD_RETRY_AFTER_SECONDS: u32 = 1;

/// Words UI.md rev 4 has none for.
pub mod wording {
    pub const LINKS_PENDING: &str = "Not implemented until linked fields (S1-links)"; // WORDING: S1 brief
    pub const BODY_NOT_JSON: &str = "The request body isn't valid JSON."; // WORDING: Usopp to confirm
    pub const BODY_TOO_LARGE: &str = "The request is too large."; // WORDING: Usopp to confirm
    pub const BODY_MISSING_FIELDS: &str = "The request is missing required fields."; // WORDING: Usopp to confirm
    pub const ENGINE_STARTING: &str = "noPlayout is still starting. Try again in a moment."; // WORDING: Usopp to confirm
    pub const GRAPHIC_NOT_IN_LIBRARY: &str = "This graphic isn't in the library."; // WORDING: Usopp to confirm
    pub const GRAPHIC_IN_USE: &str =
        "This graphic is in use. Take it off air and remove it from the rundown first."; // WORDING: Usopp to confirm
    pub const GRAPHIC_FAILED: &str = "The graphic reported an error."; // WORDING: Usopp to confirm
    pub const NO_RESULT_FROM_GRAPHIC: &str = "The graphic didn't answer in time."; // WORDING: Usopp to confirm
    pub const IMPORT_FAILED: &str = "This package can't be imported."; // WORDING: Usopp to confirm
    pub const IMPORT_NOT_A_ZIP: &str = "Choose a zip file to import."; // WORDING: Usopp to confirm
    pub const ITEM_NOT_FOUND: &str = "Item not found.";
    /// `{n}` in a Take ID route that is no number at all (UI.md §2.7's text is for a number).
    pub const NO_ITEM_WITH_THAT_NUMBER: &str = "No item with that number in this show"; // WORDING: Usopp to confirm
    pub const RENDERER_NOT_FOUND: &str = "No renderer with that id."; // WORDING: Usopp to confirm
    pub const RENDER_TARGET_INVALID: &str = "Choose a layer from 1 to 998."; // WORDING: Usopp to confirm
    /// `{n}` channel id, `{layers}` its layer count.
    pub const LAYER_OUT_OF_RANGE: &str = "Channel {n} has layers 1 to {layers}."; // WORDING: Usopp to confirm
    pub const NO_SUCH_INSTANCE: &str = "No graphic with that id is on this layer."; // WORDING: Usopp to confirm
    pub const NO_RENDERER_ACTION: &str = "This renderer has no action called {id}."; // WORDING: Usopp to confirm
    pub const THUMBNAIL_NOT_FOUND: &str = "This graphic has no such thumbnail."; // WORDING: Usopp to confirm
    pub const NO_RESTORE_OFFER: &str = "There is nothing to restore."; // WORDING: Usopp to confirm
    pub const SETTINGS_UNAVAILABLE: &str = "Settings aren't available. Try again.";
    pub const SINCE_NOT_A_NUMBER: &str = "The since parameter must be a revision number."; // WORDING: Usopp to confirm
    pub const TOO_MANY_EVENT_SOCKETS: &str = "Too many event connections. Close one and try again."; // WORDING: Usopp to confirm
    /// `POST /api/v1/token/rotate` without the current launch token from this computer.
    pub const TOKEN_REQUIRED: &str =
        "Changing the access key needs the current key, from this computer."; // WORDING: Usopp to confirm
    pub const TOKEN_FIXED: &str = "The access key is set by the test harness for this run."; // WORDING: Usopp to confirm
    pub const TOKEN_NOT_ROTATED: &str = "The access key couldn't be saved, so it didn't change."; // WORDING: Usopp to confirm
}

/// Boxed so a `Result<_, ApiProblem>` stays small on every handler path (clippy
/// `result_large_err`); fields read through `Deref`.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(transparent)]
pub struct ApiProblem(Box<ProblemBody>);

impl std::ops::Deref for ApiProblem {
    type Target = ProblemBody;
    fn deref(&self) -> &ProblemBody {
        &self.0
    }
}
impl std::ops::DerefMut for ApiProblem {
    fn deref_mut(&mut self) -> &mut ProblemBody {
        &mut self.0
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
pub struct ProblemBody {
    /// Always `about:blank`: the title and status carry the meaning.
    #[serde(rename = "type")]
    pub kind: String,
    /// The plain message (UI.md words), e.g. "No item 47 in this show".
    pub title: String,
    pub status: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Per-field errors for a 422 (JSON path, message).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(value_type = Vec<Object>)]
    pub errors: Vec<FieldError>,
    /// Route-specific extras (never paths, tokens or raw error text).
    #[serde(flatten)]
    #[schema(value_type = Object)]
    pub extra: Map<String, Value>,
    #[serde(skip)]
    #[schema(ignore)]
    retry_after: Option<u32>,
}

impl ApiProblem {
    pub fn new(status: StatusCode, title: impl Into<String>) -> Self {
        Self(Box::new(ProblemBody {
            kind: "about:blank".into(),
            title: title.into(),
            status: status.as_u16(),
            detail: None,
            errors: vec![],
            extra: Map::new(),
            retry_after: None,
        }))
    }
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    pub fn with_errors(mut self, errors: Vec<FieldError>) -> Self {
        self.errors = errors;
        self
    }
    pub fn with_extra(mut self, key: &str, value: Value) -> Self {
        self.extra.insert(key.to_owned(), value);
        self
    }
    pub fn not_found(title: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, title)
    }
    pub fn conflict(title: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, title)
    }
    pub fn invalid(title: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, title)
    }
    pub fn unavailable(title: impl Into<String>) -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, title)
    }
    pub fn starting() -> Self {
        Self::unavailable(wording::ENGINE_STARTING)
    }
    /// The OGraf Server API's 550: the graphic's own method failed (`statusCode` ≥ 400 from
    /// the page), with the page's status for the caller.
    pub fn graphic_failed(status_code: u16, message: Option<String>) -> Self {
        let mut p = Self::new(
            StatusCode::from_u16(550).expect("550 is a valid status"),
            wording::GRAPHIC_FAILED,
        )
        .with_extra("statusCode", Value::from(status_code));
        if let Some(m) = message {
            p = p.with_detail(m);
        }
        p
    }

    /// The one `kind` → status table (ADR 0125 §1).
    pub fn status_for(kind: ErrorKind) -> StatusCode {
        match kind {
            ErrorKind::NotFound => StatusCode::NOT_FOUND,
            ErrorKind::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
            ErrorKind::Conflict | ErrorKind::NotOnAir | ErrorKind::Held | ErrorKind::Busy => {
                StatusCode::CONFLICT
            }
            ErrorKind::Failed => StatusCode::INTERNAL_SERVER_ERROR,
            ErrorKind::NotImplemented => StatusCode::NOT_IMPLEMENTED,
        }
    }

    pub fn retry_after(&self) -> Option<u32> {
        self.0.retry_after
    }
}

impl From<PlayoutError> for ApiProblem {
    fn from(e: PlayoutError) -> Self {
        let mut p = Self::new(Self::status_for(e.kind), e.message).with_errors(e.fields);
        // The error's structured facts (a Take ID conflict's holder and options, GAP-E1)
        // travel as flattened fields; `kind` is set last so an extra never shadows it.
        p.extra.extend(e.extra);
        p.extra.insert(
            "kind".into(),
            serde_json::to_value(e.kind).unwrap_or(Value::Null),
        );
        if e.kind == ErrorKind::Held {
            p.0.retry_after = Some(HELD_RETRY_AFTER_SECONDS);
        }
        p
    }
}

impl From<crate::show::ShowError> for ApiProblem {
    fn from(e: crate::show::ShowError) -> Self {
        Self::from(PlayoutError::from(e))
    }
}

impl From<axum::extract::rejection::JsonRejection> for ApiProblem {
    fn from(r: axum::extract::rejection::JsonRejection) -> Self {
        use axum::extract::rejection::JsonRejection as J;
        // Reason to the log, plain words to the caller (never serde's text).
        tracing::info!(reason = %r.body_text(), "request body refused");
        match r {
            J::JsonDataError(_) => Self::invalid(wording::BODY_MISSING_FIELDS),
            J::BytesRejection(_) => {
                Self::new(StatusCode::PAYLOAD_TOO_LARGE, wording::BODY_TOO_LARGE)
            }
            _ => Self::invalid(wording::BODY_NOT_JSON),
        }
    }
}

impl IntoResponse for ApiProblem {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let retry = self.0.retry_after;
        let body = serde_json::to_vec(&self).unwrap_or_default();
        let mut response = (
            status,
            [(header::CONTENT_TYPE, "application/problem+json")],
            body,
        )
            .into_response();
        if let Some(s) = retry
            && let Ok(v) = HeaderValue::from_str(&s.to_string())
        {
            response.headers_mut().insert(header::RETRY_AFTER, v);
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR 0125 §1: every kind has one status; `Held` carries `Retry-After: 1`; the body is
    /// problem+json with the plain message as `title`.
    #[test]
    fn every_error_kind_maps_to_its_status() {
        let table = [
            (ErrorKind::NotFound, 404),
            (ErrorKind::Invalid, 422),
            (ErrorKind::Conflict, 409),
            (ErrorKind::NotOnAir, 409),
            (ErrorKind::Held, 409),
            (ErrorKind::Busy, 409),
            (ErrorKind::Failed, 500),
            (ErrorKind::NotImplemented, 501),
        ];
        for (kind, status) in table {
            let p = ApiProblem::from(PlayoutError::new(kind, "Plain words."));
            assert_eq!(p.status, status, "{kind:?}");
            assert_eq!(p.title, "Plain words.");
            assert_eq!(
                p.retry_after(),
                (kind == ErrorKind::Held).then_some(HELD_RETRY_AFTER_SECONDS)
            );
            let v = serde_json::to_value(&p).unwrap();
            assert_eq!(v["type"], "about:blank");
            assert_eq!(v["status"], status);
            assert_eq!(v["kind"], serde_json::to_value(kind).unwrap());
            assert!(v.get("errors").is_none());
            assert!(v.get("detail").is_none());
        }
        let invalid = ApiProblem::from(
            PlayoutError::invalid("Check the highlighted fields.").with_fields(vec![FieldError {
                path: "/points".into(),
                message: "Use a number from -3 to 3.".into(),
            }]),
        );
        let v = serde_json::to_value(&invalid).unwrap();
        assert_eq!(v["errors"][0]["path"], "/points");
        let holder = uuid::Uuid::now_v7();
        let taken = ApiProblem::from(crate::show::ShowError::TakeIdTaken {
            number: 10,
            holder_item_id: holder,
            holder_name: "Scorebug".into(),
            next_free: Some(16),
        });
        assert_eq!(taken.status, 409);
        assert_eq!(taken.title, "10 is already Scorebug.");
        assert_eq!(
            taken.extra["options"],
            serde_json::json!(["Use 16 (next free)", "Swap with Scorebug"])
        );
        // GAP-E1: the conflict's facts survive into the problem body beside `kind`.
        let v = serde_json::to_value(&taken).unwrap();
        assert_eq!(v["kind"], "conflict");
        assert_eq!(v["number"], 10);
        assert_eq!(v["holderItemId"], holder.to_string());
        assert_eq!(v["holderName"], "Scorebug");
        assert_eq!(v["nextFree"], 16);
        let failed = ApiProblem::graphic_failed(500, Some("boom".into()));
        assert_eq!(failed.status, 550);
        assert_eq!(failed.extra["statusCode"], 500);
    }

    #[tokio::test]
    async fn response_is_problem_json_with_retry_after_for_held() {
        let held = ApiProblem::from(PlayoutError::held("Channel 1 is being changed."));
        let r = held.into_response();
        assert_eq!(r.status(), StatusCode::CONFLICT);
        assert_eq!(
            r.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/problem+json"
        );
        assert_eq!(r.headers().get(header::RETRY_AFTER).unwrap(), "1");
        let body = axum::body::to_bytes(r.into_body(), 1 << 16).await.unwrap();
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["title"], "Channel 1 is being changed.");
        assert!(v.get("retry_after").is_none() && v.get("retryAfter").is_none());
        let plain = ApiProblem::not_found("No item 47 in this show").into_response();
        assert!(plain.headers().get(header::RETRY_AFTER).is_none());
    }
}
