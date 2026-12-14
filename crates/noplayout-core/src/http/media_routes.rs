//! Pinned-link images (ADR 0177 §8): the media list, refresh and use-previous routes over
//! `PlayoutHandle` (user routes, the existing gate), and the LAN approval route of §5.3, which
//! accepts only the launch token (the app on this machine). There is no "fetch this URL"
//! route (§4.8): refresh and use-previous name links already in the show.
use super::wording;
use super::{ApiProblem, ApiResult, ApiState, body, playout};
use crate::playout::{MediaEntry, MediaList, MediaRefreshOutcome, wording as playout_wording};
use axum::{
    Json,
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use utoipa::ToSchema;

fn parse<T: serde::de::DeserializeOwned>(bytes: &Bytes) -> ApiResult<T> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Err(ApiProblem::invalid(wording::BODY_MISSING_FIELDS));
    }
    serde_json::from_slice(bytes).map_err(|e| {
        tracing::info!(reason = %e, "media request body refused");
        if e.is_data() {
            ApiProblem::invalid(wording::BODY_MISSING_FIELDS)
        } else {
            ApiProblem::invalid(wording::BODY_NOT_JSON)
        }
    })
}

/// `{url?}`: one link of the show, or every link when absent.
#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MediaRefreshBody {
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MediaUrlBody {
    pub url: String,
}

/// A LAN image host to approve on this machine: `host:port`, or a link whose host and port
/// are taken (the scheme default when the link names none).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LanHostBody {
    pub host: String,
}

/// The approved list after the write.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LanImageHosts {
    pub lan_image_hosts: Vec<String>,
}

/// Every linked image of the open show: `state` (`saved`, `fetching`, `notSaved`,
/// `unreachableUsingCopy`, `refused`), the last error category, the pin (no bytes) and the
/// in-memory `checkedAt`.
#[utoipa::path(get, path = "/api/v1/rundown/media", tag = "media",
    responses((status = 200, body = MediaList), (status = 503, body = ApiProblem)))]
pub(super) async fn media_list(State(s): State<Arc<ApiState>>) -> ApiResult<Json<MediaList>> {
    Ok(Json(playout(&s)?.media_list().await?))
}

/// "Refresh from link" (`{url}`) or "Check all links" (empty body or `{}`): an unconditional
/// fetch of links already in the show; a failure keeps the last good copy. A URL no item uses
/// is 404: this is not a fetch endpoint.
#[utoipa::path(post, path = "/api/v1/rundown/media/refresh", tag = "media",
    request_body(content = Option<MediaRefreshBody>),
    responses((status = 200, body = MediaRefreshOutcome), (status = 404, body = ApiProblem),
        (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub(super) async fn media_refresh(
    State(s): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<MediaRefreshOutcome>> {
    let bytes = body(b)?;
    let request: MediaRefreshBody = if bytes.iter().all(u8::is_ascii_whitespace) {
        MediaRefreshBody::default()
    } else {
        parse(&bytes)?
    };
    Ok(Json(playout(&s)?.media_refresh(request.url).await?))
}

/// "Use previous image": swap a link's current copy with the one it replaced (reversible the
/// same way). 409 without a previous copy or when that copy is not on this computer.
#[utoipa::path(post, path = "/api/v1/rundown/media/use-previous", tag = "media",
    request_body = MediaUrlBody,
    responses((status = 200, body = MediaEntry), (status = 404, body = ApiProblem),
        (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub(super) async fn media_use_previous(
    State(s): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<MediaEntry>> {
    let request: MediaUrlBody = parse(&body(b)?)?;
    Ok(Json(playout(&s)?.media_use_previous(&request.url).await?))
}

/// The `host:port` key of an approval request (§5.1).
fn lan_key_of(input: &str) -> Option<String> {
    if let Some(key) = crate::media::address::parse_lan_host(input) {
        return Some(key);
    }
    let url = crate::media::parse_link(input)?;
    let host = url.host_str()?;
    let port = url.port_or_known_default()?;
    Some(crate::media::address::lan_key(host, port))
}

/// Approve a LAN image host on this machine (ADR 0177 §5.3): a settings write to
/// `media.lanImageHosts` that accepts **only the launch token** from loopback (the app on this
/// computer). A remote scope or access-token client gets 403 with a plain message. The
/// approval lets the resolver return private-range addresses for that exact `host:port`;
/// loopback, link-local and the other always-refused classes stay refused (§5.2). Links the
/// approval unblocks are fetched (§5.4).
#[utoipa::path(post, path = "/api/v1/media/lan-hosts", tag = "media",
    request_body = LanHostBody,
    responses((status = 200, body = LanImageHosts),
        (status = 403, description = "not the launch token from this computer", body = ApiProblem),
        (status = 409, body = ApiProblem), (status = 422, body = ApiProblem), (status = 503, body = ApiProblem)))]
pub(super) async fn lan_hosts_approve(
    State(s): State<Arc<ApiState>>,
    credential: Option<axum::Extension<super::super::SocketCredential>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<LanImageHosts>> {
    // Fail closed: no credential at all (an ungated router) is not the launch token either.
    if !matches!(
        credential.as_deref(),
        Some(super::super::SocketCredential::Launch(_))
    ) {
        return Err(ApiProblem::new(
            StatusCode::FORBIDDEN,
            playout_wording::media::APPROVE_ON_PLAYOUT_COMPUTER,
        ));
    }
    let request: LanHostBody = parse(&body(b)?)?;
    let key = lan_key_of(&request.host)
        .ok_or_else(|| ApiProblem::invalid(playout_wording::media::LAN_HOST_INVALID))?;
    let settings = s
        .settings
        .get()
        .cloned()
        .ok_or_else(|| ApiProblem::unavailable(wording::SETTINGS_UNAVAILABLE))?;
    let snapshot = settings.snapshot();
    let mut hosts = snapshot.document.media.lan_image_hosts.clone();
    if !crate::media::address::approved(&hosts, &key) {
        hosts.push(key);
        let mut document = snapshot.document.clone();
        document.media.lan_image_hosts = hosts.clone();
        let value = serde_json::to_value(&document).map_err(|_| {
            ApiProblem::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                wording::SETTINGS_UNAVAILABLE,
            )
        })?;
        settings
            .put(snapshot.rev, value, false)
            .await
            .map_err(|p| {
                let status = StatusCode::from_u16(p.status).unwrap_or(StatusCode::CONFLICT);
                ApiProblem::new(status, p.detail)
            })?;
    }
    // The engine's settings loop forwards the list too; telling the actor here makes the
    // fetch start now rather than on the next revision frame.
    if let Some(playout) = s.playout.get() {
        playout.set_lan_image_hosts(hosts.clone()).await;
    }
    Ok(Json(LanImageHosts {
        lan_image_hosts: hosts,
    }))
}
