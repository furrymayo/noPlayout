//! Host protocol end to end over a real socket (PLAN §4.3, §2.14): registration and refusal
//! codes, snapshot-then-live ordering, dev `ctl` through the internal route, and the
//! authoritative result reaching the caller.

use futures_util::{SinkExt, StreamExt};
use noplayout_core::client;
use noplayout_core::ctl::Ctl;
use noplayout_core::health::HealthState;
use noplayout_core::hostbus::HostBus;
use noplayout_core::hostbus::state::Command;
use noplayout_core::http::{self, ApiState};
use noplayout_core::time::TimeSource;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;
use tokio_tungstenite::tungstenite::Message;

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn open(port: u16, register: Value) -> Ws {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/ws/host/1"))
        .await
        .unwrap();
    ws.send(Message::Text(register.to_string().into()))
        .await
        .unwrap();
    ws
}

async fn next(ws: &mut Ws) -> Message {
    tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .expect("message within 5 s")
        .expect("stream open")
        .expect("no socket error")
}

async fn next_json(ws: &mut Ws) -> Value {
    loop {
        if let Message::Text(t) = next(ws).await {
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if v["type"] != "TimeSync" {
                return v;
            }
        }
    }
}

async fn close_code(ws: &mut Ws) -> u16 {
    match next(ws).await {
        Message::Close(Some(f)) => f.code.into(),
        other => panic!("expected a close frame, got {other:?}"),
    }
}

fn ctl(port: u16, req: Ctl) -> tokio::task::JoinHandle<Value> {
    tokio::task::spawn_blocking(move || {
        let body = client::post_ctl(port, "ui-token", &req, Duration::from_secs(20)).unwrap();
        serde_json::from_str(&body).unwrap()
    })
}

/// ADR 0124 §2: `/out/<ch>/preview` is the host runtime in role `preview` (a redirect to the
/// built page); an unknown channel is 404. The page then registers token-less as a mirror.
#[tokio::test(flavor = "multi_thread")]
async fn out_preview_route_serves_the_host_runtime_in_role_preview() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let bus = HostBus::start(&["1"], TimeSource::new(), None, None);
    let listener = http::bind(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(Notify::new());
    let state = Arc::new(ApiState {
        health: HealthState::new(),
        library: None,
        token: noplayout_core::token::LaunchToken::fixed(None),
        shutdown: stop.clone(),
        hostbus: Some(bus.clone()),
        host_dir: None,
        faults: None,
        monitor: None,
        outputs: None,
        ..ApiState::default()
    });
    let server = tokio::spawn(http::serve(listener, state, stop.clone()));
    let get = |path: &'static str| async move {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        s.write_all(
            format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.unwrap();
        String::from_utf8_lossy(&out).into_owned()
    };
    let ok = get("/out/1/preview").await;
    assert!(ok.starts_with("HTTP/1.1 307"), "{ok}");
    assert!(
        ok.to_ascii_lowercase()
            .contains("location: /host/renderer.html?channel=1&role=preview"),
        "{ok}"
    );
    assert!(get("/out/2/preview").await.starts_with("HTTP/1.1 404"));
    assert!(
        get("/out/1/program").await.starts_with("HTTP/1.1 404"),
        "M3's route"
    );
    // The page the redirect lands on registers as a mirror: no token, never authoritative.
    let mut page = open(
        port,
        json!({"type":"Register","channel":"1","role":"preview","hostVersion":"0.0.1"}),
    )
    .await;
    assert_eq!(next_json(&mut page).await["type"], "Snapshot");
    let view = bus.channel("1").unwrap().inspect().await.unwrap();
    assert_eq!(view.pages.len(), 1);
    assert_eq!(
        view.pages[0].role,
        noplayout_core::hostbus::wire::Role::Preview
    );
    assert_eq!(view.pages[0].inc, None);
    stop.notify_one();
    let _ = server.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dynamic_channels_remove_routes_and_stop_retained_handles_without_touching_others() {
    let bus = HostBus::start(&["1"], TimeSource::new(), None, None);
    let original = bus.channel("1").unwrap();
    original
        .command(Command::Load {
            layer: 1,
            graphic_url: "/g.ograf.json".into(),
            data: None,
            cued: false,
        })
        .await
        .unwrap();
    let clone = bus.clone();
    assert!(bus.add_channel("2"));
    assert!(!bus.add_channel("1"));
    let removed = clone.channel("2").unwrap();
    let listener = http::bind(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(Notify::new());
    let state = Arc::new(ApiState {
        health: HealthState::new(),
        library: None,
        token: noplayout_core::token::LaunchToken::fixed(None),
        shutdown: stop.clone(),
        hostbus: Some(clone),
        host_dir: None,
        faults: None,
        monitor: None,
        outputs: None,
        ..ApiState::default()
    });
    let server = tokio::spawn(http::serve(listener, state, stop.clone()));
    let (mut page, _) =
        tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/ws/host/2"))
            .await
            .unwrap();
    page.send(Message::Text(
        json!({"type":"Register","channel":"2","role":"web-fill","hostVersion":"0.0.1"})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    assert_eq!(next_json(&mut page).await["type"], "Snapshot");
    assert!(bus.remove_channel("2").await);
    assert!(!bus.remove_channel("2").await);
    assert!(bus.channel("2").is_none());
    assert!(removed.inspect().await.is_err());
    // An existing page closes, and a fresh connection is refused at the route.
    loop {
        match next(&mut page).await {
            Message::Close(_) => break,
            Message::Text(_) => {}
            other => panic!("{other:?}"),
        }
    }
    let r = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/ws/host/2")).await;
    assert!(matches!(r, Err(tokio_tungstenite::tungstenite::Error::Http(r)) if r.status() == 404));
    let view = original.inspect().await.unwrap();
    assert_eq!(view.instances.len(), 1);
    assert_eq!(view.last_seq, 1);
    assert!(bus.add_channel("2"));
    assert_eq!(
        bus.channel("2").unwrap().inspect().await.unwrap().last_seq,
        0
    );
    stop.notify_one();
    server.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn registration_snapshot_live_actions_and_ctl_results() {
    let bus = HostBus::start(&["1"], TimeSource::new(), None, None);
    let listener = http::bind(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(Notify::new());
    let state = Arc::new(ApiState {
        health: HealthState::new(),
        library: None,
        token: noplayout_core::token::LaunchToken::fixed(Some("ui-token".into())),
        shutdown: stop.clone(),
        hostbus: Some(bus.clone()),
        host_dir: None,
        faults: None,
        monitor: None,
        outputs: None,
        ..ApiState::default()
    });
    let server = tokio::spawn(http::serve(listener, state, stop.clone()));
    let ch = bus.channel("1").unwrap();
    let inc = ch.new_incarnation("launch-token".into()).await.unwrap();
    ch.promote(inc).await;

    let program = |token: &str| {
        json!({"type": "Register", "channel": "1", "role": "program", "hostVersion": "0.0.1",
               "inc": inc, "token": token})
    };
    // A token-less or wrong-token program registration is refused with 4403, never downgraded.
    let mut bad = open(port, program("nope")).await;
    assert_eq!(close_code(&mut bad).await, 4403);
    let mut bad = open(
        port,
        json!({"type": "Register", "channel": "1", "role": "program", "hostVersion": "0.0.1"}),
    )
    .await;
    assert_eq!(close_code(&mut bad).await, 4403);
    let mut bad = open(port, json!({"type": "Beat"})).await;
    assert_eq!(close_code(&mut bad).await, 4400);

    let mut page = open(port, program("launch-token")).await;
    let snap = next_json(&mut page).await;
    assert_eq!(
        (snap["type"].as_str(), snap["lastSeq"].as_u64()),
        (Some("Snapshot"), Some(0))
    );
    // The incarnation's program registration is single-use.
    let mut dup = open(port, program("launch-token")).await;
    assert_eq!(close_code(&mut dup).await, 4403);

    let load = ctl(
        port,
        Ctl::Command {
            channel: "1".into(),
            command: Command::Load {
                layer: 10,
                graphic_url: "/library/h/g.ograf.json".into(),
                data: Some(json!({"name": "A"})),
                cued: false,
            },
        },
    );
    let action = next_json(&mut page).await;
    assert_eq!(action["type"], "Action");
    assert_eq!(action["method"], "load");
    assert_eq!(action["seq"], 1);
    assert!(action["ts"]["utcUs"].is_i64() && action["ts"]["mono"]["us"].is_u64());
    assert_eq!(
        action["params"]["renderCharacteristics"]["resolution"]["height"],
        1080
    );
    let result = json!({"type": "Result", "seq": 1, "instanceId": action["instanceId"],
                        "generation": action["generation"], "statusCode": 200});
    page.send(Message::Text(result.to_string().into()))
        .await
        .unwrap();
    let reply = load.await.unwrap();
    assert_eq!(reply["dispatched"]["seq"], 1);
    assert_eq!(reply["result"]["statusCode"], 200);

    // A late-joining mirror gets the load in its snapshot, with its original ts, then live.
    let mut mirror = open(
        port,
        json!({"type": "Register", "channel": "1", "role": "web-fill", "hostVersion": "0.0.1"}),
    )
    .await;
    let snap = next_json(&mut mirror).await;
    assert_eq!(snap["layers"][0]["loadTs"], action["ts"]);
    assert_eq!(snap["layers"][0]["dataAtLoad"], json!({"name": "A"}));
    let upd = ctl(
        port,
        Ctl::Command {
            channel: "1".into(),
            command: Command::Update {
                target: noplayout_core::hostbus::state::Target::Layer(10),
                data: json!({"name": "B"}),
                skip_animation: false,
            },
        },
    );
    for ws in [&mut page, &mut mirror] {
        let a = next_json(ws).await;
        assert_eq!(
            (a["seq"].as_u64(), a["method"].as_str()),
            (Some(2), Some("updateAction"))
        );
    }
    let r = json!({"type": "Result", "seq": 2, "instanceId": action["instanceId"],
                   "generation": action["generation"], "statusCode": 200});
    page.send(Message::Text(r.to_string().into()))
        .await
        .unwrap();
    assert_eq!(upd.await.unwrap()["result"]["statusCode"], 200);

    // K3b (§2.13.3): an action every replica hung on is quarantined: flagged in every later
    // snapshot (the page skips it), named for the On-air strip, and never picked twice.
    let poison = ctl(
        port,
        Ctl::Command {
            channel: "1".into(),
            command: Command::Custom {
                target: noplayout_core::hostbus::state::Target::Layer(10),
                id: "showMessage".into(),
                payload: Some(json!({})),
                skip_animation: false,
            },
        },
    );
    for ws in [&mut page, &mut mirror] {
        assert_eq!(next_json(ws).await["seq"], 3);
    }
    let view = ctl(
        port,
        Ctl::Inspect {
            channel: "1".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(view["instances"][0]["firstUnanswered"], 3);
    let q = ch
        .quarantine(3)
        .await
        .expect("seq 3 is a journalled action");
    assert_eq!((q.seq, q.layer, q.action.as_str()), (3, 10, "showMessage"));
    assert_eq!(
        q.message,
        "‘showMessage’ froze this graphic and was skipped"
    );
    assert!(ch.quarantine(3).await.is_none(), "already quarantined");
    let mut late = open(
        port,
        json!({"type": "Register", "channel": "1", "role": "web-key", "hostVersion": "0.0.1"}),
    )
    .await;
    let snap = next_json(&mut late).await;
    let journal = snap["layers"][0]["journal"].as_array().unwrap();
    let flagged: Vec<_> = journal
        .iter()
        .map(|e| (e["seq"].as_u64().unwrap(), e["quarantined"] == true))
        .collect();
    assert_eq!(flagged, [(2, false), (3, true)]);
    let r = json!({"type": "Result", "seq": 3, "instanceId": action["instanceId"],
                   "generation": action["generation"], "statusCode": 200});
    page.send(Message::Text(r.to_string().into()))
        .await
        .unwrap();
    let _ = poison.await;

    let view = ctl(
        port,
        Ctl::Inspect {
            channel: "1".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(view["lastSeq"], 3);
    assert_eq!(view["instances"][0]["quarantined"], json!([3]));
    assert_eq!(view["activeInc"], inc);
    assert_eq!(view["instances"][0]["phase"], "loaded");
    assert_eq!(view["instances"][0]["data"], json!({"name": "B"}));
    assert_eq!(
        view["counters"]["refusedRegistrations"], 3,
        "4400 is refused before the actor"
    );

    // Faults need a supervisor; without one the route says so instead of pretending.
    let err = tokio::task::spawn_blocking(move || {
        client::post_ctl(
            port,
            "ui-token",
            &Ctl::KillRenderer {
                channel: "1".into(),
            },
            Duration::from_secs(5),
        )
    })
    .await
    .unwrap()
    .unwrap_err();
    assert!(err.to_string().contains("503"), "{err}");
    let err = tokio::task::spawn_blocking(move || {
        client::post_ctl(
            port,
            "wrong",
            &Ctl::Inspect {
                channel: "1".into(),
            },
            Duration::from_secs(5),
        )
    })
    .await
    .unwrap()
    .unwrap_err();
    assert!(err.to_string().contains("403"), "{err}");

    stop.notify_one();
    let _ = tokio::time::timeout(Duration::from_secs(5), server).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_before_the_program_page_registers_get_results() {
    let bus = HostBus::start(&["1"], TimeSource::new(), None, None);
    let listener = http::bind(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(Notify::new());
    let state = Arc::new(ApiState {
        health: HealthState::new(),
        library: None,
        token: noplayout_core::token::LaunchToken::fixed(Some("ui-token".into())),
        shutdown: stop.clone(),
        hostbus: Some(bus.clone()),
        host_dir: None,
        faults: None,
        monitor: None,
        outputs: None,
        ..ApiState::default()
    });
    let server = tokio::spawn(http::serve(listener, state, stop.clone()));
    let ch = bus.channel("1").unwrap();
    // The supervisor activates a renderer as it launches, before its page has loaded.
    let inc = ch.new_incarnation("launch-token".into()).await.unwrap();
    ch.promote(inc).await;
    let cmd = |command| {
        ctl(
            port,
            Ctl::Command {
                channel: "1".into(),
                command,
            },
        )
    };
    let load = cmd(Command::Load {
        layer: 10,
        graphic_url: "/library/h/g.ograf.json".into(),
        data: Some(json!({"name": "A"})),
        cued: false,
    });
    while ch.inspect().await.unwrap().last_seq < 1 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let play = cmd(Command::Play {
        target: noplayout_core::hostbus::state::Target::Layer(10),
        delta: None,
        goto: None,
        skip_animation: false,
    });
    while ch.inspect().await.unwrap().last_seq < 2 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let mut page = open(
        port,
        json!({"type": "Register", "channel": "1", "role": "program", "hostVersion": "0.0.1",
               "inc": inc, "token": "launch-token"}),
    )
    .await;
    let snap = next_json(&mut page).await;
    assert_eq!(
        (snap["type"].as_str(), snap["lastSeq"].as_u64()),
        (Some("Snapshot"), Some(0))
    );
    for (seq, method, step) in [(1, "load", None), (2, "playAction", Some(0))] {
        let a = next_json(&mut page).await;
        assert_eq!(
            (a["seq"].as_u64(), a["method"].as_str()),
            (Some(seq), Some(method))
        );
        let mut r = json!({"type": "Result", "seq": seq, "instanceId": a["instanceId"],
                           "generation": a["generation"], "statusCode": 200});
        if let Some(s) = step {
            r["currentStep"] = json!(s);
        }
        page.send(Message::Text(r.to_string().into()))
            .await
            .unwrap();
    }
    assert_eq!(load.await.unwrap()["result"]["statusCode"], 200);
    let played = play.await.unwrap();
    assert_eq!(played["result"]["statusCode"], 200);
    assert_eq!(played["result"]["currentStep"], 0);
    // The engine's mirror of the page matches what the page reported.
    let view = ch.inspect().await.unwrap();
    let i = &view.instances[0];
    assert_eq!(
        (i.phase, i.current_step, i.pending),
        (noplayout_core::hostbus::state::Phase::Loaded, Some(0), 0)
    );
    // A late mirror sees the same channel.
    let mut mirror = open(
        port,
        json!({"type": "Register", "channel": "1", "role": "web-fill", "hostVersion": "0.0.1"}),
    )
    .await;
    let snap = next_json(&mut mirror).await;
    assert_eq!(snap["lastSeq"], 2);
    assert_eq!(snap["layers"][0]["journal"][0]["method"], "playAction");

    stop.notify_one();
    let _ = tokio::time::timeout(Duration::from_secs(5), server).await;
}
