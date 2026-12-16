//! Web images (ADR 0177 §8): the media list, refresh and use-previous routes over
//! `PlayoutHandle` (user routes, the existing gate), and the LAN approval and removal routes
//! of §5.3, which accept only the launch token (the app on this machine). There is no "fetch
//! this URL" route (§4.8): refresh and use-previous name links already in the show.
use super::wording;
use super::{ApiProblem, ApiResult, ApiState, body, playout};
use crate::playout::{MediaEntry, MediaList, MediaRefreshOutcome, wording as playout_wording};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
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

/// Every web image of the open show: `state` (`saved`, `fetching`, `notSaved`,
/// `unreachableUsingCopy`, `refused`), `category`, the saved `copy` (no bytes, no hash),
/// `checkedAt`, `previous`, `approvalHost` for `lanNotApproved`, `blanked` (what delivery does
/// right now) and `changedAtOpen`.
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

/// The §5.3 gate: only the launch token from loopback (the app on this computer). A remote
/// scope or access-token client, and a request with no credential at all (an ungated router),
/// get 403 with a plain message.
fn launch_only(
    credential: Option<&super::super::SocketCredential>,
    host: Option<&str>,
) -> ApiResult<()> {
    if matches!(credential, Some(super::super::SocketCredential::Launch(_))) {
        Ok(())
    } else {
        Err(ApiProblem::new(
            StatusCode::FORBIDDEN,
            host.map(|host| {
                playout_wording::fill(
                    playout_wording::media::APPROVE_HOST_ON_PLAYOUT_COMPUTER,
                    &[("host", &playout_wording::media::display_host(host))],
                )
            })
            .unwrap_or_else(|| playout_wording::media::APPROVE_ON_PLAYOUT_COMPUTER.to_owned()),
        ))
    }
}

/// Write `media.lanImageHosts` through the settings store and hand the list to the actor (the
/// engine's settings loop forwards it too; telling the actor here starts the fetches now).
async fn write_lan_hosts(
    s: &ApiState,
    change: impl FnOnce(&mut Vec<String>) -> bool,
) -> ApiResult<Json<LanImageHosts>> {
    let settings = s
        .settings
        .get()
        .cloned()
        .ok_or_else(|| ApiProblem::unavailable(wording::SETTINGS_UNAVAILABLE))?;
    let snapshot = settings.snapshot();
    let mut hosts = snapshot.document.media.lan_image_hosts.clone();
    if change(&mut hosts) {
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
                let message = p.extra["errors"]
                    .as_array()
                    .and_then(|errors| errors.first())
                    .and_then(|error| error["message"].as_str());
                let mut problem = ApiProblem::new(status, message.unwrap_or(&p.detail));
                problem.detail = message.map(str::to_owned);
                problem
            })?;
    }
    if let Some(playout) = s.playout.get() {
        playout.set_lan_image_hosts(hosts.clone()).await;
    }
    Ok(Json(LanImageHosts {
        lan_image_hosts: hosts,
    }))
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
    // Presentation only: best-effort lookup preserves the gate and its 403 precedence.
    let host = b
        .as_ref()
        .ok()
        .and_then(|bytes| serde_json::from_slice::<LanHostBody>(bytes).ok())
        .and_then(|request| lan_key_of(&request.host));
    launch_only(credential.as_deref(), host.as_deref())?;
    let request: LanHostBody = parse(&body(b)?)?;
    let key = lan_key_of(&request.host)
        .ok_or_else(|| ApiProblem::invalid(playout_wording::media::LAN_HOST_INVALID))?;
    write_lan_hosts(&s, |hosts| {
        if crate::media::address::approved(hosts, &key) {
            return false;
        }
        hosts.push(key);
        true
    })
    .await
}

/// Remove an approved LAN image host (`host:port`, percent-encoded) on this machine: the same
/// launch-token-only gate as approval (§5.3). Later fetches of that host are refused again;
/// copies already saved stay in use and nothing on air changes. Removing a host that is not in
/// the list answers the list unchanged.
#[utoipa::path(delete, path = "/api/v1/media/lan-hosts/{host}", tag = "media",
    params(("host" = String, Path, description = "The approved `host:port`, percent-encoded")),
    responses((status = 200, body = LanImageHosts),
        (status = 403, description = "not the launch token from this computer", body = ApiProblem),
        (status = 409, body = ApiProblem), (status = 422, body = ApiProblem), (status = 503, body = ApiProblem)))]
pub(super) async fn lan_hosts_remove(
    State(s): State<Arc<ApiState>>,
    credential: Option<axum::Extension<super::super::SocketCredential>>,
    Path(host): Path<String>,
) -> ApiResult<Json<LanImageHosts>> {
    let key = lan_key_of(&host);
    launch_only(credential.as_deref(), key.as_deref())?;
    let key = key.ok_or_else(|| ApiProblem::invalid(playout_wording::media::LAN_HOST_INVALID))?;
    write_lan_hosts(&s, |hosts| {
        let before = hosts.len();
        hosts.retain(|h| !h.eq_ignore_ascii_case(&key));
        hosts.len() != before
    })
    .await
}
