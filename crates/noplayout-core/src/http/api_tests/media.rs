//! Pinned-link images over HTTP (ADR 0177 §7, §8): the `/media/` route's name validation and
//! headers, the media list/refresh/use-previous routes and the launch-token-only LAN approval.

use super::rig::*;
use crate::media::MediaType;
use crate::media::sniff::fixtures::{png, svg};
use crate::media::store::MediaStore;
use std::sync::Arc;

#[tokio::test(flavor = "multi_thread")]
async fn media_route_refuses_damaged_store_bytes() {
    let h = HttpRig::start().await;
    let store = MediaStore::new(Arc::new(crate::settings::fs::RealFs), &h.rig.dir);
    let damaged = b"damaged stored image";
    for (media_type, bytes) in [
        (MediaType::Png, png(8, 8)),
        (MediaType::Svg, svg(10, 10, "<rect/>")),
    ] {
        let sha = store.write(&bytes, media_type).unwrap();
        let uri = format!("/media/{sha}.{}", media_type.ext());
        assert_eq!(h.get(&uri).await.status, 200);
        std::fs::write(store.path(&sha, media_type), damaged).unwrap();
        let response = h.get(&uri).await;
        assert_eq!(
            response.status, 404,
            "damaged content-addressed bytes must not be served"
        );
        assert!(!response.raw.contains("damaged stored image"));
        assert_eq!(h.req("HEAD", &uri, None).await.status, 404);
    }
}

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
    assert_eq!(
        entry["fields"],
        json!([{"item":item, "key":"logo", "onAir":null}])
    );
    assert_eq!(entry["pinLimit"], false);
    assert_eq!(
        entry["copy"]["src"],
        format!("/media/{}.png", crate::media::sha256_hex(&png(16, 16)))
    );
    assert_eq!(entry["copy"]["mediaType"], "png");
    assert_eq!(entry["copy"]["width"], 16);
    assert!(entry["copy"].get("bytes").is_some() && entry["copy"].get("sha256").is_none());
    assert!(entry["copy"]["fetchedAt"].is_number());
    assert!(entry["checkedAt"].is_number());
    assert!(entry["category"].is_null() && entry["previous"].is_null());
    assert!(entry["approvalHost"].is_null());
    assert_eq!(
        (&entry["blanked"], &entry["changedAtOpen"], &entry["large"]),
        (&json!(false), &json!(false), &json!(false))
    );
    let list = h.get("/api/v1/rundown/media").await;
    assert_eq!(list.body["notSaved"], 0);
    // Health carries the count.
    let health = h.get("/api/v1/health").await;
    assert_eq!(health.body["playout"]["mediaNotSaved"], 0);
    assert_eq!(health.body["playout"]["mediaTotal"], 1);
    assert_eq!(health.body["playout"]["mediaBlanked"], 0);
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
    assert_eq!(r.title(), media_wording::ADDRESS_NOT_IN_SHOW);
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
        if list.body["media"][0]["copy"]["width"] == 24 {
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
    assert_eq!(r.body["copy"]["width"], 16);
    assert!(r.body["previous"]["fetchedAt"].is_number());
    assert_eq!(r.body["state"], "saved");
}

#[tokio::test(flavor = "multi_thread")]
async fn approval_denials_use_known_and_unknown_host_wording() {
    let (h, _, _) = media_http_rig("media.local", AddressClass::Lan).await;
    for (host, expected) in [
        (
            "media.local:80",
            "Images from media.local can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image.",
        ),
        ("not a host", media_wording::APPROVE_ON_PLAYOUT_COMPUTER),
    ] {
        let r = h
            .post("/api/v1/media/lan-hosts", Some(json!({"host":host})))
            .await;
        assert_eq!(r.status, 403);
        assert_eq!(r.title(), expected);
    }
    assert!(
        h.settings
            .snapshot()
            .document
            .media
            .lan_image_hosts
            .is_empty()
    );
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
    let key = format!("media.local:{}", server.addr.port());
    assert_eq!(entry["category"], "lanNotApproved");
    let denied = crate::playout::wording::fill(
        media_wording::APPROVE_HOST_ON_PLAYOUT_COMPUTER,
        &[("host", &media_wording::display_host(&key))],
    );
    assert_eq!(entry["approvalHost"], key, "the host to approve, as typed");
    assert_eq!(entry["blanked"], true);
    assert!(entry["copy"].is_null());
    assert_eq!(server.total_hits(), 0);
    // The plain (ungated) rig carries no credential: fail closed.
    let r = h
        .post("/api/v1/media/lan-hosts", Some(json!({"host": key})))
        .await;
    assert_eq!(r.status, 403, "{r:?}");
    assert!(r.is_problem());
    assert_eq!(r.title(), denied);
    // The real gated listener: the access token (a remote scope client) is refused with the
    // plain message; the launch token from loopback approves and the fetch follows.
    let (mut gated, addr) = gated_listener(&h).await;
    let r = request(
        addr,
        "POST",
        "/api/v1/media/lan-hosts",
        &[("authorization", "Bearer user_token_000000")],
        Some(json!({"host": key})),
    )
    .await;
    assert_eq!(r.status, 403, "{r:?}");
    assert_eq!(r.title(), denied);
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
    assert_eq!(entry["copy"]["width"], 16);
    assert!(entry["approvalHost"].is_null() && entry["category"].is_null());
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

const LAUNCH: (&str, &str) = (crate::TOKEN_HEADER, "launch_token_111");
const BEARER: (&str, &str) = ("authorization", "Bearer user_token_000000");

/// The real gate in front of the rig's router: LAN scope with an access token, the launch token
/// `launch_token_111` from loopback.
async fn gated_listener(h: &HttpRig) -> (crate::http::RebindableServer, std::net::SocketAddr) {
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
    (gated, (Ipv4Addr::LOCALHOST, port).into())
}

async fn put_settings(
    addr: std::net::SocketAddr,
    credential: Option<(&str, &str)>,
    document: Value,
    rev: u64,
) -> Reply {
    let if_match = format!("\"{rev}\"");
    let mut headers = vec![("if-match", if_match.as_str())];
    if let Some(c) = credential {
        headers.push(c);
    }
    request(addr, "PUT", "/api/v1/settings", &headers, Some(document)).await
}

/// Round 2: removing an approval is launch-token-only too; later fetches of the host are
/// refused again, saved copies stay in use and nothing on air changes.
#[tokio::test(flavor = "multi_thread")]
async fn lan_host_removal_is_launch_only_and_refuses_later_fetches_but_keeps_copies() {
    let (h, server, url) = media_http_rig("media.local", AddressClass::Lan).await;
    server.image("/second.png", png(5, 5), "image/png");
    let key = format!("media.local:{}", server.addr.port());
    let added = h
        .post("/api/v1/rundown/edits", Some(add_item_body(&url)))
        .await;
    let item = added.body["insertedItems"][0].as_str().unwrap().to_owned();
    let (mut gated, addr) = gated_listener(&h).await;
    let r = request(
        addr,
        "POST",
        "/api/v1/media/lan-hosts",
        &[LAUNCH],
        Some(json!({"host": key})),
    )
    .await;
    assert_eq!(r.status, 200, "{r:?}");
    wait_state(&h, &url, "saved").await;
    h.rig
        .handle
        .take(crate::playout::Selector::Item {
            item_id: item.parse().unwrap(),
        })
        .await
        .unwrap();
    h.rig.settle().await;
    let on_air = h.rig.page("1").instance_on(1).unwrap().data["logo"].clone();
    assert!(on_air.as_str().unwrap().starts_with("/media/"), "{on_air}");
    let encoded = key.replace(':', "%3A");
    let denied = crate::playout::wording::fill(
        media_wording::APPROVE_HOST_ON_PLAYOUT_COMPUTER,
        &[("host", &media_wording::display_host(&key))],
    );
    // A remote client (access token) cannot remove; neither can the ungated router.
    let r = request(
        addr,
        "DELETE",
        &format!("/api/v1/media/lan-hosts/{encoded}"),
        &[BEARER],
        None,
    )
    .await;
    assert_eq!((r.status, r.title()), (403, denied.as_str()), "{r:?}");
    let r = h
        .req(
            "DELETE",
            &format!("/api/v1/media/lan-hosts/{encoded}"),
            None,
        )
        .await;
    assert_eq!(r.status, 403, "{r:?}");
    assert_eq!(
        h.settings.snapshot().document.media.lan_image_hosts,
        vec![key.clone()]
    );
    // The launch token removes it (idempotent); the settings and the list agree.
    let r = request(
        addr,
        "DELETE",
        &format!("/api/v1/media/lan-hosts/{encoded}"),
        &[LAUNCH],
        None,
    )
    .await;
    assert_eq!(
        (r.status, r.body["lanImageHosts"].clone()),
        (200, json!([])),
        "{r:?}"
    );
    let r = request(
        addr,
        "DELETE",
        &format!("/api/v1/media/lan-hosts/{encoded}"),
        &[LAUNCH],
        None,
    )
    .await;
    assert_eq!(
        (r.status, r.body["lanImageHosts"].clone()),
        (200, json!([]))
    );
    assert!(
        h.settings
            .snapshot()
            .document
            .media
            .lan_image_hosts
            .is_empty()
    );
    let r = request(
        addr,
        "DELETE",
        "/api/v1/media/lan-hosts/not%20a%20host",
        &[LAUNCH],
        None,
    )
    .await;
    assert_eq!(r.status, 422, "{r:?}");
    gated.shutdown().await;
    // The saved copy stays in use: the list says so and air is untouched.
    let entry = wait_state(&h, &url, "saved").await;
    assert_eq!(entry["blanked"], false);
    assert_eq!(h.rig.page("1").instance_on(1).unwrap().data["logo"], on_air);
    // A later fetch of that host is refused again, keeping the copy.
    let hits = server.total_hits();
    let r = h
        .post("/api/v1/rundown/media/refresh", Some(json!({"url": url})))
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    let entry = wait_state(&h, &url, "unreachableUsingCopy").await;
    assert_eq!(entry["category"], "lanNotApproved");
    assert_eq!(entry["approvalHost"], key);
    assert_eq!(entry["blanked"], false);
    assert_eq!(entry["copy"]["width"], 16);
    assert_eq!(
        server.total_hits(),
        hits,
        "nothing was fetched after the removal"
    );
    assert_eq!(h.rig.page("1").instance_on(1).unwrap().data["logo"], on_air);
    // A new link on the same host has no copy: refused and blanked, never fetched.
    let second = format!("http://media.local:{}/second.png", server.addr.port());
    let r = h
        .post("/api/v1/rundown/edits", Some(add_item_body(&second)))
        .await;
    assert_eq!(r.status, 200);
    let entry = wait_state(&h, &second, "refused").await;
    assert_eq!(
        (entry["blanked"].clone(), entry["approvalHost"].clone()),
        (json!(true), json!(key))
    );
    assert!(server.hits("/second.png").is_empty());
}

/// franky review finding: `PUT /api/v1/settings` is a user route, so a remote client must not
/// be able to write `media.lanImageHosts` past the launch-token-only rule (ADR 0177 §5.3). The
/// stored list is kept silently; the launch token may change it.
#[tokio::test(flavor = "multi_thread")]
async fn settings_put_keeps_lan_hosts_unless_it_carries_the_launch_token() {
    let (h, server, url) = media_http_rig("media.local", AddressClass::Lan).await;
    let key = format!("media.local:{}", server.addr.port());
    h.post("/api/v1/rundown/edits", Some(add_item_body(&url)))
        .await;
    wait_state(&h, &url, "refused").await;
    let (mut gated, addr) = gated_listener(&h).await;
    let snapshot = h.get("/api/v1/settings").await;
    let mut rev = snapshot.body["rev"].as_u64().unwrap();
    let mut document = snapshot.body["document"].clone();
    document["media"]["lanImageHosts"] = json!([key]);
    // The ungated router (no credential) and a remote access-token client: 200, nothing changes.
    for credential in [None, Some(BEARER)] {
        let r = match credential {
            None => put_settings(h.addr(), None, document.clone(), rev).await,
            Some(c) => put_settings(addr, Some(c), document.clone(), rev).await,
        };
        assert_eq!(r.status, 200, "{credential:?}: {r:?}");
        rev = r.body["rev"].as_u64().unwrap_or(rev);
        assert!(
            h.settings
                .snapshot()
                .document
                .media
                .lan_image_hosts
                .is_empty(),
            "{credential:?} wrote the list"
        );
    }
    // The host is still refused; nothing was fetched.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let entry = wait_state(&h, &url, "refused").await;
    assert_eq!(entry["category"], "lanNotApproved");
    assert_eq!(server.total_hits(), 0);
    // A document from a client that omits `media` keeps the stored list too (any credential).
    let mut without = h.get("/api/v1/settings").await.body["document"].clone();
    without.as_object_mut().unwrap().remove("media");
    let r = put_settings(addr, Some(LAUNCH), without, rev).await;
    assert_eq!(r.status, 200, "{r:?}");
    rev = r.body["rev"].as_u64().unwrap();
    // The launch token may change the list; the approval then fetches the link (§5.4).
    let r = put_settings(addr, Some(LAUNCH), document.clone(), rev).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(
        h.settings.snapshot().document.media.lan_image_hosts,
        vec![key.clone()]
    );
    // The engine binary forwards settings revisions to the actor; the rig has no such loop, so
    // hand the list over as the binary would.
    h.rig.handle.set_lan_image_hosts(vec![key.clone()]).await;
    let entry = wait_state(&h, &url, "saved").await;
    assert_eq!(entry["copy"]["width"], 16);
    // A remote client can still read the list (acceptable: host names, not secrets).
    let r = request(addr, "GET", "/api/v1/settings", &[BEARER], None).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["document"]["media"]["lanImageHosts"], json!([key]));
    // And a remote PUT that would clear it keeps it.
    let mut clear = r.body["document"].clone();
    clear["media"]["lanImageHosts"] = json!([]);
    clear["server"]["accessToken"] = json!({"set": true});
    let r = put_settings(addr, Some(BEARER), clear, r.body["rev"].as_u64().unwrap()).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(
        h.settings.snapshot().document.media.lan_image_hosts,
        vec![key]
    );
    gated.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn allow_at_device_cap_returns_approved_limit_title() {
    let h = HttpRig::start().await;
    let (mut gated, addr) = gated_listener(&h).await;
    let snapshot = h.get("/api/v1/settings").await;
    let rev = snapshot.body["rev"].as_u64().unwrap();
    let mut full = snapshot.body["document"].clone();
    let hosts: Vec<String> = (0..64).map(|i| format!("dev{i}.local:80")).collect();
    full["media"]["lanImageHosts"] = json!(hosts);
    let r = put_settings(addr, Some(LAUNCH), full, rev).await;
    assert_eq!(r.status, 200, "64 hosts apply: {r:?}");
    let r = request(
        addr,
        "POST",
        "/api/v1/media/lan-hosts",
        &[LAUNCH],
        Some(json!({"host": "extra.local:80"})),
    )
    .await;
    gated.shutdown().await;
    assert_eq!(
        (r.status, r.title()),
        (422, media_wording::LAN_HOSTS_TOO_MANY)
    );
    assert_eq!(r.body["detail"], media_wording::LAN_HOSTS_TOO_MANY);
    assert_eq!(h.settings.snapshot().document.media.lan_image_hosts, hosts);
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_media_section_is_additive_and_validated() {
    let h = HttpRig::start().await;
    let (mut gated, addr) = gated_listener(&h).await;
    let snapshot = h.get("/api/v1/settings").await;
    let rev = snapshot.body["rev"].as_u64().unwrap();
    let mut without = snapshot.body["document"].clone();
    without.as_object_mut().unwrap().remove("media");
    let r = put_settings(addr, Some(LAUNCH), without, rev).await;
    assert_eq!(
        r.status, 200,
        "an older document without `media` applies: {r:?}"
    );
    let rev = r.body["rev"].as_u64().unwrap();
    let mut bad = h.get("/api/v1/settings").await.body["document"].clone();
    bad["media"]["lanImageHosts"] = json!(["Media.Local:80", "bad host", "media.local:80"]);
    let r = put_settings(addr, Some(LAUNCH), bad, rev).await;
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
    let messages: Vec<&str> = r.body["errors"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["message"].as_str())
        .collect();
    assert_eq!(
        messages,
        vec![
            "noPlayout can't read this device. Write it as name:port or IP address:port, such as stats-pc.local:8080.",
            "noPlayout can't read this device. Write it as name:port or IP address:port, such as stats-pc.local:8080.",
            "This device is already in the list."
        ]
    );
    let mut good = h.get("/api/v1/settings").await.body["document"].clone();
    good["media"]["lanImageHosts"] = json!(["media.local:80", "[fd00::1]:8080"]);
    let r = put_settings(addr, Some(LAUNCH), good, rev).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(
        h.settings.snapshot().document.media.lan_image_hosts,
        vec!["media.local:80".to_owned(), "[fd00::1]:8080".to_owned()]
    );
    gated.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn media_wire_samples_include_field_uses_and_a_saved_copy() {
    let samples = samples().await;
    let (_, _, list) = samples
        .iter()
        .find(|(name, _, _)| *name == "mediaList")
        .unwrap();
    let entries = list["media"].as_array().unwrap();
    assert_eq!(
        entries[0]["fields"],
        json!([{"item":entries[0]["items"][0], "key":"logo", "onAir":null}])
    );
    assert_eq!(entries[0]["pinLimit"], false);
    let saved = entries
        .iter()
        .find(|entry| entry["copy"].is_object())
        .expect("the wire fixture must exercise a saved copy, not only null copies");
    assert_eq!(
        saved["copy"]["src"],
        format!("/media/{}.png", crate::media::sha256_hex(&png(16, 16)))
    );
}

/// Wire fixtures (`openapi_wire_fixtures_match_real_handlers`): keep the refused logo first,
/// and exercise a real fetched/stored copy as well. The generator normalizes its port/time.
pub(super) async fn samples() -> Vec<(&'static str, &'static str, Value)> {
    let (h, server, saved_url) = media_http_rig("saved.test", AddressClass::Public).await;
    let url = "http://localhost/logo.png";
    let added = h
        .post("/api/v1/rundown/edits", Some(add_item_body(url)))
        .await;
    assert_eq!(added.status, 200, "{added:?}");
    let saved = h
        .post("/api/v1/rundown/edits", Some(add_item_body(&saved_url)))
        .await;
    assert_eq!(saved.status, 200, "{saved:?}");
    let copy = wait_state(&h, &saved_url, "saved").await;
    let response = h.get(copy["copy"]["src"].as_str().unwrap()).await;
    assert_eq!(response.status, 200);
    // The HTTP rig decodes all bodies as lossy UTF-8, including this real PNG.
    assert_eq!(response.raw, String::from_utf8_lossy(&png(16, 16)));
    assert_eq!(server.total_hits(), 1);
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
        (
            "lanHostRemove403",
            "ApiProblem",
            "DELETE",
            "/api/v1/media/lan-hosts/media.local%3A80",
            None,
            403,
        ),
    ] {
        let r = h.req(method, path, body).await;
        assert_eq!(r.status, status, "{name}: {r:?}");
        samples.push((name, ty, r.body));
    }
    let refused_id = serde_json::from_value(added.body["insertedItems"][0].clone()).unwrap();
    h.rig
        .handle
        .take(crate::playout::Selector::Item {
            item_id: refused_id,
        })
        .await
        .unwrap();
    h.rig.settle().await;
    h.rig.handle.save_now().await.unwrap();
    super::wire_fixtures::saved(&h).await;
    let warning = h.get("/api/v1/health").await;
    assert_eq!(
        warning.body["playout"]["instances"][0]["warningTone"],
        "warn"
    );
    samples.push(("mediaHealthWarn", "HealthView", warning.body));
    h.rig
        .handle
        .edit(crate::show::Edit::SetLiveUpdate {
            item_id: refused_id,
            live_update: false,
        })
        .await
        .unwrap();
    h.rig
        .handle
        .edit_data(refused_id, "logo", Some(json!(saved_url)))
        .await
        .unwrap();
    h.rig.handle.save_now().await.unwrap();
    super::wire_fixtures::saved(&h).await;
    let warning = h.get("/api/v1/health").await;
    assert_eq!(
        warning.body["playout"]["instances"][0]["warningTone"],
        "error"
    );
    samples.push(("mediaHealthError", "HealthView", warning.body));
    let saved_id = serde_json::from_value(saved.body["insertedItems"][0].clone()).unwrap();
    h.rig
        .handle
        .take(crate::playout::Selector::Item { item_id: saved_id })
        .await
        .unwrap();
    h.rig.settle().await;
    let warning = h.get("/api/v1/health").await;
    assert!(
        warning.body["playout"]["instances"][0]
            .get("warningTone")
            .is_none()
    );
    samples.push(("mediaHealthNoWarning", "HealthView", warning.body));
    samples
}
