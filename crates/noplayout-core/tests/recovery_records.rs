//! Deterministic engine fidelity/eligibility, not a renderer or paint-level test.
use noplayout_core::{
    hostbus::{state::*, wire::*},
    recovery::*,
    time::{Mono, TimeSource, Ts},
};
use serde_json::{Value, json};
fn state() -> ChannelState {
    ChannelState::new("1", TimeSource::with_run("run".into()))
}
fn reg(role: Role, inc: Option<u64>) -> Register {
    Register {
        channel: "1".into(),
        role,
        host_version: "test".into(),
        last_seq: None,
        inc,
        token: inc.map(|_| "t".into()),
    }
}
fn program(s: &mut ChannelState, conn: u64) -> u64 {
    let inc = s.new_incarnation("t".into());
    s.register(conn, true, &reg(Role::Program, Some(inc)))
        .unwrap();
    inc
}
fn declaration(v: Value) -> ResolvedDeclaration {
    ResolvedDeclaration {
        declaration: Declaration::parse(v).unwrap(),
        source: DeclarationSource::Sidecar,
        graphic_name: "Scorebug".into(),
    }
}
fn scorebug() -> ResolvedDeclaration {
    let d = sidecar(include_bytes!(
        "../../../fixtures/basketball-ograf-package/noplayout.recovery.json"
    ))
    .unwrap();
    ResolvedDeclaration {
        declaration: d["bball-scorebug"].clone(),
        source: DeclarationSource::Sidecar,
        graphic_name: "Scorebug".into(),
    }
}
fn load(s: &mut ChannelState, d: ResolvedDeclaration, data: Value) -> Dispatched {
    s.dispatch_with_recovery(
        Command::Load {
            layer: 10,
            graphic_url: "/unknown".into(),
            data: Some(data),
            cued: false,
        },
        d,
    )
    .unwrap()
    .0
}
fn custom(s: &mut ChannelState, id: &str, payload: Value) -> Dispatched {
    s.dispatch(Command::Custom {
        target: Target::Layer(10),
        id: id.into(),
        payload: Some(payload),
        skip_animation: false,
    })
    .unwrap()
    .0
}
fn copy(s: &ChannelState, conn: u64) -> CopyRecord {
    s.pages()
        .into_iter()
        .find(|p| p.conn_id == conn)
        .unwrap()
        .recovery[0]
        .clone()
}
fn beat(s: &mut ChannelState, conn: u64) {
    s.page(conn, HostUp::Synced { seq: s.last_seq() });
    s.page(
        conn,
        HostUp::Beat {
            n: 1,
            raf_count: 0,
            lag_ms: 0.,
            last_applied_seq: s.last_seq(),
        },
    );
}
fn timestamp(us: u64) -> Ts {
    Ts {
        utc_us: -(us as i64),
        mono: Mono {
            run: "run".into(),
            us,
        },
        slot: None,
    }
}

#[test]
fn live_active_and_standby_stay_live_replacement_and_web_copies_are_replayed_retake_resets() {
    let mut s = state();
    let active = program(&mut s, 1);
    s.promote(active);
    program(&mut s, 2);
    s.register(3, false, &reg(Role::WebFill, None)).unwrap();
    let first = load(&mut s, scorebug(), json!({"clockRunning":false}));
    custom(&mut s, "startClock", json!({}));
    for conn in [1, 2, 3] {
        assert_eq!(copy(&s, conn).fidelity, Fidelity::Live);
        assert!(copy(&s, conn).timers.is_empty());
    }
    program(&mut s, 4);
    s.register(5, false, &reg(Role::WebProgram, None)).unwrap();
    for conn in [4, 5] {
        let c = copy(&s, conn);
        assert_eq!(c.fidelity, Fidelity::Replayed);
        assert_eq!(c.timers.len(), 1);
        assert_eq!(c.timers[0].timer_id, "clock");
        assert_eq!(
            c.timers[0].behind_us,
            Some(
                c.rebuilt_at
                    .unwrap()
                    .mono
                    .us
                    .saturating_sub(c.timers[0].exposed_at.mono.us)
            )
        );
    }
    let before = copy(&s, 4);
    custom(&mut s, "stopClock", json!({}));
    custom(&mut s, "startClock", json!({}));
    assert_eq!(before, copy(&s, 4), "no healing or growth");
    let next = load(&mut s, scorebug(), json!({"clockRunning":true}));
    assert_ne!(first.generation, next.generation);
    for conn in [1, 2, 3, 4, 5] {
        let c = copy(&s, conn);
        assert_eq!(c.fidelity, Fidelity::Live);
        assert!(c.timers.is_empty());
        assert_eq!(c.instance_id, next.instance_id);
        assert_eq!(
            s.pages()
                .iter()
                .find(|p| p.conn_id == conn)
                .unwrap()
                .recovery
                .len(),
            1
        );
    }
    s.dispatch(Command::Dispose {
        target: Target::Layer(10),
    })
    .unwrap();
    assert!(s.pages().iter().all(|p| p.recovery.is_empty()));
}
#[test]
fn clock_bound_is_fixed_monotonic_saturating_and_timer_has_no_bound() {
    let d = scorebug();
    let timers = d.declaration.timers();
    let mut c = CopyRecord::new(
        "i".into(),
        1,
        &d,
        Fidelity::Replayed,
        Some(timestamp(482_000_000)),
    );
    c.expose(&timers[0], &timestamp(0));
    c.expose(&timers[1], &timestamp(2_000_000));
    assert_eq!(c.timers[0].behind_us, Some(482_000_000));
    assert_eq!(
        c.timers[0].indicator,
        "Scorebug clock may be up to 8 min 2 s behind"
    );
    assert_eq!(c.timers[1].behind_us, None);
    assert_eq!(c.timers[1].replay_age_us, Some(480_000_000));
    assert_eq!(c.timers[1].indicator, "Scorebug timed message may differ");
    let mut later = CopyRecord::new("i".into(), 1, &d, Fidelity::Replayed, Some(timestamp(1)));
    later.expose(&timers[0], &timestamp(10));
    assert_eq!(later.timers[0].behind_us, Some(0));
    let mut other = timestamp(0);
    other.mono.run = "other".into();
    let mut across = CopyRecord::new("i".into(), 1, &d, Fidelity::Replayed, Some(timestamp(10)));
    across.expose(&timers[0], &other);
    assert_eq!(across.timers[0].behind_us, None);
}
#[test]
fn payload_threshold_and_data_truthiness_only_expose_matching_timers() {
    for (payload, exposed) in [
        (json!({"autoHideSeconds":0}), false),
        (json!({"autoHideSeconds":-1}), false),
        (json!({"autoHideSeconds":1}), true),
        (json!({}), true),
        (json!({"autoHideSeconds":"0"}), true),
        (json!({"autoHideSeconds":null}), true),
    ] {
        let mut s = state();
        load(
            &mut s,
            scorebug(),
            json!({"clockRunning":false,"gameClock":"10:00"}),
        );
        custom(&mut s, "showMessage", payload);
        program(&mut s, 1);
        let c = copy(&s, 1);
        assert_eq!(c.timers.len(), usize::from(exposed));
        assert!(
            c.timers
                .iter()
                .all(|f| f.timer_id == "message" && f.behind_us.is_none())
        );
    }
    for (value, exposed) in [
        (json!(false), false),
        (json!(null), false),
        (json!(0), false),
        (json!(""), false),
        (json!(true), true),
        (json!(1), true),
        (json!("false"), true),
        (json!([]), true),
        (json!({}), true),
    ] {
        for at_load in [true, false] {
            let mut s = state();
            load(
                &mut s,
                scorebug(),
                if at_load {
                    json!({"clockRunning":value})
                } else {
                    json!({"clockRunning":false})
                },
            );
            if !at_load {
                s.dispatch(Command::Update {
                    target: Target::Layer(10),
                    data: json!({"clockRunning":value}),
                    skip_animation: false,
                })
                .unwrap();
            }
            program(&mut s, 1);
            assert_eq!(
                copy(&s, 1).timers.len(),
                usize::from(exposed),
                "{value} at_load={at_load}"
            );
        }
    }
}
#[test]
fn a_timer_started_live_after_rebuild_is_not_exposed() {
    let mut s = state();
    load(&mut s, scorebug(), json!({"clockRunning":false}));
    program(&mut s, 1);
    assert!(copy(&s, 1).timers.is_empty());
    custom(&mut s, "startClock", json!({}));
    custom(&mut s, "showMessage", json!({"autoHideSeconds": 5}));
    let c = copy(&s, 1);
    assert_eq!(c.fidelity, Fidelity::Replayed);
    assert!(
        c.timers.is_empty(),
        "a live start runs in real time in this copy"
    );
}
#[test]
fn ticker_dwell_and_undeclared_self_vs_time_none() {
    let d = sidecar(include_bytes!(
        "../../../fixtures/basketball-ograf-package/noplayout.recovery.json"
    ))
    .unwrap();
    let mut s = state();
    load(
        &mut s,
        ResolvedDeclaration {
            declaration: d["bball-ticker"].clone(),
            source: DeclarationSource::Sidecar,
            graphic_name: "Ticker".into(),
        },
        json!({}),
    );
    s.dispatch(Command::Play {
        target: Target::Layer(10),
        delta: None,
        goto: None,
        skip_animation: false,
    })
    .unwrap();
    program(&mut s, 1);
    let c = copy(&s, 1);
    assert_eq!(c.timers[0].timer_id, "dwell");
    assert_eq!(c.timers[0].behind_us, None);
    for (d, expected) in [
        (ResolvedDeclaration::default(), 1),
        (declaration(json!({"time":"none"})), 0),
    ] {
        let mut s = state();
        load(&mut s, d, json!({}));
        program(&mut s, 1);
        let c = copy(&s, 1);
        assert_eq!(c.timers.len(), expected);
        if expected == 1 {
            assert_eq!(c.timers[0].timer_id, "self");
        }
    }
}
#[test]
fn checkpoint_and_timed_fidelity_only_follow_engine_fed_paths_never_page_claims() {
    for declared in [false, true] {
        let mut s = state();
        let a = program(&mut s, 1);
        s.promote(a);
        let d = load(
            &mut s,
            if declared {
                declaration(json!({"recovery":"checkpoint"}))
            } else {
                Default::default()
            },
            json!({}),
        );
        // A forged payload cannot replace the declaration or change this existing live copy.
        s.page(1,HostUp::Result(PageResult {seq:d.seq,instance_id:d.instance_id.clone(),generation:d.generation,status_code:200,status_message:None,current_step:None,payload:Some(json!({"v_noplayout":{"time":"none","recovery":"checkpoint"},"fidelity":"checkpointed"})),replay:false}));
        program(&mut s, 2);
        assert_eq!(
            copy(&s, 2).fidelity,
            if declared {
                Fidelity::ReplayedTimed
            } else {
                Fidelity::Replayed
            }
        );
        s.page(
            1,
            HostUp::CheckpointResult {
                instance_id: d.instance_id,
                generation: d.generation,
                frontier_seq: d.seq,
                cut_ts: s.now(),
                state: json!({}),
            },
        );
        program(&mut s, 3);
        assert_eq!(
            copy(&s, 3).fidelity,
            if declared {
                Fidelity::Checkpointed
            } else {
                Fidelity::Replayed
            }
        );
        assert_eq!(
            copy(&s, 2).fidelity,
            if declared {
                Fidelity::ReplayedTimed
            } else {
                Fidelity::Replayed
            },
            "capturing a checkpoint does not restore any existing page"
        );
    }
}
#[test]
fn eligibility_requires_current_sequence_sync_fresh_beat_control_health_and_no_divergence() {
    use StandbyEligibility::*;
    let mut s = state();
    load(&mut s, scorebug(), json!({"clockRunning":false}));
    program(&mut s, 1);
    let seq = s.last_seq();
    let instances = s.instances();
    assert_eq!(eligibility(None, seq, true, &instances), NotReady);
    let page = s.pages()[0].clone();
    assert_eq!(eligibility(Some(&page), seq, true, &instances), NotReady);
    beat(&mut s, 1);
    let page = s.pages()[0].clone();
    assert_eq!(eligibility(Some(&page), seq, true, &instances), Exact);
    for fault in 0..6 {
        let mut p = page.clone();
        let mut control = true;
        match fault {
            0 => p.synced_seq = None,
            1 => p.last_beat = None,
            2 => p.beat_age_ms = 500,
            3 => p.diverged = true,
            4 => control = false,
            _ => p.recovery.clear(),
        };
        assert_eq!(eligibility(Some(&p), seq, control, &instances), NotReady);
    }
    custom(&mut s, "hideMessage", json!({}));
    let seq = s.last_seq();
    let page = s.pages()[0].clone();
    assert_eq!(
        eligibility(Some(&page), seq, true, &instances),
        NotReady,
        "old Synced and old Beat cannot prove catchup"
    );
    s.page(
        1,
        HostUp::Beat {
            n: 2,
            raf_count: 0,
            lag_ms: 0.,
            last_applied_seq: seq,
        },
    );
    let page = s.pages()[0].clone();
    assert_eq!(
        eligibility(Some(&page), seq, true, &instances),
        Exact,
        "a live action after the rebuild exposes nothing"
    );
    // A timed message shown before the rebuild is replayed into the new page: exposed.
    let mut s = state();
    load(&mut s, scorebug(), json!({"clockRunning":false}));
    custom(&mut s, "showMessage", json!({"autoHideSeconds":2}));
    program(&mut s, 1);
    beat(&mut s, 1);
    let seq = s.last_seq();
    let instances = s.instances();
    let page = s.pages()[0].clone();
    assert_eq!(
        eligibility(Some(&page), seq, true, &instances),
        ReadyInexact
    );
    assert!(ReadyInexact.promotable() && Exact.promotable() && !NotReady.promotable());
    assert_eq!(
        standby_indicator(ReadyInexact, Some(&page), &instances),
        "Standby: ready — not exact for Scorebug timed message"
    );
}
