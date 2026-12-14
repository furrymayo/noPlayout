//! Pinned-link images over HTTP (ADR 0177 §7, §8): the `/media/` route's name validation and
//! headers, the media list/refresh/use-previous routes and the launch-token-only LAN approval.

use super::rig::*;
use crate::media::MediaType;
use crate::media::sniff::fixtures::{png, svg};
use crate::media::store::MediaStore;
use std::sync::Arc;

#[tokio::test(flavor = "multi_thread")]
async fn media_route_validates_the_name_and_serves_immutable_nosniff_files() {
    let h = HttpRig::start().await;
    let store = MediaStore::new(Arc::new(crate::settings::fs::RealFs), &h.rig.dir);
    let logo = png(8, 8);
    let sha = store.write(&logo, MediaType::Png).unwrap();
    let mark = svg(10, 10, "<rect/>");
    let svg_sha = store.write(&mark, MediaType::Svg).unwrap();

    let r = h.get(&format!("/media/{sha}.png")).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.header("content-type").as_deref(), Some("image/png"));
    assert_eq!(
        r.header("cache-control").as_deref(),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(
        r.header("x-content-type-options").as_deref(),
        Some("nosniff")
    );
    assert!(r.header("content-security-policy").is_none());
    // The rig reads bodies as lossy text; the length and the SVG below prove the bytes.
    assert_eq!(
        r.header("content-length").as_deref(),
        Some(logo.len().to_string().as_str())
    );

    // SVG adds the sandboxing policy (§7).
    let r = h.get(&format!("/media/{svg_sha}.svg")).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.header("content-type").as_deref(), Some("image/svg+xml"));
    assert_eq!(
        r.header("content-security-policy").as_deref(),
        Some("default-src 'none'; style-src 'unsafe-inline'; sandbox")
    );
    assert_eq!(
        r.header("x-content-type-options").as_deref(),
        Some("nosniff")
    );
    assert_eq!(r.raw.as_bytes(), mark.as_slice());

    // HEAD: the same headers, no body.
    let r = h.req("HEAD", &format!("/media/{sha}.png"), None).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.header("content-type").as_deref(), Some("image/png"));
    assert_eq!(
        r.header("x-content-type-options").as_deref(),
        Some("nosniff")
    );
    assert!(r.raw.is_empty(), "{:?}", r.raw.len());

    // Only `<64 lowercase hex>.<sniffed ext>` names, and only files that exist.
    for bad in [
        format!("/media/{}.png", sha.to_uppercase()),
        format!("/media/{sha}.exe"),
        format!("/media/{sha}.PNG"),
        format!("/media/{sha}"),
        format!("/media/{}.png", &sha[..63]),
        format!("/media/{}.jpg", sha), // right hash, no such store file
        format!("/media/{}.png", "0".repeat(64)),
        format!("/media/..%2F{sha}.png"),
        "/media/".to_owned(),
        format!("/media/{sha}.png/extra"),
    ] {
        let r = h.get(&bad).await;
        assert_eq!(r.status, 404, "{bad}: {r:?}");
    }
    // Other methods never reach the file.
    let r = h.post(&format!("/media/{sha}.png"), None).await;
    assert_eq!(r.status, 405, "{r:?}");
}

use crate::media::address::AddressClass;
use crate::media::fetch::{Fetcher, TestAddress};
use crate::media::testing::{MapLookup, Server};
use crate::playout::tests::rig::{MapGraphics, Rig, RigOptions, hash};
use crate::playout::wording::media as media_wording;
use serde_json::{Value, json};
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn media_graphics() -> Arc<MapGraphics> {
    let graphics = Arc::new(MapGraphics::default());
    graphics.add(
        &hash('m'),
        json!({"id": "logo", "name": "Logo", "stepCount": 1, "schema": {"properties": {
            "logo": {"type": "string", "label": "Team logo", "gddType": "file-path/image-path"},
            "text": {"type": "string"}
        }}}),
    );
    graphics
}

/// An HTTP rig whose actor fetches from a loopback image server standing in for `class`.
async fn media_http_rig(host: &str, class: AddressClass) -> (HttpRig, Server, String) {
    let server = Server::start().await;
    server.image("/logo.png", png(16, 16), "image/png");
    let lookup = MapLookup::with(host, vec![vec![LO]]);
    let fetcher = Arc::new(Fetcher::for_test(
        lookup,
        Some(TestAddress {
            addr: server.addr,
            class,
        }),
    ));
    let rig = Rig::start(RigOptions {
        graphics: Some(media_graphics()),
        fetcher: Some(fetcher),
        ..RigOptions::default()
    })
    .await;
    let url = format!("http://{host}:{}/logo.png", server.addr.port());
    (HttpRig::serve_rig(rig).await, server, url)
}

fn add_item_body(logo: &str) -> Value {
    json!({"op": "add", "items": [{"name": "Logo", "graphic": {"id": uuid::Uuid::now_v7(), "versionHash": hash('m')},
        "data": {"logo": logo, "text": "a"}, "target": {"channelId": "1", "layer": 1}, "liveUpdate": true,
        "mappings": [], "pinnedActions": []}], "position": {"groupId": null, "after": null}, "rule": "highestPlusOne"})
}

async fn wait_state(h: &HttpRig, url: &str, state: &str) -> Value {
    for _ in 0..1000 {
        let list = h.get("/api/v1/rundown/media").await;
        assert_eq!(list.status, 200, "{list:?}");
        if let Some(entry) = list.body["media"]
            .as_array()
            .and_then(|m| m.iter().find(|e| e["url"] == url))
            && entry["state"] == state
        {
            return entry.clone();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "{url} never reached {state}: {:?}",
        h.get("/api/v1/rundown/media").await.body
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn media_list_refresh_and_use_previous_over_http_follow_the_ui_rules() {
    let (h, server, url) = media_http_rig("img.test", AddressClass::Public).await;
    // An API PATCH/add behaves exactly as the UI (§6.1): the link is fetched after the debounce.
    let added = h
        .post("/api/v1/rundown/edits", Some(add_item_body(&url)))
        .await;
    assert_eq!(added.status, 200, "{added:?}");
    let item = added.body["insertedItems"][0].clone();
    let entry = wait_state(&h, &url, "saved").await;
    assert_eq!(entry["items"], json!([item]));
    assert_eq!(entry["pin"]["mediaType"], "png");
    assert_eq!(entry["pin"]["width"], 16);
    assert!(entry["pin"].get("bytes").is_some() && entry["pin"].get("sha256").is_some());
    assert!(entry["checkedAt"].is_number());
    assert!(entry.get("lastError").is_none());
    let list = h.get("/api/v1/rundown/media").await;
    assert_eq!(list.body["notSaved"], 0);
    // Health carries the count.
    let health = h.get("/api/v1/health").await;
    assert_eq!(health.body["playout"]["mediaNotSaved"], 0);
    // Refresh one link, then every link; a URL not in the show is 404, never fetched (§4.8).
    let hits = server.hits("/logo.png").len();
    let r = h
        .post("/api/v1/rundown/media/refresh", Some(json!({"url": url})))
        .await;
    assert_eq!(
        (r.status, r.body["queued"].clone()),
        (200, json!([url])),
        "{r:?}"
    );
    for _ in 0..500 {
        if server.hits("/logo.png").len() > hits {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(server.hits("/logo.png").len(), hits + 1);
    let r = h
        .post("/api/v1/rundown/media/refresh", Some(json!({})))
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    let r = h.post("/api/v1/rundown/media/refresh", None).await;
    assert_eq!(r.status, 200, "{r:?}");
    let foreign = format!("http://img.test:{}/other.png", server.addr.port());
    let r = h
        .post(
            "/api/v1/rundown/media/refresh",
            Some(json!({"url": foreign})),
        )
        .await;
    assert_eq!(r.status, 404, "{r:?}");
    assert!(r.is_problem());
    assert_eq!(r.title(), media_wording::LINK_NOT_IN_SHOW);
    assert!(server.hits("/other.png").is_empty());
    let r = h
        .post("/api/v1/rundown/media/refresh", Some(json!({"url": 7})))
        .await;
    assert_eq!(r.status, 422);
    // Use previous: 409 without a previous copy; after the image changes and a refresh, a swap.
    let r = h
        .post(
            "/api/v1/rundown/media/use-previous",
            Some(json!({"url": url})),
        )
        .await;
    assert_eq!(
        (r.status, r.title()),
        (409, media_wording::NO_PREVIOUS_IMAGE),
        "{r:?}"
    );
    let r = h
        .post("/api/v1/rundown/media/use-previous", Some(json!({})))
        .await;
    assert_eq!(r.status, 422);
    let r = h
        .post(
            "/api/v1/rundown/media/use-previous",
            Some(json!({"url": foreign})),
        )
        .await;
    assert_eq!(r.status, 404);
    server.image("/logo.png", png(24, 24), "image/png");
    h.post("/api/v1/rundown/media/refresh", Some(json!({"url": url})))
        .await;
    for _ in 0..500 {
        let list = h.get("/api/v1/rundown/media").await;
        if list.body["media"][0]["pin"]["width"] == 24 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let r = h
        .post(
            "/api/v1/rundown/media/use-previous",
            Some(json!({"url": url})),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.body["pin"]["width"], 16);
    assert_eq!(r.body["pin"]["previous"]["width"], 24);
    assert_eq!(r.body["state"], "saved");
}

#[tokio::test(flavor = "multi_thread")]
async fn lan_approval_takes_only_the_launch_token_from_this_computer_and_then_fetches() {
    let (h, server, url) = media_http_rig("media.local", AddressClass::Lan).await;
    let added = h
        .post("/api/v1/rundown/edits", Some(add_item_body(&url)))
        .await;
    assert_eq!(added.status, 200, "{added:?}");
    // The LAN host is refused until approved (§5.1): the field is blanked, nothing fetched.
    let entry = wait_state(&h, &url, "refused").await;
    assert_eq!(entry["lastError"], "lanNotApproved");
    assert_eq!(server.total_hits(), 0);
    let key = format!("media.local:{}", server.addr.port());
    // The plain (ungated) rig carries no credential: fail closed.
    let r = h
        .post("/api/v1/media/lan-hosts", Some(json!({"host": key})))
        .await;
    assert_eq!(r.status, 403, "{r:?}");
    assert!(r.is_problem());
    assert_eq!(r.title(), media_wording::APPROVE_ON_PLAYOUT_COMPUTER);
    // The real gated listener: the access token (a remote scope client) is refused with the
    // plain message; the launch token from loopback approves and the fetch follows.
    let (mut gated, publisher) = crate::http::RebindableServer::with_token(
        crate::token::LaunchToken::fixed(Some("launch_token_111".into())),
    );
    publisher.set_router(crate::http::router_with_settings(h.state.clone()));
    let port = {
        let l = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        l.local_addr().unwrap().port()
    };
    let lease = gated
        .apply(server_config(
            port,
            crate::settings::Scope::Lan,
            Some("user_token_000000"),
        ))
        .await
        .unwrap();
    gated.commit(lease);
    let addr: std::net::SocketAddr = (Ipv4Addr::LOCALHOST, port).into();
    let r = request(
        addr,
        "POST",
        "/api/v1/media/lan-hosts",
        &[("authorization", "Bearer user_token_000000")],
        Some(json!({"host": key})),
    )
    .await;
    assert_eq!(r.status, 403, "{r:?}");
    assert_eq!(r.title(), media_wording::APPROVE_ON_PLAYOUT_COMPUTER);
    assert_eq!(
        h.settings.snapshot().document.media.lan_image_hosts,
        Vec::<String>::new()
    );
    let r = request(
        addr,
        "POST",
        "/api/v1/media/lan-hosts",
        &[(crate::TOKEN_HEADER, "launch_token_111")],
        Some(json!({"host": "not a host"})),
    )
    .await;
    assert_eq!(
        (r.status, r.title()),
        (422, media_wording::LAN_HOST_INVALID),
        "{r:?}"
    );
    let r = request(
        addr,
        "POST",
        "/api/v1/media/lan-hosts",
        &[(crate::TOKEN_HEADER, "launch_token_111")],
        Some(json!({"host": key.to_uppercase()})),
    )
    .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.body["lanImageHosts"], json!([key]));
    assert_eq!(
        h.settings.snapshot().document.media.lan_image_hosts,
        vec![key.clone()]
    );
    let settings = h.get("/api/v1/settings").await;
    assert_eq!(
        settings.body["document"]["media"]["lanImageHosts"],
        json!([key])
    );
    // Approving the same host again, as a link this time, is idempotent.
    let r = request(
        addr,
        "POST",
        "/api/v1/media/lan-hosts",
        &[(crate::TOKEN_HEADER, "launch_token_111")],
        Some(json!({"host": url})),
    )
    .await;
    assert_eq!(
        (r.status, r.body["lanImageHosts"].clone()),
        (200, json!([key]))
    );
    // §5.4: the approval cleared `lanNotApproved` and the link was fetched.
    let entry = wait_state(&h, &url, "saved").await;
    assert_eq!(entry["pin"]["width"], 16);
    assert_eq!(server.total_hits(), 1);
    gated.shutdown().await;
    // A data PATCH never approves anything: a second LAN host stays refused.
    let other = format!("http://other.local:{}/logo.png", server.addr.port());
    let item = added.body["insertedItems"][0].as_str().unwrap().to_owned();
    let r = h
        .req(
            "PATCH",
            &format!("/api/v1/rundown/items/{item}/data"),
            Some(json!({"logo": other})),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(
        h.settings.snapshot().document.media.lan_image_hosts,
        vec![key]
    );
}

fn server_config(
    port: u16,
    scope: crate::settings::Scope,
    token: Option<&str>,
) -> crate::settings::Server {
    crate::settings::Server {
        port,
        scope,
        access_token: token.map(str::to_owned),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_media_section_is_additive_and_validated() {
    let h = HttpRig::start().await;
    let snapshot = h.get("/api/v1/settings").await;
    let rev = snapshot.body["rev"].as_u64().unwrap();
    let mut without = snapshot.body["document"].clone();
    without.as_object_mut().unwrap().remove("media");
    let r = request(
        h.addr(),
        "PUT",
        "/api/v1/settings",
        &[("if-match", &format!("\"{rev}\""))],
        Some(without),
    )
    .await;
    assert_eq!(
        r.status, 200,
        "an older document without `media` applies: {r:?}"
    );
    let rev = r.body["rev"].as_u64().unwrap();
    let mut bad = h.get("/api/v1/settings").await.body["document"].clone();
    bad["media"]["lanImageHosts"] = json!(["Media.Local:80", "bad host", "media.local:80"]);
    let r = request(
        h.addr(),
        "PUT",
        "/api/v1/settings",
        &[("if-match", &format!("\"{rev}\""))],
        Some(bad),
    )
    .await;
    assert_eq!(r.status, 422, "{r:?}");
    let paths: Vec<&str> = r.body["errors"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["path"].as_str())
        .collect();
    assert_eq!(
        paths,
        vec![
            "/media/lanImageHosts/0",
            "/media/lanImageHosts/1",
            "/media/lanImageHosts/2"
        ],
        "not lower-cased, malformed, duplicate"
    );
    let mut good = h.get("/api/v1/settings").await.body["document"].clone();
    good["media"]["lanImageHosts"] = json!(["media.local:80", "[fd00::1]:8080"]);
    let r = request(
        h.addr(),
        "PUT",
        "/api/v1/settings",
        &[("if-match", &format!("\"{rev}\""))],
        Some(good),
    )
    .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(
        h.settings.snapshot().document.media.lan_image_hosts,
        vec!["media.local:80".to_owned(), "[fd00::1]:8080".to_owned()]
    );
}

/// Wire fixtures (`openapi_wire_fixtures_match_real_handlers`): a refused-by-name link gives
/// deterministic states without a fetch.
pub(super) async fn samples() -> Vec<(&'static str, &'static str, Value)> {
    let rig = Rig::start(RigOptions {
        graphics: Some(media_graphics()),
        ..RigOptions::default()
    })
    .await;
    let h = HttpRig::serve_rig(rig).await;
    let url = "http://localhost/logo.png";
    let added = h
        .post("/api/v1/rundown/edits", Some(add_item_body(url)))
        .await;
    assert_eq!(added.status, 200, "{added:?}");
    let mut samples = vec![];
    for (name, ty, method, path, body, status) in [
        (
            "mediaList",
            "MediaList",
            "GET",
            "/api/v1/rundown/media",
            None,
            200,
        ),
        (
            "mediaRefresh",
            "MediaRefreshOutcome",
            "POST",
            "/api/v1/rundown/media/refresh",
            Some(json!({"url": url})),
            200,
        ),
        (
            "mediaRefresh404",
            "ApiProblem",
            "POST",
            "/api/v1/rundown/media/refresh",
            Some(json!({"url": "http://localhost/not-in-show.png"})),
            404,
        ),
        (
            "mediaUsePrevious409",
            "ApiProblem",
            "POST",
            "/api/v1/rundown/media/use-previous",
            Some(json!({"url": url})),
            409,
        ),
        (
            "lanHosts403",
            "ApiProblem",
            "POST",
            "/api/v1/media/lan-hosts",
            Some(json!({"host": "media.local:80"})),
            403,
        ),
    ] {
        let r = h.req(method, path, body).await;
        assert_eq!(r.status, status, "{name}: {r:?}");
        samples.push((name, ty, r.body));
    }
    samples
}
