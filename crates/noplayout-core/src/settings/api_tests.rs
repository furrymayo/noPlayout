use super::fs::FaultFs;
use super::store_tests::{Fake, open};
use super::*;
use axum::Router;
use serde_json::{Value, json};
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(super) async fn request(
    app: Router,
    method: &str,
    path: &str,
    headers: &str,
    body: &str,
) -> (u16, String, Value) {
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let result = request_at(addr, method, path, headers, body).await;
    task.abort();
    let _ = task.await;
    result
}
pub(super) async fn request_at(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &str,
    body: &str,
) -> (u16, String, Value) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let data = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}\r\n{body}", body.len());
        stream.write_all(data.as_bytes()).await.unwrap();
        let mut bytes = Vec::new(); stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8(bytes).unwrap(); let (head, body) = text.split_once("\r\n\r\n").unwrap();
        let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, head.to_owned(), serde_json::from_str(body).unwrap_or(Value::Null))
    }).await.expect("HTTP request bounded")
}
pub(super) async fn get(h: &SettingsHandle) -> SettingsSnapshot {
    let (status, headers, body) =
        request(routes(h.clone()), "GET", "/api/v1/settings", "", "").await;
    assert_eq!(status, 200);
    let snapshot: SettingsSnapshot = serde_json::from_value(body).unwrap();
    assert!(headers.contains(&format!("etag: \"{}\"", snapshot.rev)));
    snapshot
}
#[tokio::test]
async fn engine_health_exposes_recovery_status_not_settings_document() {
    let fs = FaultFs::default();
    let (h, _) = open(&fs).await;
    h.close().await;
    use super::fs::SettingsFs;
    fs.write(std::path::Path::new("profile/settings.json"), b"truncated")
        .unwrap();
    let (h, _) = open(&fs).await;
    assert_eq!(h.snapshot().status.loaded_from, LoadedFrom::LastGood);
    let slot = std::sync::Arc::new(std::sync::OnceLock::new());
    assert!(slot.set(h.clone()).is_ok());
    let state = std::sync::Arc::new(crate::http::ApiState {
        health: crate::health::HealthState::new(),
        settings: slot,
        ..crate::http::ApiState::default()
    });
    let app = crate::http::router_with_settings(state);
    let (status, _, body) = request(app, "GET", "/api/v1/health", "", "").await;
    assert_eq!(status, 200);
    assert_eq!(
        body["settings"],
        serde_json::to_value(h.snapshot().status).unwrap()
    );
    assert_eq!(body["settings"]["rejected"].as_array().unwrap().len(), 1);
    assert!(body["settings"].get("document").is_none());
    h.close().await;
}

#[tokio::test]
async fn pending_settings_routes_refuse_until_bootstrap_publishes_handle() {
    let slot = std::sync::Arc::new(std::sync::OnceLock::new());
    let app = pending_routes(slot.clone(), None);
    let (status, _, body) = request(app.clone(), "GET", "/api/v1/settings", "", "").await;
    assert_eq!(status, 503);
    assert_eq!(body["detail"], "Settings aren't available. Try again.");
    let (h, _) = open(&FaultFs::default()).await;
    assert!(slot.set(h.clone()).is_ok());
    let (status, _, body) = request(app, "GET", "/api/v1/settings", "", "").await;
    assert_eq!(status, 200);
    assert_eq!(body["rev"], h.snapshot().rev);
    h.close().await;
}

#[tokio::test]
async fn harness_refuses_channel_and_server_puts_before_disk_or_resources_change() {
    let fs = FaultFs::default();
    let fake = Fake::default();
    let (h, _) = SettingsStore::open_in_mode(
        "profile".into(),
        std::sync::Arc::new(fs.clone()),
        fake.clone(),
        SettingsMode::Harness,
    )
    .await
    .unwrap();
    let old = h.snapshot();
    let files = fs.files();
    for (section, message) in [
        (
            "channels",
            "Channels are set by the test harness for this run.",
        ),
        (
            "server",
            "Remote control is set by the test harness for this run.",
        ),
    ] {
        let mut doc = old.document.clone();
        if section == "channels" {
            doc.channels[0].name = "Changed".into();
        } else {
            doc.server.port += 1;
        }
        let (status, _, body) = request(
            routes(h.clone()),
            "PUT",
            "/api/v1/settings?confirmRestart=1",
            &format!("If-Match: \"{}\"\r\n", old.rev),
            &serde_json::to_string(&doc).unwrap(),
        )
        .await;
        assert_eq!(status, 409, "{section}");
        assert_eq!(body["detail"], message);
        assert_eq!(h.snapshot().document, old.document);
        assert_eq!(h.snapshot().rev, old.rev);
        assert_eq!(fs.files(), files);
    }
    assert!(
        fake.0
            .lock()
            .unwrap()
            .applied
            .iter()
            .all(|s| matches!(s, Step::RossTalk(..)))
    );
    h.close().await;
}

#[tokio::test]
async fn settings_routes_get_put_precondition_validation_and_problem_shapes() {
    let fs = FaultFs::default();
    let (h, _fake): (_, Fake) = open(&fs).await;
    let old = get(&h).await;
    let (status, headers, body) =
        request(routes(h.clone()), "PUT", "/api/v1/settings", "", "{}").await;
    assert_eq!(status, 428);
    assert!(headers.contains("application/problem+json"));
    assert_eq!(body["status"], 428);
    let headers = format!("If-Match: \"{}\"\r\n", old.rev);
    let (status, _, body) =
        request(routes(h.clone()), "PUT", "/api/v1/settings", &headers, "{").await;
    assert_eq!(status, 422);
    assert!(body["errors"].is_array());
    let mut doc = old.document;
    doc.ui.clock24h = false;
    let data = serde_json::to_string(&doc).unwrap();
    let (status, _, body) = request(
        routes(h.clone()),
        "PUT",
        "/api/v1/settings",
        &headers,
        &data,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["rev"], old.rev + 1);
    let (status, _, body) = request(
        routes(h.clone()),
        "PUT",
        "/api/v1/settings",
        &headers,
        &data,
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["type"], "about:blank");
    let (status, _, body) = request(
        routes(h.clone()),
        "POST",
        "/api/v1/settings/reapply",
        "",
        "",
    )
    .await;
    assert_eq!(status, 200);
    // Nothing to apply: the revision stays (R1-6).
    assert_eq!(body["rev"], old.rev + 1);
    assert_eq!(get(&h).await.document, doc);
    h.close().await;
}
#[tokio::test]
async fn restart_confirmation_is_required_only_for_affected_onair_channels() {
    let fs = FaultFs::default();
    let (h, fake) = open(&fs).await;
    let old = get(&h).await;
    fake.0.lock().unwrap().onair = 2;
    let mut doc = old.document.clone();
    doc.channels[0].format = crate::channelspec::FORMATS[1].1.into();
    let headers = format!("If-Match: \"{}\"\r\n", old.rev);
    let body = serde_json::to_string(&doc).unwrap();
    let (status, _, problem) = request(
        routes(h.clone()),
        "PUT",
        "/api/v1/settings",
        &headers,
        &body,
    )
    .await;
    assert_eq!(status, 428);
    assert_eq!(
        problem["restartNeeded"],
        json!([{"channel":"1","name":"Main","onAir":2}])
    );
    assert_eq!(get(&h).await.rev, old.rev);
    let (status, _, _) = request(
        routes(h.clone()),
        "PUT",
        "/api/v1/settings?confirmRestart=1",
        &headers,
        &body,
    )
    .await;
    assert_eq!(status, 200);
    h.close().await;
}

/// R1-8 (ADR 0115 amendment): a LAN peer reads `accessToken: {set}` and never the token; a PUT
/// that sends that shape keeps the stored value, `{set: false}` clears it.
#[test]
fn lan_peer_snapshot_hides_the_token_and_the_put_shape_keeps_it() {
    let mut doc = Settings::default();
    doc.server.access_token = Some("user_token_000000".into());
    // Review R-E finding 4: the status (rejected files, backups) is redacted for both peers
    // through the one home `diagnostics::settings_status_for_export` (ADR 0125 §7).
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .expect("a home directory in the test environment");
    let mut status = SettingsStatus::default();
    status.rejected.push(super::store::Rejected {
        file: format!("{home}/noPlayout/settings.json"),
        reason: "Couldn't read the file.".into(),
        at: "2026-12-06T00:00:00Z".into(),
    });
    let snapshot = SettingsSnapshot {
        document: doc.clone(),
        rev: 3,
        status,
    };
    let data = std::path::PathBuf::from(format!("{home}/noPlayout"));
    let lan = snapshot_for_peer(&snapshot, false, Some(&data));
    assert_eq!(
        lan["document"]["server"]["accessToken"],
        json!({"set": true})
    );
    assert_eq!(lan["rev"], 3);
    assert!(!lan.to_string().contains("user_token_000000"));
    assert_eq!(
        lan["status"]["rejected"][0]["file"], "~/noPlayout/settings.json",
        "{lan}"
    );
    assert!(!lan.to_string().contains(&home), "{lan}");
    // GAP-E7: only loopback peers see storage paths, including paths outside home.
    assert!(lan["status"]["paths"].is_null());
    let local = snapshot_for_peer(&snapshot, true, Some(&data));
    assert_eq!(
        local["status"]["paths"],
        json!({
            // Native separators: `paths.rs` joins with `Path::join` (`\` on Windows).
            "data": data.display().to_string(),
            "shows": data.join("shows").display().to_string(),
            "library": data.join("library").display().to_string(),
            "logs": data.join("logs").display().to_string(),
            "backups": data.join("backups").display().to_string(),
        }),
        "{local}"
    );
    assert!(snapshot_for_peer(&snapshot, true, None)["status"]["paths"].is_null());
    assert_eq!(
        local["document"]["server"]["accessToken"],
        "user_token_000000"
    );
    assert_eq!(
        local["status"]["rejected"][0]["file"],
        "~/noPlayout/settings.json"
    );
    let mut v = json!({"server": {"accessToken": {"set": true}}});
    keep_stored_token(&mut v, Some("user_token_000000"));
    assert_eq!(v["server"]["accessToken"], "user_token_000000");
    let mut v = json!({"server": {"accessToken": {"set": true}}});
    keep_stored_token(&mut v, None);
    assert!(v["server"]["accessToken"].is_null());
    let mut v = json!({"server": {"accessToken": {"set": false}}});
    keep_stored_token(&mut v, Some("user_token_000000"));
    assert!(v["server"]["accessToken"].is_null());
    let mut v = json!({"server": {"accessToken": "other_token_00000"}});
    keep_stored_token(&mut v, Some("user_token_000000"));
    assert_eq!(v["server"]["accessToken"], "other_token_00000");
    let mut v = json!({"ui": {}});
    keep_stored_token(&mut v, Some("x"));
    assert_eq!(v, json!({"ui": {}}));
}
#[test]
fn lan_storage_paths_are_null_even_outside_home() {
    let snapshot = SettingsSnapshot {
        document: Settings::default(),
        rev: 1,
        status: SettingsStatus::default(),
    };
    let data = std::path::Path::new("/Volumes/ShowDisk/noPlayout-data");
    let lan = snapshot_for_peer(&snapshot, false, Some(data));
    assert_eq!(lan["status"].get("paths"), Some(&Value::Null));
    assert!(!lan.to_string().contains("ShowDisk"));
    let local = snapshot_for_peer(&snapshot, true, Some(data));
    assert_eq!(
        local["status"]["paths"],
        serde_json::to_value(crate::paths::storage_paths(data)).unwrap()
    );
}

#[tokio::test]
async fn put_with_set_true_keeps_the_stored_access_token() {
    let fs = FaultFs::default();
    let (h, _) = open(&fs).await;
    let snap = get(&h).await;
    let mut doc = serde_json::to_value(&snap.document).unwrap();
    doc["server"]["accessToken"] = json!("user_token_000000");
    let (status, _, body) = request(
        routes(h.clone()),
        "PUT",
        "/api/v1/settings",
        &format!("If-Match: \"{}\"\r\n", snap.rev),
        &doc.to_string(),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let rev = body["rev"].as_u64().unwrap();
    doc["server"]["accessToken"] = json!({"set": true});
    doc["ui"]["clock24h"] = json!(false);
    let (status, _, body) = request(
        routes(h.clone()),
        "PUT",
        "/api/v1/settings",
        &format!("If-Match: \"{rev}\"\r\n"),
        &doc.to_string(),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let now = h.snapshot().document;
    assert_eq!(
        now.server.access_token.as_deref(),
        Some("user_token_000000")
    );
    assert!(!now.ui.clock24h);
    let rev = body["rev"].as_u64().unwrap();
    doc["server"]["accessToken"] = json!({"set": false});
    let (status, _, body) = request(
        routes(h.clone()),
        "PUT",
        "/api/v1/settings",
        &format!("If-Match: \"{rev}\"\r\n"),
        &doc.to_string(),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(h.snapshot().document.server.access_token, None);
    h.close().await;
}
