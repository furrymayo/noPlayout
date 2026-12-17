//! Editor session tests (ADR 0156 §11): the wire contract against the shared fixture, the
//! registration rules, and command/action correlation with a fake editor page.
use super::wire::*;
use super::*;
use crate::hostbus::wire::{Register, Role};
use serde_json::json;

#[test]
fn beat_diagnostics_are_bounded_read_only_and_fenced_by_connection() {
    let bus = SessionBus::default();
    bus.open("lease", 1, "t".into());
    let page = bus
        .attach("lease", true, &register("lease", Some(1), Some("t")))
        .unwrap();
    let beat = |n, lag_ms| {
        EditorUp::Host(HostUp::Beat {
            n,
            raf_count: n * 2,
            lag_ms,
            last_applied_seq: n,
            accepted_seq: None,
            outstanding: None,
        })
    };
    assert!(bus.diagnostics("lease").unwrap().last_beat.is_none());
    page.send(beat(1, 250.0));
    page.send(beat(2, 3.0));
    let info = bus.diagnostics("lease").unwrap();
    let last = info.last_beat.as_ref().unwrap();
    assert_eq!((last.n, last.raf_count, last.last_applied_seq), (2, 4, 2));
    assert_eq!(last.lag_ms, 3.0);
    assert_eq!(info.peak_lag_ms, 250.0);
    assert_eq!(last.received_at.mono.run, bus.time.run());
    page.send(beat(1, 900.0)); // Older progress must not overwrite this page's latest beat.
    page.send(beat(3, f64::NAN));
    assert_eq!(bus.diagnostics("lease").unwrap(), info);
    assert_eq!(bus.lock().get("lease").unwrap().seq, 0);
    assert_eq!(bus.diagnostics("lease").unwrap().last_beat.unwrap().n, 2);
    let old_conn = page.conn;
    page.disconnect();
    let _new_page = bus
        .attach("lease", true, &register("lease", Some(1), Some("t")))
        .unwrap();
    bus.on_up("lease", old_conn, beat(100, 500.0));
    assert_eq!(
        bus.diagnostics("lease"),
        Some(SessionDiagnostics::default())
    );
    bus.close("lease");
    assert!(bus.diagnostics("lease").is_none());
}

#[tokio::test(start_paused = true)]
async fn private_sync_skips_missed_periods_instead_of_bursting() {
    let mut sync = private_sync_interval();
    tokio::time::advance(Duration::from_secs(4)).await;
    assert!(
        tokio::time::timeout(Duration::ZERO, sync.tick())
            .await
            .is_err()
    );
    tokio::time::advance(Duration::from_secs(1)).await;
    sync.tick().await;
    tokio::time::advance(Duration::from_secs(100)).await;
    sync.tick().await;
    assert!(
        tokio::time::timeout(Duration::ZERO, sync.tick())
            .await
            .is_err()
    );
}

const FIXTURE: &str =
    include_str!("../../../../../fixtures/designed/contracts/editor-session/messages.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

/// `250` and `250.0` are the same JSON number to the page (`JSON.parse`); serde_json keeps the
/// distinction, so integral floats are folded before comparing, and so are `null` members
/// (`Register.lastSeq: None` serialises as `null`; the TS omits it).
fn canonical(v: &Value) -> Value {
    match v {
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 9e15 => json!(f as i64),
            _ => v.clone(),
        },
        Value::Array(a) => Value::Array(a.iter().map(canonical).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k.clone(), canonical(v)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

fn same(a: &Value, b: &Value) {
    assert_eq!(canonical(a), canonical(b), "{b}");
}

/// Every frame in the shared fixture decodes into the Rust mirror and re-encodes to the very
/// same JSON (the TS side runs the same file through `parseEditorMessage` / `EditorPage`).
#[test]
fn shared_fixture_round_trips_through_the_rust_mirror() {
    let f = fixture();
    let downs = f["down"].as_array().unwrap();
    assert_eq!(downs.len(), 10);
    let mut commands = 0;
    for v in downs {
        let down: EditorDown = serde_json::from_value(v.clone()).unwrap();
        same(&serde_json::to_value(&down).unwrap(), v);
        if let EditorDown::Command(c) = &down {
            commands += 1;
            match &c.command.kind {
                CommandKind::SetPresentation {
                    draft_hash,
                    hidden_element_ids,
                    ..
                } => {
                    assert_eq!(draft_hash.len(), 64);
                    assert_eq!(hidden_element_ids, &["title", "logo"]);
                }
                CommandKind::Seek { time_ms, .. } => assert_eq!(*time_ms, 250.0),
                _ => {}
            }
        }
    }
    assert_eq!(commands, 7, "one of each command kind");
    for v in f["results"]
        .as_array()
        .unwrap()
        .iter()
        .chain(f["up"].as_array().unwrap())
    {
        let up: EditorUp = serde_json::from_value(v.clone()).unwrap();
        same(&serde_json::to_value(&up).unwrap(), v);
    }
    // Each command in `down` has its no-instance result in `results`, by request id.
    let ids: Vec<&str> = downs
        .iter()
        .filter_map(|d| d["command"]["requestId"].as_str())
        .collect();
    let results: Vec<&str> = f["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["requestId"].as_str().unwrap())
        .collect();
    assert_eq!(ids, results);
    let resume: EditorDown = serde_json::from_value(downs.last().unwrap().clone()).unwrap();
    assert!(
        matches!(resume, EditorDown::Command(c) if c.command.kind == CommandKind::Resume && c.command.request_id == "r-resume")
    );
    let resumed: EditorUp =
        serde_json::from_value(f["up"].as_array().unwrap().last().unwrap().clone()).unwrap();
    assert!(
        matches!(resumed, EditorUp::CommandResult(r) if r.request_id == "r-resume" && r.instance_id == "i-1" && r.generation == 1 && r.status_code == 200 && r.painted && r.observation.as_ref().is_some_and(|o| o.segment_id.as_deref() == Some("in") && o.time_ms == 250.0 && !o.paused && !o.looping))
    );
    // The discriminators land where the TS reads them.
    let obs: EditorUp = serde_json::from_value(f["up"][3].clone()).unwrap();
    match obs {
        EditorUp::Observation(o) => {
            assert_eq!(o.observation.segment_id.as_deref(), Some("loop"));
            assert!(o.observation.looping && !o.observation.paused);
        }
        other => panic!("{other:?}"),
    }
    let reg: EditorUp = serde_json::from_value(f["up"][0].clone()).unwrap();
    assert!(matches!(reg, EditorUp::Host(HostUp::Register(r)) if r.role == Role::Editor));
}

fn register(session: &str, inc: Option<u64>, token: Option<&str>) -> Register {
    Register {
        channel: session.into(),
        role: Role::Editor,
        host_version: "0.0.1".into(),
        last_seq: None,
        inc,
        token: token.map(str::to_owned),
    }
}

/// Registration is checked exactly as the program page's: session name, role, loopback,
/// incarnation and token, one page at a time; the refusals carry the host-protocol codes.
#[tokio::test]
async fn registration_rules_match_the_program_page() {
    let bus = SessionBus::default();
    let reg = register("lease-1", Some(7), Some("t0k3n"));
    assert_eq!(
        bus.attach("lease-1", true, &reg).err().unwrap().0,
        close::NO_CHANNEL,
        "no session yet"
    );
    bus.open("lease-1", 7, "t0k3n".into());
    let cases: Vec<(Register, bool, u16)> = vec![
        (
            register("other", Some(7), Some("t0k3n")),
            true,
            close::BAD_REGISTER,
        ),
        (
            Register {
                role: Role::Program,
                ..reg.clone()
            },
            true,
            close::BAD_REGISTER,
        ),
        (reg.clone(), false, close::FORBIDDEN),
        (register("lease-1", None, None), true, close::FORBIDDEN),
        (
            register("lease-1", Some(6), Some("t0k3n")),
            true,
            close::SUPERSEDED,
        ),
        (
            register("lease-1", Some(8), Some("t0k3n")),
            true,
            close::FORBIDDEN,
        ),
        (
            register("lease-1", Some(7), Some("T0K3N")),
            true,
            close::FORBIDDEN,
        ),
    ];
    for (r, loopback, code) in cases {
        assert_eq!(
            bus.attach("lease-1", loopback, &r).err().unwrap().0,
            code,
            "{r:?}"
        );
    }
    let mut page = bus.attach("lease-1", true, &reg).unwrap();
    assert_eq!(
        bus.attach("lease-1", true, &reg).err().unwrap().0,
        close::FORBIDDEN,
        "one page per session"
    );
    let info = bus.info("lease-1").unwrap();
    assert!(info.page_connected);
    assert_eq!(info.refused_registrations, 8);
    // The accepted page starts from an empty Snapshot at the session's seq.
    match page.next().await.unwrap() {
        EditorDown::Host(HostDown::Snapshot(s)) => {
            assert_eq!(s.last_seq, 0);
            assert!(s.layers.is_empty());
        }
        other => panic!("{other:?}"),
    }
    // Closing the session closes the page and forgets the session.
    bus.close("lease-1");
    assert_eq!(page.next().await.err(), Some(SESSION_ENDED));
    assert!(!bus.exists("lease-1"));
    assert_eq!(
        bus.attach("lease-1", true, &reg).err().unwrap().0,
        close::NO_CHANNEL
    );
}

fn seek(request_id: &str) -> EditorCommand {
    EditorCommand {
        instance_id: "i-1".into(),
        generation: 1,
        request_id: request_id.into(),
        kind: CommandKind::Seek {
            segment_id: "in".into(),
            time_ms: 250.0,
        },
    }
}

fn result(request_id: &str, status_code: u16) -> EditorCommandResult {
    EditorCommandResult {
        request_id: request_id.into(),
        instance_id: "i-1".into(),
        generation: 1,
        status_code,
        status_message: None,
        painted: status_code == 200,
        observation: None,
    }
}

/// Commands and actions are correlated by request id / seq, out of order; a page that goes
/// away fails what it owed; a session without a page refuses at once.
#[tokio::test]
async fn commands_and_actions_are_correlated_with_the_page() {
    let bus = SessionBus::default();
    bus.open("lease-1", 1, "t".into());
    assert_eq!(
        bus.command("lease-1", seek("r-0")).await.err(),
        Some(SessionError::NoPage)
    );
    assert_eq!(
        bus.command("nope", seek("r-0")).await.err(),
        Some(SessionError::NoSession)
    );
    let reg = register("lease-1", Some(1), Some("t"));
    let mut page = bus.attach("lease-1", true, &reg).unwrap();
    page.next().await.unwrap(); // Snapshot

    let (b1, b2) = (bus.clone(), bus.clone());
    let c1 = tokio::spawn(async move { b1.command("lease-1", seek("r-1")).await });
    let c2 = tokio::spawn(async move { b2.command("lease-1", seek("r-2")).await });
    let mut seen = Vec::new();
    for _ in 0..2 {
        match page.next().await.unwrap() {
            EditorDown::Command(c) => seen.push(c.command.request_id),
            other => panic!("{other:?}"),
        }
    }
    seen.sort();
    assert_eq!(seen, ["r-1", "r-2"]);
    // Answer the second first; a result for an unknown request id is dropped quietly.
    page.send(EditorUp::CommandResult(result("r-9", 200)));
    page.send(EditorUp::CommandResult(result("r-2", 422)));
    page.send(EditorUp::CommandResult(result("r-1", 200)));
    assert_eq!(c1.await.unwrap().unwrap().status_code, 200);
    assert_eq!(c2.await.unwrap().unwrap().status_code, 422);

    // A host Action (load) gets seq 1 and is answered by the page's Result with that seq.
    let b3 = bus.clone();
    let load = tokio::spawn(async move {
        b3.action(
            "lease-1",
            "i-1",
            1,
            Method::Load,
            json!({"graphicUrl": "u", "layer": 1, "data": {}}),
        )
        .await
    });
    let seq = match page.next().await.unwrap() {
        EditorDown::Host(HostDown::Action(a)) => {
            assert_eq!(a.method, Method::Load);
            assert_eq!(a.instance_id, "i-1");
            a.seq
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(seq, 1);
    page.send(EditorUp::Host(HostUp::Result(PageResult {
        seq,
        instance_id: "i-1".into(),
        generation: 1,
        status_code: 200,
        status_message: None,
        current_step: None,
        payload: None,
        replay: false,
    })));
    assert!(load.await.unwrap().unwrap().ok());

    // Observations fan out to listeners; page errors are kept for Health.
    let mut obs = bus.observations("lease-1").unwrap();
    page.send(EditorUp::Observation(ObservationEnvelope {
        instance_id: "i-1".into(),
        generation: 1,
        observation: EditorObservation {
            segment_id: Some("in".into()),
            time_ms: 10.0,
            paused: true,
            looping: false,
        },
    }));
    assert_eq!(obs.recv().await.unwrap().observation.time_ms, 10.0);
    page.send(EditorUp::Host(HostUp::PageError {
        text: "Editor page error".into(),
    }));
    assert_eq!(
        bus.info("lease-1").unwrap().page_errors,
        ["Editor page error"]
    );

    // The page going away fails an outstanding command and leaves the session for a new page.
    let b4 = bus.clone();
    let c3 = tokio::spawn(async move { b4.command("lease-1", seek("r-3")).await });
    page.next().await.unwrap();
    page.disconnect();
    assert_eq!(c3.await.unwrap().err(), Some(SessionError::PageGone));
    assert!(bus.exists("lease-1"));
    assert!(!bus.info("lease-1").unwrap().page_connected);
    let again = bus.attach("lease-1", true, &reg);
    assert!(
        again.is_ok(),
        "a new page may register after the old one left"
    );
}

/// A page that never answers: the command times out and is forgotten, the page stays.
#[tokio::test(start_paused = true)]
async fn an_unanswered_command_times_out() {
    let bus = SessionBus::default();
    bus.open("lease-1", 1, "t".into());
    let mut page = bus
        .attach("lease-1", true, &register("lease-1", Some(1), Some("t")))
        .unwrap();
    page.next().await.unwrap();
    let b = bus.clone();
    let c = tokio::spawn(async move { b.command("lease-1", seek("r-slow")).await });
    page.next().await.unwrap();
    tokio::time::advance(COMMAND_TIMEOUT + Duration::from_millis(1)).await;
    assert_eq!(c.await.unwrap().err(), Some(SessionError::Timeout));
    assert!(bus.info("lease-1").unwrap().page_connected);
    assert!(
        bus.lock()
            .get("lease-1")
            .unwrap()
            .pending_commands
            .is_empty()
    );
}
