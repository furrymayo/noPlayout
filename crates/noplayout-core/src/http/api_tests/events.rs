//! `/ws/events` (ADR 0125 §5): snapshot-first unless `since` is current, tally frames with Take
//! IDs for Companion, settings and health frames, the launch token from loopback.

use super::rig::*;
use crate::playout::tests::rig::hash;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

#[tokio::test(flavor = "multi_thread")]
async fn epoch_is_on_every_frame_and_health_and_idle_sockets_get_heartbeats() {
    let h = HttpRig::start().await;
    let health = h.get("/api/v1/health").await;
    let epoch = health.body["epoch"]
        .as_str()
        .expect("engine epoch")
        .to_owned();
    assert_eq!(epoch.len(), 32);
    assert!(epoch.bytes().all(|b| b.is_ascii_hexdigit()));
    let mut socket = connect(&h, "").await;
    for kind in ["snapshot", "health", "settings"] {
        let f = next_frame(&mut socket).await;
        assert_eq!(f["kind"], kind);
        assert_eq!(f["epoch"], epoch);
    }
    // No incoming ping is needed. Bound at 7 seconds to allow scheduler jitter, not 15.
    let f = tokio::time::timeout(std::time::Duration::from_secs(7), async {
        loop {
            let Some(Ok(Message::Text(t))) = socket.next().await else {
                continue;
            };
            let f: Value = serde_json::from_str(&t).unwrap();
            assert_eq!(f["epoch"], epoch);
            if f["kind"] == "heartbeat" {
                break f;
            }
        }
    })
    .await
    .expect("heartbeat after 5 seconds of idle");
    assert_eq!(f["payload"], json!({}));
    assert_eq!(f["rev"], h.rig.handle.snapshot().await.unwrap().rev);
    assert_eq!(h.get("/api/v1/health").await.body["epoch"], epoch);
}

#[tokio::test(flavor = "multi_thread")]
async fn direct_ograf_load_emits_a_revisioned_channels_frame_on_the_socket() {
    let h = HttpRig::with_library().await;
    let graphics = h.get("/ograf/v1/graphics").await;
    let id = graphics.body["graphics"][0]["id"].clone();
    let mut socket = connect(&h, "").await;
    let snapshot = next_frame(&mut socket).await;
    let floor = snapshot["rev"].as_u64().unwrap();
    let epoch = snapshot["epoch"].clone();
    let response = h
        .post(
            "/ograf/v1/renderers/1/target/graphicInstance/load",
            Some(json!({"renderTarget": {"layer": 1}, "graphicId": id, "params": {"data": {}}})),
        )
        .await;
    assert_eq!(response.status, 200);
    h.rig.settle().await;
    let expected = serde_json::to_value(h.rig.handle.snapshot().await.unwrap().channels).unwrap();
    let f = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let f = next_frame(&mut socket).await;
            assert_eq!(f["epoch"], epoch);
            if f["kind"] == "channels" && f["payload"]["channels"] == expected {
                break f;
            }
        }
    })
    .await
    .expect("OGraf changed channels, even though tally did not change");
    assert!(f["rev"].as_u64().unwrap() > floor);
    assert_eq!(
        f["payload"]["channels"]["1"]["onAir"][0]["instanceId"],
        response.body["graphicInstanceId"]
    );
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(h: &HttpRig, query: &str) -> Socket {
    let url = format!("ws://127.0.0.1:{}/ws/events{query}", h.port);
    let (socket, response) = tokio_tungstenite::connect_async(url).await.unwrap();
    assert_eq!(response.status().as_u16(), 101);
    socket
}

async fn next_frame(socket: &mut Socket) -> Value {
    loop {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), socket.next())
            .await
            .expect("a frame within 5 s")
            .expect("socket open")
            .unwrap();
        match msg {
            Message::Text(t) => return serde_json::from_str(&t).unwrap(),
            Message::Ping(_) | Message::Pong(_) => continue,
            other => panic!("unexpected {other:?}"),
        }
    }
}

/// Read frames until one of `kind` arrives (skipping others), bounded.
async fn frame_of(socket: &mut Socket, kind: &str) -> Value {
    for _ in 0..50 {
        let f = next_frame(socket).await;
        if f["kind"] == kind {
            return f;
        }
    }
    panic!("no {kind} frame");
}

#[tokio::test(flavor = "multi_thread")]
async fn connect_gets_snapshot_health_and_settings_then_live_tally_with_take_ids() {
    let h = HttpRig::start().await;
    let s = h
        .rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    let n = h.rig.take_id(s).await;
    let mut ws = connect(&h, "").await;
    let snapshot = next_frame(&mut ws).await;
    assert_eq!(snapshot["kind"], "snapshot");
    let rev = snapshot["rev"].as_u64().unwrap();
    assert_eq!(snapshot["payload"]["rev"], rev);
    assert!(snapshot["payload"]["show"]["name"].is_string());
    // Tally lists items on air or cued only; nothing is yet.
    assert_eq!(snapshot["payload"]["tally"], json!([]));
    let health = next_frame(&mut ws).await;
    assert_eq!(
        (health["kind"].as_str(), health["rev"].as_u64()),
        (Some("health"), Some(rev))
    );
    assert_eq!(health["payload"]["listener"]["state"], "listening");
    let settings = next_frame(&mut ws).await;
    assert_eq!(settings["kind"], "settings");
    assert_eq!(settings["payload"]["rev"], h.settings.snapshot().rev);
    assert_eq!(settings["payload"]["status"]["loadedFrom"], "defaults");

    // A take: a tally frame says the item is on air on channel 1, layer 1 (red for Companion).
    let r = h.post(&format!("/api/v1/takeid/{n}/take"), None).await;
    assert_eq!(r.status, 200);
    let tally = frame_of(&mut ws, "tally").await;
    assert!(tally["rev"].as_u64().unwrap() > rev);
    let item = &tally["payload"]["items"][0];
    assert_eq!(item["takeId"], n);
    assert_eq!(item["itemId"], s.to_string());
    assert_eq!(item["onAir"], json!([{"channel": "1", "layer": 1}]));
    assert_eq!(item["cued"], json!([]));

    // A committed settings change arrives as a settings frame.
    let snap = h.settings.snapshot();
    let mut doc = serde_json::to_value(&snap.document).unwrap();
    doc["ui"]["clock24h"] = json!(false);
    h.settings.put(snap.rev, doc, false).await.unwrap();
    let frame = frame_of(&mut ws, "settings").await;
    assert_eq!(frame["payload"]["rev"], h.settings.snapshot().rev);
    assert_ne!(frame["payload"]["rev"], snap.rev);

    // A health change arrives within the 1 Hz tick; an unchanged health sends nothing.
    h.listener
        .send(crate::http::ListenerStatus::Failed {
            port: 8686,
            scope: crate::settings::Scope::Anyone,
            reason: "Port 8686 is already used by another program.".into(),
            suggested_port: Some(8687),
        })
        .unwrap();
    let frame = frame_of(&mut ws, "health").await;
    assert_eq!(frame["payload"]["listener"]["state"], "failed");
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn since_current_skips_the_snapshot_and_a_stale_since_gets_one() {
    let h = HttpRig::start().await;
    h.rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    // SaveNow starts a write; only Saved is the actor's SaveDone barrier.
    // Otherwise autosave can advance rev after sampling it but before upgrade.
    h.rig.handle.save_now().await.unwrap();
    let rev = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let snapshot = h.rig.handle.snapshot().await.unwrap();
            if snapshot.autosave.state == crate::playout::AutosaveState::Saved {
                break snapshot.rev;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the real show save completed before the current-since upgrade");
    let mut ws = connect(&h, &format!("?since={rev}")).await;
    let first = next_frame(&mut ws).await;
    assert_eq!(
        first["kind"], "health",
        "no snapshot when the client is current"
    );
    let mut stale = connect(&h, "?since=1").await;
    let first = next_frame(&mut stale).await;
    assert_eq!(first["kind"], "snapshot");
    assert_eq!(first["rev"], rev);
    // Events after the snapshot carry higher revisions only; nothing at or below it repeats.
    h.rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    let f = frame_of(&mut stale, "show").await;
    assert!(f["rev"].as_u64().unwrap() > rev);
    let f = frame_of(&mut ws, "show").await;
    assert!(f["rev"].as_u64().unwrap() > rev);
}

#[tokio::test(flavor = "multi_thread")]
async fn events_socket_needs_the_playout_service() {
    let state = std::sync::Arc::new(crate::http::ApiState::default());
    let socket = crate::http::bind(0).await.unwrap();
    let addr = socket.local_addr().unwrap();
    let stop = std::sync::Arc::new(tokio::sync::Notify::new());
    tokio::spawn(crate::http::serve_router(
        socket,
        crate::http::router_with_settings(state),
        stop.clone(),
    ));
    let Err(err) =
        tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{}/ws/events", addr.port())).await
    else {
        panic!("refused while starting");
    };
    assert!(err.to_string().contains("503"), "{err}");
    stop.notify_one();
}

#[tokio::test(flavor = "multi_thread")]
async fn stalled_socket_heartbeat_never_runs_ahead_of_queued_revisions() {
    let _guard = crate::http::events::test_stall_lock().lock().await;
    let stall = crate::http::events::test_stall();
    struct Release;
    impl Drop for Release {
        fn drop(&mut self) {
            crate::http::events::test_stall().send_replace(true);
        }
    }
    let _release = Release;
    stall.send_replace(false);
    let h = HttpRig::start().await;
    let mut ws = connect_stalled_phase(&h, "", "live").await;
    let initial = next_frame(&mut ws).await;
    let rev = initial["rev"].as_u64().unwrap();
    assert_eq!(next_frame(&mut ws).await["kind"], "health");
    assert_eq!(next_frame(&mut ws).await["kind"], "settings");
    h.rig
        .handle
        .rename_show("Queued while stalled")
        .await
        .unwrap();
    let queued_rev = h.rig.handle.snapshot().await.unwrap().rev;
    assert!(queued_rev > rev);
    let heartbeat = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        loop {
            if let Some(Ok(Message::Text(text))) = ws.next().await {
                let frame: Value = serde_json::from_str(&text).unwrap();
                if frame["kind"] == "heartbeat" {
                    break frame;
                }
            } else {
                panic!("socket closed");
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(
        heartbeat["rev"], rev,
        "heartbeat may not advertise queued actor revisions"
    );
    // Reconnecting from that heartbeat must resync, not skip the queued change.
    let mut reconnect = connect(&h, &format!("?since={rev}")).await;
    assert_eq!(next_frame(&mut reconnect).await["kind"], "snapshot");
    stall.send_replace(true);
    let show = frame_of(&mut ws, "show").await;
    assert_eq!(
        show["rev"], queued_rev,
        "heartbeat must not discard queued frames"
    );
}

/// Review R-E finding 8: a `since` that is no number is a 400 problem, not axum's text.
#[tokio::test(flavor = "multi_thread")]
async fn since_that_is_no_number_is_a_400_problem() {
    let h = HttpRig::start().await;
    let r = h.get("/ws/events?since=abc").await;
    assert_eq!(r.status, 400, "{r:?}");
    assert!(r.is_problem(), "{}", r.headers);
    assert_eq!(r.title(), "The since parameter must be a revision number.");
    let Err(err) =
        tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{}/ws/events?since=abc", h.port))
            .await
    else {
        panic!("refused");
    };
    assert!(err.to_string().contains("400"), "{err}");
}

/// Review R-E finding 8: at most `MAX_EVENT_SOCKETS` event sockets; the next one is refused
/// with a 503 problem before the upgrade, and a slot frees when a socket closes.
#[tokio::test(flavor = "multi_thread")]
async fn event_sockets_are_capped_and_a_slot_frees_on_close() {
    use crate::http::events::MAX_EVENT_SOCKETS;
    let h = HttpRig::start().await;
    let mut open = vec![];
    for _ in 0..MAX_EVENT_SOCKETS {
        let mut ws = connect(&h, "").await;
        assert_eq!(next_frame(&mut ws).await["kind"], "snapshot");
        open.push(ws);
    }
    let url = format!("ws://127.0.0.1:{}/ws/events", h.port);
    let Err(err) = tokio_tungstenite::connect_async(&url).await else {
        panic!("the 33rd is refused");
    };
    let tokio_tungstenite::tungstenite::Error::Http(response) = err else {
        panic!("{err}");
    };
    assert_eq!(response.status().as_u16(), 503);
    let body: Value = serde_json::from_slice(response.body().as_deref().unwrap_or(&[])).unwrap();
    assert_eq!(
        body["title"],
        "Too many event connections. Close one and try again."
    );
    assert!(
        response
            .headers()
            .get("content-type")
            .is_some_and(|c| c.as_bytes().starts_with(b"application/problem+json"))
    );
    // Closing one frees its slot (once the server has seen the close).
    let mut ws = open.pop().unwrap();
    ws.close(None).await.unwrap();
    drop(ws);
    let mut admitted = None;
    for _ in 0..100 {
        if let Ok((ws, _)) = tokio_tungstenite::connect_async(&url).await {
            admitted = Some(ws);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let mut ws = admitted.expect("a slot freed");
    assert_eq!(next_frame(&mut ws).await["kind"], "snapshot");
}

/// Connect with the test stall header: the server holds the socket between its subscribe and
/// its snapshot until the test releases it.
async fn connect_stalled(h: &HttpRig, query: &str) -> Socket {
    connect_stalled_phase(h, query, "1").await
}

async fn connect_stalled_phase(h: &HttpRig, query: &str, phase: &str) -> Socket {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut request = format!("ws://127.0.0.1:{}/ws/events{query}", h.port)
        .into_client_request()
        .unwrap();
    request.headers_mut().insert(
        crate::http::events::TEST_STALL_HEADER,
        phase.parse().unwrap(),
    );
    let (socket, response) = tokio_tungstenite::connect_async(request).await.unwrap();
    assert_eq!(response.status().as_u16(), 101);
    socket
}

/// Wait until autosave is quiet (`Saved`: no write in flight, no debounce armed) and return the
/// playout revision then. Autosave's own events are real product events that land on their
/// own schedule: the start-up write is not awaited (`install` at start), and any edit's
/// debounce writes later and emits again. Sampled anywhere else, a revision can include or
/// miss one of them, so a test that counts one edit's revisions samples here. `kick` writes
/// now (`save_now`) instead of waiting out the debounce of the test's last edit.
async fn quiet_rev(h: &HttpRig, kick: bool) -> u64 {
    if kick {
        h.rig.handle.save_now().await.unwrap();
    }
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let snapshot = h.rig.handle.snapshot().await.unwrap();
            if snapshot.autosave.state == crate::playout::AutosaveState::Saved {
                break snapshot.rev;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("autosave went quiet")
}

/// Review R-E finding 8, at socket level: (a) a subscriber that fell behind by more than the
/// event buffer gets a `snapshot` frame and then only events above its revision; (b) with
/// `since` equal to the revision at snapshot time, an event that landed between the server's
/// subscribe and its snapshot is not repeated (the floor is the snapshot's revision always).
#[tokio::test(flavor = "multi_thread")]
async fn lagged_socket_gets_a_snapshot_and_since_current_never_repeats_an_event() {
    let _guard = crate::http::events::test_stall_lock().lock().await;
    let h = HttpRig::start().await;
    let stall = crate::http::events::test_stall();
    // How many revisions one rename bumps (every emitted event is one revision). Sampled with
    // autosave quiet: the start-up write's `saved` event can otherwise land between r0 and
    // the rename and be counted as the rename's.
    let r0 = quiet_rev(&h, false).await;
    h.rig.handle.rename_show("Probe").await.unwrap();
    let per_rename = h.rig.handle.snapshot().await.unwrap().rev - r0;
    assert!(per_rename >= 1);

    // (a) Lag: EVENT_BUFFER + 50 events while the socket is held before its snapshot.
    stall.send_replace(false);
    let mut ws = connect_stalled(&h, "").await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    for i in 0..(crate::playout::EVENT_BUFFER as u64 + 50) {
        h.rig
            .handle
            .rename_show(&format!("Show {i}"))
            .await
            .unwrap();
    }
    // (A Change's `revision` is the show document's; frames carry the playout event rev.)
    let last = h.rig.handle.snapshot().await.unwrap().rev;
    stall.send_replace(true);
    let first = next_frame(&mut ws).await;
    assert_eq!(first["kind"], "snapshot");
    let snap_rev = first["rev"].as_u64().unwrap();
    assert!(snap_rev >= last, "{snap_rev} < {last}");
    // health, settings, then the lagged receiver's own snapshot (the EventStream's), then
    // nothing at or below the snapshot revision.
    let mut kinds = vec![];
    let mut lagged_snapshot = false;
    for _ in 0..6 {
        let f = next_frame(&mut ws).await;
        kinds.push(f["kind"].as_str().unwrap().to_owned());
        if f["kind"] == "snapshot" {
            lagged_snapshot = true;
            assert!(f["rev"].as_u64().unwrap() >= snap_rev);
            break;
        }
        assert!(
            f["kind"] == "health" || f["kind"] == "settings",
            "an old event leaked: {f}"
        );
    }
    assert!(lagged_snapshot, "no snapshot after the lag: {kinds:?}");
    // The lag's renames armed autosave; quiet it so `after` is exactly the rename's.
    quiet_rev(&h, true).await;
    h.rig.handle.rename_show("After").await.unwrap();
    let after = h.rig.handle.snapshot().await.unwrap().rev;
    let f = frame_of(&mut ws, "show").await;
    assert_eq!(f["rev"].as_u64(), Some(after));
    ws.close(None).await.unwrap();

    // (b) since == the revision the snapshot will have: the event that made it so is not sent.
    // `now` is sampled with autosave quiet, so only the rename moves it to `now + per_rename`.
    let now = quiet_rev(&h, true).await;
    stall.send_replace(false);
    let mut ws = connect_stalled(&h, &format!("?since={}", now + per_rename)).await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    h.rig.handle.rename_show("Landed").await.unwrap();
    let landed = h.rig.handle.snapshot().await.unwrap().rev;
    assert_eq!(landed, now + per_rename);
    stall.send_replace(true);
    let f = next_frame(&mut ws).await;
    assert_eq!(
        f["kind"], "health",
        "no snapshot: the client is current ({f})"
    );
    let f = next_frame(&mut ws).await;
    assert_eq!(f["kind"], "settings");
    // Quiet autosave again so `next` is exactly the rename's; its own frames (above `since`)
    // are skipped by `frame_of`, and a repeated `Landed` show event would still come first.
    quiet_rev(&h, true).await;
    h.rig.handle.rename_show("Next").await.unwrap();
    let next = h.rig.handle.snapshot().await.unwrap().rev;
    let f = frame_of(&mut ws, "show").await;
    assert_eq!(
        f["rev"].as_u64(),
        Some(next),
        "the event at the client's own revision was repeated: {f}"
    );
    ws.close(None).await.unwrap();
}
