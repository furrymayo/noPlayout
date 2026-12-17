//! §2.14 / §2.13.2 / §4.3 cases on the pure channel state.

use super::onair;
use super::state::*;
use super::wire::*;
use crate::time::TimeSource;
use serde_json::json;

fn ch() -> ChannelState {
    ChannelState::new("1", TimeSource::with_run("run-a".into()))
}

fn reg(role: Role, inc: Option<u64>, token: Option<&str>) -> Register {
    Register {
        channel: "1".into(),
        role,
        host_version: "0.0.1".into(),
        last_seq: None,
        inc,
        token: token.map(Into::into),
    }
}

fn load(s: &mut ChannelState, layer: u32) -> Dispatched {
    s.dispatch(Command::Load {
        layer,
        graphic_url: "/library/x/g.ograf.json".into(),
        data: Some(json!({"name": "A"})),
        cued: false,
    })
    .unwrap()
    .0
}

fn result(d: &Dispatched, seq: u64, step: Option<u64>) -> HostUp {
    HostUp::Result(PageResult {
        seq,
        instance_id: d.instance_id.clone(),
        generation: d.generation,
        status_code: 200,
        status_message: None,
        current_step: step,
        payload: None,
        replay: false,
    })
}

fn replayed(d: &Dispatched, seq: u64, status_code: u16) -> HostUp {
    let HostUp::Result(mut r) = result(d, seq, None) else {
        unreachable!()
    };
    r.status_code = status_code;
    r.replay = true;
    HostUp::Result(r)
}

fn play(s: &mut ChannelState, layer: u32) -> u64 {
    s.dispatch(Command::Play {
        target: Target::Layer(layer),
        delta: None,
        goto: None,
        skip_animation: false,
    })
    .unwrap()
    .0
    .seq
}

/// An active renderer with its program page registered as `conn`.
fn active(s: &mut ChannelState, conn: ConnId) -> u64 {
    let inc = s.new_incarnation("tok".into());
    s.register(conn, true, &reg(Role::Program, Some(inc), Some("tok")))
        .unwrap();
    s.promote(inc);
    inc
}

#[test]
fn every_action_carries_ts_non_decreasing_in_seq_order_and_fans_out() {
    let mut s = ch();
    s.register(7, false, &reg(Role::WebFill, None, None))
        .unwrap();
    let d = load(&mut s, 10);
    let mut last = None;
    for _ in 0..50 {
        let (_, out) = s
            .dispatch(Command::Update {
                target: Target::Layer(10),
                data: json!({"n": 1}),
                skip_animation: false,
            })
            .unwrap();
        let HostDown::Action(a) = &out.sends[0].1 else {
            panic!()
        };
        assert_eq!(out.sends[0].0, 7);
        assert_eq!(a.instance_id, d.instance_id);
        if let Some((seq, utc, mono)) = last {
            assert!(a.seq == seq + 1 && a.ts.utc_us >= utc && a.ts.mono.us >= mono);
        }
        last = Some((a.seq, a.ts.utc_us, a.ts.mono.us));
    }
    assert_eq!(s.journal(&d.instance_id).unwrap().len(), 50);
}

/// D-050 / ADR 0111 amendment: a page's `renderCharacteristics` are the channel's format at
/// both sizes and all four rates. Before the fix every load said 1920×1080 at 59.94, so the
/// host sized each graphic's slot 1920×1080 in the top-left quarter of a 3840×2160 page (the
/// 12-05 UHD rows: the frame oracle drawn at half scale, every frame unreadable).
#[test]
fn load_render_characteristics_follow_the_channel_format() {
    use noplayout_proto::Format;
    for (width, height) in [(1920, 1080), (3840, 2160)] {
        for (rate_num, rate_den) in [(60000, 1001), (50, 1), (30000, 1001), (25, 1)] {
            let f = Format {
                width,
                height,
                rate_num,
                rate_den,
            };
            let mut s = ChannelState::with_format("1", TimeSource::with_run("run-a".into()), &f);
            s.register(7, false, &reg(Role::WebFill, None, None))
                .unwrap();
            let (_, out) = s
                .dispatch(Command::Load {
                    layer: 10,
                    graphic_url: "/library/x/g.ograf.json".into(),
                    data: None,
                    cued: false,
                })
                .unwrap();
            let HostDown::Action(a) = &out.sends[0].1 else {
                panic!()
            };
            assert_eq!(
                a.params["renderCharacteristics"],
                json!({"resolution": {"width": width, "height": height},
                       "frameRate": f64::from(rate_num) / f64::from(rate_den)}),
                "{width}x{height} at {rate_num}/{rate_den}"
            );
        }
    }
    // No format (tests, the M1 constructors): 1080p59.94, byte-identical to before the fix.
    assert_eq!(
        default_render_characteristics(),
        json!({"resolution": {"width": 1920, "height": 1080}, "frameRate": 60000.0 / 1001.0})
    );
    assert_eq!(
        render_characteristics(&Format::HD1080P5994),
        default_render_characteristics()
    );
}

#[tokio::test]
async fn bus_constructors_and_dynamic_channels_keep_distinct_formats() {
    use super::HostBus;
    use noplayout_proto::Format;
    let hd = Format::HD1080P5994;
    let uhd = Format {
        rate_num: 25,
        rate_den: 1,
        ..Format::UHD2160P5994
    };
    let bus = HostBus::start_with_format(&["1"], TimeSource::new(), None, None, None, uhd);
    assert!(bus.add_channel("2"));
    assert!(bus.add_channel_with_format("3", uhd));
    assert!(!bus.add_channel_with_format("1", hd));
    for (id, format) in [("1", uhd), ("2", hd), ("3", uhd)] {
        bus.channel(id)
            .unwrap()
            .command(Command::Load {
                layer: 10,
                graphic_url: "/library/x/g.ograf.json".into(),
                data: None,
                cued: false,
            })
            .await
            .unwrap();
        let mut register = reg(Role::WebFill, None, None);
        register.channel = id.into();
        let mut page = bus.attach_page(id, false, register).await.unwrap();
        let HostDown::Snapshot(snapshot) = page.recv().await.unwrap().unwrap() else {
            panic!("first message must be a snapshot");
        };
        assert_eq!(
            snapshot.layers[0].render_characteristics,
            render_characteristics(&format)
        );
        page.gone().await;
    }
    for id in ["1", "2", "3"] {
        assert!(bus.remove_channel(id).await);
    }
}

/// ADR 0141: both program and cue loads are rebuilt for the page's current format;
/// action history, origin, identity and load timestamps survive a restart and rollback.
#[test]
fn format_change_and_rollback_replay_current_characteristics_without_losing_history() {
    use noplayout_proto::Format;
    let old = Format {
        rate_num: 25,
        rate_den: 1,
        ..Format::UHD2160P5994
    };
    let new = Format {
        rate_num: 50,
        rate_den: 1,
        ..Format::HD1080P5994
    };
    let mut s = ChannelState::with_format("1", TimeSource::new(), &old);
    load(&mut s, 10);
    play(&mut s, 10);
    s.dispatch(Command::Load {
        layer: 11,
        graphic_url: "/library/x/g.ograf.json".into(),
        data: Some(json!({"cue": true})),
        cued: true,
    })
    .unwrap();
    let before = s.snapshot();
    s.set_format(&new);
    let changed = s.snapshot();
    assert_eq!(
        changed.layers[0].render_characteristics,
        render_characteristics(&new)
    );
    assert_eq!(
        changed.cued.as_ref().unwrap().render_characteristics,
        render_characteristics(&new)
    );
    let mut retained = changed.layers[0].clone();
    retained.render_characteristics = before.layers[0].render_characteristics.clone();
    assert_eq!(retained, before.layers[0], "only characteristics change");
    // A command already in flight can reach the bus while the launch is failing.
    load(&mut s, 12);
    s.set_format(&old);
    let restored = s.snapshot();
    assert_eq!(restored.layers.len(), 2);
    for layer in restored.layers.iter().chain(restored.cued.iter()) {
        assert_eq!(layer.render_characteristics, render_characteristics(&old));
    }
    assert_eq!(restored.layers[0].journal, before.layers[0].journal);
}

#[test]
fn reversed_result_completion_commits_state_in_seq_order() {
    let mut s = ch();
    active(&mut s, 1);
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    let p1 = play(&mut s, 10);
    let p2 = play(&mut s, 10);
    // play #2 resolves first: its result is reported at once but state waits for #1.
    let out = s.page(1, result(&d, p2, Some(1)));
    assert_eq!(out.results.len(), 1);
    let v = &s.instances()[0];
    assert_eq!((v.current_step, v.pending), (None, 2));
    s.page(1, result(&d, p1, Some(0)));
    let v = &s.instances()[0];
    assert_eq!((v.current_step, v.at_end, v.pending), (Some(1), false, 0));
    assert_eq!(v.phase, Phase::Loaded);
}

#[test]
fn current_step_undefined_means_at_end() {
    let mut s = ch();
    active(&mut s, 1);
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    let p = play(&mut s, 10);
    s.page(1, result(&d, p, None));
    assert!(s.instances()[0].at_end);
}

#[test]
fn late_result_after_dispose_is_discarded_and_never_recreates() {
    let mut s = ch();
    active(&mut s, 1);
    let d = load(&mut s, 10);
    let p = play(&mut s, 10);
    s.dispatch(Command::Dispose {
        target: Target::Layer(10),
    })
    .unwrap();
    assert!(s.instances().is_empty());
    let out = s.page(1, result(&d, p, Some(0)));
    assert!(out.results.is_empty() && s.instances().is_empty());
    assert_eq!(s.counters.dropped_results, 1);
}

#[test]
fn program_registration_requires_loopback_token_and_live_incarnation() {
    let mut s = ch();
    let inc = s.new_incarnation("secret".into());
    let deny = |r: Result<Snapshot, (u16, String)>| r.unwrap_err().0;
    assert_eq!(
        deny(s.register(1, false, &reg(Role::Program, Some(inc), Some("secret")))),
        close::FORBIDDEN
    );
    assert_eq!(
        deny(s.register(2, true, &reg(Role::Program, None, None))),
        close::FORBIDDEN
    );
    assert_eq!(
        deny(s.register(3, true, &reg(Role::Program, Some(inc), Some("wrong!")))),
        close::FORBIDDEN
    );
    assert_eq!(
        deny(s.register(4, true, &reg(Role::Program, Some(inc + 5), Some("secret")))),
        close::FORBIDDEN
    );
    s.register(5, true, &reg(Role::Program, Some(inc), Some("secret")))
        .unwrap();
    assert_eq!(
        deny(s.register(6, true, &reg(Role::Program, Some(inc), Some("secret")))),
        close::FORBIDDEN,
        "one program page per incarnation"
    );
    let mut wrong = reg(Role::WebKey, None, None);
    wrong.channel = "2".into();
    assert_eq!(deny(s.register(7, false, &wrong)), close::NO_CHANNEL);
    // Mirror roles need no token, from anywhere (access scope arrives with §2.12).
    s.register(8, false, &reg(Role::Preview, None, None))
        .unwrap();
    assert_eq!(s.counters.refused_registrations, 6);
}

#[test]
fn old_page_reconnecting_after_replacement_is_superseded() {
    let mut s = ch();
    let old = active(&mut s, 1);
    let new = s.new_incarnation("tok2".into());
    let out = s.remove_incarnation(old);
    assert_eq!(
        out.close,
        vec![(1, close::SUPERSEDED, "renderer superseded".into())]
    );
    s.promote(new);
    let r = reg(Role::Program, Some(old), Some("tok"));
    assert_eq!(s.register(9, true, &r).unwrap_err().0, close::SUPERSEDED);
    assert_eq!(s.superseded_kill(&r), Some(old));
}

#[test]
fn promotion_takes_held_standby_results_for_pending_seqs() {
    let mut s = ch();
    let a = active(&mut s, 1);
    let b = s.new_incarnation("tb".into());
    s.register(2, true, &reg(Role::Program, Some(b), Some("tb")))
        .unwrap();
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    s.page(2, result(&d, d.seq, None));
    let p = play(&mut s, 10);
    // The active dies before answering; the standby already executed it.
    s.page(2, result(&d, p, Some(0)));
    assert_eq!(s.instances()[0].pending, 1, "standby results never commit");
    // The supervisor's warm order: promote the standby, then retire the failed active.
    let out = s.promote(b);
    s.remove_incarnation(a);
    assert_eq!(s.barrier(), p);
    assert_eq!(out.results.len(), 1);
    assert_eq!(s.instances()[0].current_step, Some(0));
    assert_eq!(s.counters.dropped_results, 0);
    // A late answer from the superseded incarnation's connection is ignored.
    assert!(s.page(1, result(&d, p, Some(5))).results.is_empty());
}

#[test]
fn mirror_disagreement_is_counted() {
    let mut s = ch();
    active(&mut s, 1);
    s.register(3, false, &reg(Role::WebProgram, None, None))
        .unwrap();
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    let p = play(&mut s, 10);
    s.page(1, result(&d, p, Some(2)));
    s.page(3, result(&d, p, Some(1)));
    assert_eq!(s.counters.mirror_divergence, 1);
}

/// R-D2 #4: a mirror answering 200 for a seq the engine resolved itself (504 at the deadline)
/// is not a divergence; the synthetic commit is not the graphic's answer (as `compare_replay`).
#[test]
fn a_mirror_result_for_a_synthetic_commit_is_not_a_divergence() {
    let mut s = ch();
    active(&mut s, 1);
    s.register(3, false, &reg(Role::WebProgram, None, None))
        .unwrap();
    let t0 = std::time::Instant::now();
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    let p = play(&mut s, 10);
    assert_eq!(
        lost_seqs(&s.expire(t0 + DEADLINE_ACTION + std::time::Duration::from_millis(500))),
        vec![p]
    );
    s.page(3, result(&d, p, Some(0)));
    assert_eq!(s.counters.mirror_divergence, 0);
    assert_eq!(
        s.counters.dropped_results, 0,
        "a mirror's result is never a drop either"
    );
}

/// R-D2 #4: two steps in flight on one instance. The fixture's `playAction` reports whichever
/// step was set last before its animation finished, so the active (60 fps) and a mirror (10 fps
/// standby, or the preview) can legitimately answer the earlier seq with different steps. Only
/// the status class is compared then; a real failure on the mirror is still a divergence, and so
/// is a step disagreement on a step with nothing overlapping it.
#[test]
fn overlapping_step_results_compare_the_status_class_only() {
    let mut s = ch();
    active(&mut s, 1);
    s.register(3, false, &reg(Role::WebProgram, None, None))
        .unwrap();
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    s.page(3, result(&d, d.seq, None));
    let p1 = play(&mut s, 10);
    let p2 = play(&mut s, 10);
    // The active commits p1 while p2 is already dispatched; the mirror's p1 reports p2's step.
    s.page(1, result(&d, p1, Some(0)));
    s.page(3, result(&d, p1, Some(1)));
    assert_eq!(
        s.counters.mirror_divergence, 0,
        "overlapping steps: class only"
    );
    // The class is still compared on an overlapped step.
    let HostUp::Result(mut failed) = result(&d, p1, Some(0)) else {
        unreachable!()
    };
    failed.status_code = 500;
    s.page(3, HostUp::Result(failed));
    assert_eq!(s.counters.mirror_divergence, 1);
    // p2 has no later step action: a step disagreement is detected as before.
    s.page(1, result(&d, p2, Some(1)));
    s.page(3, result(&d, p2, Some(0)));
    assert_eq!(s.counters.mirror_divergence, 2);
    // A later non-step action (an update) does not make a step "overlapped".
    let u = s
        .dispatch(Command::Update {
            target: Target::Layer(10),
            data: json!({"x": 1}),
            skip_animation: true,
        })
        .unwrap()
        .0
        .seq;
    let p3 = play(&mut s, 10);
    s.page(1, result(&d, u, None));
    s.page(1, result(&d, p3, Some(0)));
    s.page(3, result(&d, p3, Some(1)));
    assert_eq!(
        s.counters.mirror_divergence, 3,
        "p3 is the newest step (the update after it is not a step): its disagreement counts"
    );
}

#[test]
fn replay_results_never_commit_and_class_mismatch_is_replay_divergence() {
    let mut s = ch();
    active(&mut s, 1);
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    let p = play(&mut s, 10);
    // The page marks it replay: the pending seq stays pending, nothing reaches a caller.
    let out = s.page(1, replayed(&d, p, 200));
    assert!(out.results.is_empty() && out.log.is_empty());
    assert_eq!(s.instances()[0].pending, 1);
    s.page(1, result(&d, p, Some(0)));
    assert_eq!(s.instances()[0].current_step, Some(0));
    // Same class: no divergence. A different class: replay_divergence, not mirror.
    s.page(1, replayed(&d, p, 204));
    assert_eq!(s.counters.replay_divergence, 0);
    s.page(1, replayed(&d, p, 500));
    assert_eq!(s.counters.replay_divergence, 1);
    assert_eq!(s.counters.mirror_divergence, 0);
}

#[test]
fn engine_classifies_snapshot_seqs_as_replay_even_if_the_page_does_not() {
    let mut s = ch();
    active(&mut s, 1);
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    let p = play(&mut s, 10);
    // A standby registers after `p`: its snapshot journal carries `p` as replay.
    let b = s.new_incarnation("tb".into());
    s.register(2, true, &reg(Role::Program, Some(b), Some("tb")))
        .unwrap();
    // Unflagged, but the engine fed it as replay: not held for promotion.
    s.page(2, result(&d, p, Some(0)));
    s.page(1, result(&d, p, Some(0)));
    let HostUp::Result(mut bad) = result(&d, p, None) else {
        unreachable!()
    };
    bad.status_code = 500;
    s.page(2, HostUp::Result(bad));
    assert_eq!(
        (s.counters.replay_divergence, s.counters.mirror_divergence),
        (1, 0)
    );
    // A live seq after the snapshot is still held and compared as a mirror.
    let p2 = play(&mut s, 10);
    s.page(2, result(&d, p2, Some(1)));
    s.page(1, result(&d, p2, Some(1)));
    assert_eq!(s.counters.mirror_divergence, 0);
}

#[test]
fn snapshot_carries_original_ts_cued_slot_and_checkpoint_tail_only() {
    let mut s = ch();
    active(&mut s, 1);
    let d = s
        .dispatch_with_recovery(
            Command::Load {
                layer: 10,
                graphic_url: "/library/x/g.ograf.json".into(),
                data: Some(json!({"name":"A"})),
                cued: false,
            },
            crate::recovery::ResolvedDeclaration {
                declaration: crate::recovery::Declaration::parse(json!({"recovery":"checkpoint"}))
                    .unwrap(),
                source: crate::recovery::DeclarationSource::Manifest,
                graphic_name: "Designed".into(),
            },
        )
        .unwrap()
        .0;
    let u = s
        .dispatch(Command::Update {
            target: Target::Layer(10),
            data: json!({"name": "B"}),
            skip_animation: false,
        })
        .unwrap()
        .1;
    let HostDown::Action(ua) = &u.sends[0].1 else {
        panic!()
    };
    let p = play(&mut s, 10);
    s.dispatch(Command::Load {
        layer: 20,
        graphic_url: "/library/y/c.ograf.json".into(),
        data: None,
        cued: true,
    })
    .unwrap();
    let snap = s.snapshot();
    assert_eq!(snap.last_seq, s.last_seq());
    assert_eq!(snap.layers.len(), 1);
    let l = &snap.layers[0];
    assert_eq!(l.data_at_load, json!({"name": "A"}));
    assert_eq!(l.journal.len(), 2);
    assert_eq!(l.journal[0].ts, ua.ts, "journal keeps the original ts");
    assert_eq!(l.journal[0].replay, Some(true));
    assert_eq!(snap.cued.as_ref().unwrap().layer, 20);
    assert_eq!(
        s.instances().iter().find(|i| !i.cued).unwrap().data,
        json!({"name": "B"})
    );
    // A checkpoint at the update trims the snapshot journal to the tail after it.
    let out = s.page(
        1,
        HostUp::CheckpointResult {
            instance_id: d.instance_id.clone(),
            generation: d.generation,
            frontier_seq: ua.seq,
            cut_ts: s.now(),
            state: json!({"clock": 1}),
        },
    );
    assert_eq!(out.log.len(), 1);
    let l = &s.snapshot().layers[0];
    assert_eq!(l.journal.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![p]);
    assert_eq!(l.checkpoint.as_ref().unwrap().frontier_seq, ua.seq);
    assert_eq!(
        s.journal(&d.instance_id).unwrap().len(),
        2,
        "the head stays"
    );
}

#[test]
fn playing_a_cue_promotes_it_and_retires_the_layer_holder() {
    let mut s = ch();
    load(&mut s, 10);
    s.dispatch(Command::Load {
        layer: 10,
        graphic_url: "/library/y/c.ograf.json".into(),
        data: None,
        cued: true,
    })
    .unwrap();
    let (_, out) = s
        .dispatch(Command::Play {
            target: Target::Cued,
            delta: None,
            goto: None,
            skip_animation: false,
        })
        .unwrap();
    assert!(matches!(out.log[0], OnAirRecord::Dispose { .. }));
    let v = s.instances();
    assert_eq!(v.len(), 1);
    assert!(!v[0].cued && v[0].layer == 10);
    assert!(matches!(
        s.dispatch(Command::Stop {
            target: Target::Cued,
            skip_animation: false
        }),
        Err(CmdError::NoInstance(Target::Cued))
    ));
}

#[test]
fn onair_file_round_trips_and_drops_disposed_instances() {
    let dir = std::env::temp_dir().join(format!("np-onair-{}", crate::new_token()));
    let path = dir.join("shows/dev.onair.jsonl");
    let (log, thread) = onair::OnAirLog::open(&path).unwrap();
    // Each state step returns its journal records; feed them to the writer.
    let mut t = ch();
    active(&mut t, 1);
    let mut all = vec![];
    let (d2, o) = t
        .dispatch(Command::Load {
            layer: 10,
            graphic_url: "/library/x/g.ograf.json".into(),
            data: Some(json!({"name": "A"})),
            cued: false,
        })
        .unwrap();
    all.extend(o.log);
    all.extend(t.page(1, result(&d2, d2.seq, None)).log);
    let (pd, o) = t
        .dispatch(Command::Play {
            target: Target::Layer(10),
            delta: None,
            goto: None,
            skip_animation: false,
        })
        .unwrap();
    all.extend(o.log);
    all.extend(t.page(1, result(&d2, pd.seq, Some(0))).log);
    // K3b: an action quarantined after it froze every replica stays quarantined on restart.
    let (cd, o) = t
        .dispatch(Command::Custom {
            target: Target::Layer(10),
            id: "showMessage".into(),
            payload: None,
            skip_animation: false,
        })
        .unwrap();
    all.extend(o.log);
    let (q, o) = t.quarantine(cd.seq);
    assert_eq!(q.map(|q| q.seq), Some(cd.seq));
    all.extend(o.log);
    assert!(t.quarantine(cd.seq).0.is_none());
    assert!(t.quarantine(pd.seq + 100).0.is_none());
    all.extend(
        t.dispatch(Command::Load {
            layer: 11,
            graphic_url: "u".into(),
            data: None,
            cued: false,
        })
        .unwrap()
        .1
        .log,
    );
    all.extend(
        t.dispatch(Command::Dispose {
            target: Target::Layer(11),
        })
        .unwrap()
        .1
        .log,
    );
    let changed_format = noplayout_proto::Format::UHD2160P5994;
    all.extend(t.set_format(&changed_format).log);
    assert!(
        t.set_format(&changed_format).log.is_empty(),
        "same format is a no-op"
    );
    for r in all {
        log.append(r);
    }
    drop(log);
    thread.join().unwrap();
    let back = onair::read(&path).unwrap();
    assert_eq!(
        back[0].render_characteristics,
        render_characteristics(&changed_format)
    );
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].instance_id, d2.instance_id);
    assert_eq!(back[0].journal.len(), 2);
    assert_eq!(back[0].journal[0].1.as_ref().unwrap().current_step, Some(0));
    assert!(!back[0].journal[0].0.quarantined);
    assert!(back[0].journal[1].0.quarantined);
    // A torn final line is tolerated.
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .and_then(|mut f| std::io::Write::write_all(&mut f, b"{\"kind\":\"act"))
        .unwrap();
    assert_eq!(onair::read(&path).unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn token_compare_is_exact() {
    assert!(token_eq("abc", "abc"));
    assert!(!token_eq("abc", "abd"));
    assert!(!token_eq("abc", "abcd"));
}

fn lost_seqs(out: &Out) -> Vec<u64> {
    out.results
        .iter()
        .filter(|r| {
            r.status_code == LOST_STATUS && r.status_message.as_deref() == Some(LOST_MESSAGE)
        })
        .map(|r| r.seq)
        .collect()
}

#[test]
fn cold_path_with_an_action_in_flight_commits_504_in_seq_order() {
    let mut s = ch();
    let a = active(&mut s, 1);
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    let p1 = play(&mut s, 10);
    let p2 = play(&mut s, 10);
    // p2 answered, p1 still in flight when the renderer dies with no standby.
    s.page(1, result(&d, p2, Some(1)));
    let out = s.remove_incarnation(a);
    assert_eq!(lost_seqs(&out), vec![p1]);
    assert!(
        out.log
            .iter()
            .any(|r| matches!(r, OnAirRecord::Result { result, .. } if result.seq == p1)),
        "the 504 is journalled"
    );
    let v = &s.instances()[0];
    assert_eq!(
        (v.pending, v.current_step),
        (0, Some(1)),
        "p2 commits behind p1"
    );
    // The cold replacement replays p1 and p2; its 200 for p1 is no divergence from a 504 the
    // engine made up, and nothing commits twice.
    let b = s.new_incarnation("tb".into());
    s.promote(b);
    let snap = s
        .register(2, true, &reg(Role::Program, Some(b), Some("tb")))
        .unwrap();
    assert_eq!(snap.last_seq, p2);
    assert!(s.flush_backlog(2).sends.is_empty());
    assert!(s.page(2, replayed(&d, p1, 200)).results.is_empty());
    s.page(2, replayed(&d, p2, 200));
    assert_eq!(s.counters.replay_divergence, 0);
    let p3 = play(&mut s, 10);
    assert_eq!(s.page(2, result(&d, p3, Some(0))).results.len(), 1);
    assert_eq!(s.instances()[0].current_step, Some(0));
}

#[test]
fn a_page_that_never_answers_resolves_at_its_deadline() {
    let mut s = ch();
    active(&mut s, 1);
    let t0 = std::time::Instant::now();
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    let p1 = play(&mut s, 10);
    let p2 = play(&mut s, 10);
    s.page(1, result(&d, p2, Some(1)));
    let slow = load(&mut s, 20);
    assert!(
        lost_seqs(&s.expire(t0 + DEADLINE_ACTION - std::time::Duration::from_millis(500)))
            .is_empty()
    );
    let out = s.expire(t0 + DEADLINE_ACTION + std::time::Duration::from_millis(500));
    assert_eq!(lost_seqs(&out), vec![p1], "a load waits 12 s");
    let v = s.instances();
    let on10 = v.iter().find(|i| i.layer == 10).unwrap();
    assert_eq!((on10.pending, on10.current_step), (0, Some(1)));
    let out = s.expire(t0 + DEADLINE_LOAD + std::time::Duration::from_millis(500));
    assert_eq!(lost_seqs(&out), vec![slow.seq]);
    assert_eq!(
        s.instances().iter().find(|i| i.layer == 20).unwrap().phase,
        Phase::LoadFailed
    );
    // A real result after the deadline is late: counted as dropped, never re-committed.
    assert!(s.page(1, result(&d, p1, Some(0))).results.is_empty());
    assert_eq!(s.counters.dropped_results, 1);
}

#[test]
fn commands_before_the_active_page_registers_are_delivered_live() {
    let mut s = ch();
    let inc = s.new_incarnation("tok".into());
    // The supervisor makes the incarnation active as soon as it launches, before its page loads.
    s.promote(inc);
    let d = load(&mut s, 10);
    let p = play(&mut s, 10);
    let snap = s
        .register(1, true, &reg(Role::Program, Some(inc), Some("tok")))
        .unwrap();
    assert_eq!((snap.last_seq, snap.layers.len()), (0, 0));
    let out = s.flush_backlog(1);
    let seqs: Vec<_> = out
        .sends
        .iter()
        .map(|(c, m)| match m {
            HostDown::Action(a) => (*c, a.seq, a.method),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        seqs,
        vec![(1, d.seq, Method::Load), (1, p, Method::PlayAction)]
    );
    // Live, so their results commit.
    assert_eq!(s.page(1, result(&d, d.seq, None)).results.len(), 1);
    assert_eq!(s.page(1, result(&d, p, Some(0))).results.len(), 1);
    let v = &s.instances()[0];
    assert_eq!(
        (v.phase, v.current_step, v.pending),
        (Phase::Loaded, Some(0), 0)
    );
    assert!(
        s.flush_backlog(1).sends.is_empty(),
        "the backlog is sent once"
    );
}

#[test]
fn a_late_active_page_snapshots_at_live_from_and_gets_the_rest_live() {
    let mut s = ch();
    let a = active(&mut s, 1);
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    let p = play(&mut s, 10);
    s.page(1, result(&d, p, Some(0)));
    // Cold path: the renderer is replaced; a command lands before the new page registers.
    s.remove_incarnation(a);
    let b = s.new_incarnation("tb".into());
    s.promote(b);
    let u = s
        .dispatch(Command::Update {
            target: Target::Layer(10),
            data: json!({"name": "B"}),
            skip_animation: false,
        })
        .unwrap()
        .0;
    let snap = s
        .register(2, true, &reg(Role::Program, Some(b), Some("tb")))
        .unwrap();
    assert_eq!(snap.last_seq, p);
    assert_eq!(
        snap.layers[0]
            .journal
            .iter()
            .map(|e| e.seq)
            .collect::<Vec<_>>(),
        vec![p],
        "the snapshot stops at live_from - 1"
    );
    let out = s.flush_backlog(2);
    assert_eq!(out.sends.len(), 1);
    // The replayed play does not commit; the live update does.
    assert!(s.page(2, replayed(&d, p, 200)).results.is_empty());
    assert_eq!(s.page(2, result(&d, u.seq, None)).results.len(), 1);
    assert_eq!(s.instances()[0].pending, 0);
    // A mirror registering now gets the full channel.
    let m = s
        .register(3, false, &reg(Role::WebFill, None, None))
        .unwrap();
    assert_eq!(m.last_seq, u.seq);
}

#[test]
fn standby_held_results_are_pruned_as_the_active_commits() {
    let mut s = ch();
    active(&mut s, 1);
    let b = s.new_incarnation("tb".into());
    s.register(2, true, &reg(Role::Program, Some(b), Some("tb")))
        .unwrap();
    let d = load(&mut s, 10);
    s.page(2, result(&d, d.seq, None));
    s.page(1, result(&d, d.seq, None));
    let held = |s: &ChannelState| s.pages().iter().map(|p| p.held).max().unwrap();
    let mut max = 0;
    // The standby is always faster than the active.
    for n in 0..10_000 {
        let p = play(&mut s, 10);
        s.page(2, result(&d, p, Some(n % 3)));
        max = max.max(held(&s));
        s.page(1, result(&d, p, Some(n % 3)));
    }
    assert_eq!(max, 1, "held never grows past the seqs still in flight");
    assert_eq!(held(&s), 0);
    s.promote(b);
    assert_eq!(s.counters.dropped_results, 0);
    assert_eq!(s.counters.mirror_divergence, 0);
}

#[test]
fn a_promoted_standby_answering_an_already_committed_seq_is_compared_not_dropped() {
    let mut s = ch();
    let a = active(&mut s, 1);
    let b = s.new_incarnation("tb".into());
    s.register(2, true, &reg(Role::Program, Some(b), Some("tb")))
        .unwrap();
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    s.page(2, result(&d, d.seq, None));
    let p = play(&mut s, 10);
    // The active commits; it dies before the slower standby answers.
    s.page(1, result(&d, p, Some(0)));
    s.promote(b);
    s.remove_incarnation(a);
    assert!(s.page(2, result(&d, p, Some(0))).results.is_empty());
    assert_eq!(s.counters.dropped_results, 0);
    assert_eq!(s.counters.mirror_divergence, 0);
    // A disagreeing duplicate is a mirror divergence, still never a commit.
    assert!(s.page(2, result(&d, p, Some(1))).results.is_empty());
    assert_eq!(s.counters.mirror_divergence, 1);
    assert_eq!(s.counters.dropped_results, 0);
    assert_eq!(s.instances()[0].current_step, Some(0));
}

/// The `Action`s a state step sent to connection 7 (a mirror registered by the test).
fn actions(out: &Out) -> Vec<Action> {
    out.sends
        .iter()
        .filter_map(|(c, m)| match m {
            HostDown::Action(a) if *c == 7 => Some(a.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn ts_slot_is_the_output_slot_after_issue_and_non_decreasing_in_seq_order() {
    let mut s = ch();
    s.register(7, false, &reg(Role::WebFill, None, None))
        .unwrap();
    let (_, out) = s
        .dispatch(Command::Load {
            layer: 10,
            graphic_url: "u".into(),
            data: None,
            cued: false,
        })
        .unwrap();
    assert_eq!(actions(&out)[0].ts.slot, None, "no output process: no slot");
    let rate = noplayout_frames::clock::Rate::P5994;
    let epoch = noplayout_frames::clock::mono_ns();
    s.set_slot_clock(Some(crate::time::SlotClock {
        epoch_mono_ns: epoch,
        rate,
    }));
    let mut last: Option<(u64, u64)> = None;
    for n in 0..60 {
        let before = noplayout_frames::clock::mono_ns();
        let (d, out) = if n % 2 == 0 {
            s.dispatch(Command::Update {
                target: Target::Layer(10),
                data: json!({"n": n}),
                skip_animation: false,
            })
        } else {
            s.dispatch(Command::Load {
                layer: 11,
                graphic_url: "u".into(),
                data: None,
                cued: false,
            })
        }
        .unwrap();
        let a = &actions(&out)[0];
        let slot =
            a.ts.slot
                .clone()
                .expect("a slot once the output clock is known");
        assert_eq!(slot.epoch, epoch.to_string());
        assert_eq!(
            d.slot.as_ref(),
            Some(&slot),
            "the ctl answer carries the action's slot"
        );
        // The first deadline after issue: T_k is after `before`, T_(k-1) is not after the call.
        assert!(noplayout_frames::clock::t_k(epoch, slot.k, rate) > before);
        assert!(
            slot.k == 0
                || noplayout_frames::clock::t_k(epoch, slot.k - 1, rate)
                    <= noplayout_frames::clock::mono_ns()
        );
        if let Some((seq, k)) = last {
            assert!(
                a.seq > seq && slot.k >= k,
                "slot.k never goes back in seq order"
            );
        }
        last = Some((a.seq, slot.k));
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(last.unwrap().1 >= 5, "120 ms of issues cross several slots");
}

/// A live standby has the beat deadline to report a dispatched seq applied (§2.13.3a): the
/// settled seq is the newest one dispatched at least that long ago.
#[test]
fn the_settled_seq_trails_dispatch_by_the_apply_grace() {
    use std::time::Duration;
    let mut s = ch();
    let t0 = std::time::Instant::now();
    assert_eq!(s.settled_seq(t0), 0);
    s.note_dispatch(1, t0);
    s.note_dispatch(2, t0 + Duration::from_millis(100));
    s.note_dispatch(3, t0 + Duration::from_millis(400));
    assert_eq!(s.settled_seq(t0 + Duration::from_millis(499)), 0);
    assert_eq!(s.settled_seq(t0 + Duration::from_millis(500)), 1);
    assert_eq!(s.settled_seq(t0 + Duration::from_millis(650)), 2);
    // A later dispatch prunes the window; the floor keeps what fell out of it.
    s.note_dispatch(4, t0 + Duration::from_millis(2000));
    assert_eq!(s.settled_seq(t0 + Duration::from_millis(2000)), 3);
    assert_eq!(s.settled_seq(t0 + Duration::from_millis(2500)), 4);
    assert_eq!(STANDBY_APPLY_GRACE, Duration::from_millis(500));
}

/// ADR 0079: `in_flight` is every pending seq the authoritative page has not answered plus
/// every seq committed inside the apply grace; the commit list is pruned by age like the
/// dispatch list, and a lost renderer's 504s count as commits (they leave `pending`).
#[test]
fn in_flight_is_the_unanswered_plus_the_recently_committed() {
    use std::time::{Duration, Instant};
    let mut s = ch();
    let now = Instant::now();
    let a = active(&mut s, 1);
    let d = load(&mut s, 10);
    assert_eq!(
        s.in_flight(now),
        vec![d.seq],
        "an unanswered load is in flight"
    );
    s.page(1, result(&d, d.seq, None));
    let p1 = play(&mut s, 10);
    let p2 = play(&mut s, 10);
    assert_eq!(s.in_flight(Instant::now()), vec![d.seq, p1, p2]);
    // p2 answered out of order: it has a result (committed now), p1 is still unanswered.
    s.page(1, result(&d, p2, Some(1)));
    assert_eq!(s.in_flight(Instant::now()), vec![d.seq, p1, p2]);
    // The renderer is lost with no standby: p1 commits as 504, which is a commit too.
    s.remove_incarnation(a);
    assert_eq!(s.in_flight(Instant::now()), vec![d.seq, p1, p2]);
    assert!(s.in_flight(Instant::now() + STANDBY_APPLY_GRACE).is_empty());
    // The commit list by itself, with controlled time.
    let mut s = ch();
    let t0 = Instant::now();
    s.note_commit(5, t0);
    s.note_commit(6, t0 + Duration::from_millis(100));
    assert_eq!(s.in_flight(t0 + Duration::from_millis(499)), vec![5, 6]);
    assert_eq!(s.in_flight(t0 + Duration::from_millis(500)), vec![6]);
    assert_eq!(
        s.in_flight(t0 + Duration::from_millis(600)),
        Vec::<u64>::new()
    );
    // A later commit prunes what fell out of the grace; what is inside stays.
    s.note_commit(7, t0 + Duration::from_millis(2000));
    assert_eq!(s.in_flight(t0 + Duration::from_millis(2000)), vec![7]);
}

/// ADR 0079: a standby promoted while an action it accepted live is still running keeps that
/// action pending; its own later result commits 200 with its `currentStep`, and no 504 is made
/// for it. A standby that only saw the action as replay still loses it as 504 (unchanged).
#[test]
fn promotion_mid_action_commits_the_promoted_pages_live_result() {
    let mut s = ch();
    let a = active(&mut s, 1);
    let b = s.new_incarnation("tb".into());
    s.register(2, true, &reg(Role::Program, Some(b), Some("tb")))
        .unwrap();
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    s.page(2, result(&d, d.seq, None));
    let t0 = std::time::Instant::now();
    let p = play(&mut s, 10);
    // 800 ms into a 1,400 ms intro: neither replica has answered; the active dies.
    let out = s.promote(b);
    assert!(
        lost_seqs(&out).is_empty(),
        "promotion makes no 504 for a live action"
    );
    let out = s.remove_incarnation(a);
    assert!(lost_seqs(&out).is_empty());
    assert_eq!(
        s.instances()[0].pending,
        1,
        "the play stays pending on the new active"
    );
    assert_eq!(s.instances()[0].first_unanswered, Some(p));
    // Its deadline was re-armed at promotion (not left to the old one).
    assert!(
        lost_seqs(&s.expire(t0 + DEADLINE_ACTION - std::time::Duration::from_millis(100)))
            .is_empty()
    );
    // The intro ends on the promoted page: its live result commits with the step.
    let out = s.page(2, result(&d, p, Some(0)));
    assert_eq!(out.results.len(), 1);
    assert_eq!(
        (out.results[0].status_code, out.results[0].current_step),
        (200, Some(0))
    );
    let v = &s.instances()[0];
    assert_eq!((v.pending, v.current_step, v.at_end), (0, Some(0), false));
    assert_eq!(s.counters.dropped_results, 0);
    assert!(
        lost_seqs(&s.expire(t0 + DEADLINE_ACTION + std::time::Duration::from_secs(1))).is_empty()
    );
    // Contrast: a standby registered after the play saw it as replay; promoting it loses the play.
    let mut s = ch();
    let a = active(&mut s, 1);
    let d = load(&mut s, 10);
    s.page(1, result(&d, d.seq, None));
    let p = play(&mut s, 10);
    let c = s.new_incarnation("tc".into());
    s.register(3, true, &reg(Role::Program, Some(c), Some("tc")))
        .unwrap();
    let out = s.promote(c);
    s.remove_incarnation(a);
    assert_eq!(lost_seqs(&out), vec![p]);
}

fn beat(applied: u64, accepted: Option<u64>, outstanding: Option<Vec<u64>>) -> HostUp {
    HostUp::Beat {
        n: 1,
        raf_count: 1,
        lag_ms: 0.0,
        last_applied_seq: applied,
        accepted_seq: accepted,
        outstanding,
    }
}

/// ADR 0079, review S3 of PR #9: a beat's `(acceptedSeq, outstanding)` is stored only when it is
/// consistent with its `lastAppliedSeq`; an inconsistent pair is stored as neither, which gives
/// the applied-seq rule (as for an older page).
#[test]
fn an_inconsistent_beat_progress_pair_is_stored_as_neither() {
    let mut s = ch();
    active(&mut s, 1);
    let mut stored = |applied: u64, accepted: u64, outstanding: Vec<u64>| {
        s.page(1, beat(applied, Some(accepted), Some(outstanding)));
        let p = s.pages().into_iter().find(|p| p.conn_id == 1).unwrap();
        p.accepted_seq.zip(p.outstanding)
    };
    assert_eq!(stored(5, 8, vec![6, 8]), Some((8, vec![6, 8])));
    assert_eq!(
        stored(5, 5, vec![]),
        Some((5, vec![])),
        "nothing outstanding, accepted == applied"
    );
    let max = OUTSTANDING_MAX as u64;
    let full: Vec<u64> = (6..6 + max).collect();
    assert_eq!(
        stored(5, 5 + max, full.clone()),
        Some((5 + max, full)),
        "16 outstanding is allowed"
    );
    let bad: [(&str, u64, u64, Vec<u64>); 6] = [
        ("acceptedSeq < lastAppliedSeq", 5, 4, vec![]),
        ("17 outstanding", 5, 6 + max, (6..7 + max).collect()),
        ("not ascending", 5, 8, vec![8, 6]),
        ("a duplicate", 5, 8, vec![6, 6]),
        ("a seq ≤ lastAppliedSeq", 5, 8, vec![5, 6]),
        ("a seq > acceptedSeq", 5, 8, vec![6, 9]),
    ];
    for (why, applied, accepted, outstanding) in bad {
        // A consistent beat first, so `None` shows the bad one replaced it.
        assert!(stored(5, 6, vec![6]).is_some());
        assert_eq!(stored(applied, accepted, outstanding), None, "{why}");
    }
}

// ---- M4-D1: seeding a channel from its journal (cold-start restore, ADR 0122 §5) ----

/// A journal as `onair::read` returns it: one on-air instance at step 1 whose data an
/// `updateAction` and an `addPoints` custom action changed, plus a cued preload.
fn restored(channel: &str) -> Vec<onair::RestoredInstance> {
    let ts = TimeSource::with_run("old-run".into()).now();
    let entry = |seq: u64, method: Method, params: serde_json::Value| JournalEntry {
        seq,
        ts: ts.clone(),
        method,
        params,
        quarantined: false,
        replay: None,
    };
    let result = |seq: u64, status_code: u16, step: Option<u64>| PageResult {
        seq,
        instance_id: "inst-a".into(),
        generation: 3,
        status_code,
        status_message: None,
        current_step: step,
        payload: None,
        replay: false,
    };
    vec![
        onair::RestoredInstance {
            channel: channel.into(),
            instance_id: "inst-a".into(),
            generation: 3,
            layer: 10,
            cued: false,
            graphic_url: "/library/x/g.ograf.json".into(),
            data_at_load: json!({"homeScore": 0, "name": "A"}),
            render_characteristics: default_render_characteristics(),
            load_seq: 4,
            load_ts: ts.clone(),
            journal: vec![
                (
                    entry(5, Method::PlayAction, json!({"delta": 1})),
                    Some(result(5, 200, Some(0))),
                ),
                (
                    entry(6, Method::UpdateAction, json!({"data": {"name": "B"}})),
                    Some(result(6, 200, None)),
                ),
                (
                    entry(
                        7,
                        Method::CustomAction,
                        json!({"id": "addPoints", "payload": {"team": "home", "points": 2}}),
                    ),
                    Some(result(7, 200, None)),
                ),
                (
                    entry(8, Method::PlayAction, json!({"delta": 1})),
                    Some(result(8, 200, Some(1))),
                ),
                // R3-9: the last action before a clean engine stop resolved as a 504.
                (
                    entry(9, Method::UpdateAction, json!({"data": {"name": "C"}})),
                    Some(PageResult {
                        status_message: Some(LOST_MESSAGE.into()),
                        ..result(9, LOST_STATUS, None)
                    }),
                ),
            ],
            checkpoint: None,
            older_checkpoints: vec![],
            origin: Some(LoadOrigin {
                item_id: uuid::Uuid::now_v7(),
                take_id: 10,
                name: "Scorebug".into(),
            }),
        },
        onair::RestoredInstance {
            channel: channel.into(),
            instance_id: "inst-cue".into(),
            generation: 5,
            layer: 11,
            cued: true,
            graphic_url: "/library/y/c.ograf.json".into(),
            data_at_load: json!({}),
            render_characteristics: default_render_characteristics(),
            load_seq: 10,
            load_ts: ts,
            journal: vec![],
            checkpoint: None,
            older_checkpoints: vec![],
            origin: None,
        },
    ]
}

#[test]
fn seeding_rebuilds_instances_steps_and_data_and_continues_the_seq_space() {
    let mut s = ch();
    let out = s.seed(
        restored("1")
            .into_iter()
            .map(|i| (i, crate::recovery::ResolvedDeclaration::default()))
            .collect(),
    );
    assert!(
        out.sends.is_empty(),
        "no page registered: nothing to resync"
    );
    assert!(out.log.is_empty(), "the records are already in the file");
    let v = s.instances();
    assert_eq!(v.len(), 2);
    let a = v.iter().find(|i| i.layer == 10).unwrap();
    assert_eq!(
        (a.phase, a.current_step, a.at_end),
        (Phase::Loaded, Some(1), false)
    );
    assert_eq!(
        a.journal_len, 5,
        "the 504-resolved action is kept for replay (R3-9)"
    );
    assert_eq!(a.pending, 0);
    assert_eq!(a.data, json!({"homeScore": 0, "name": "C"}));
    assert!(v.iter().any(|i| i.cued && i.layer == 11));
    assert_eq!(
        s.layers_view()
            .instances
            .iter()
            .find(|i| i.layer == 10)
            .and_then(|i| i.origin.as_ref())
            .map(|o| o.take_id),
        Some(10),
        "the journal's origin names the item"
    );
    assert_eq!(s.last_seq(), 10);
    assert_eq!(s.onair_count(), 1);
    // New work continues after the journal's seqs, with a generation past the seeded ones.
    let d = load(&mut s, 12);
    assert_eq!(d.seq, 11);
    assert!(d.generation > 5);
    // The snapshot a late page gets carries the whole seeded journal, 504 entry included.
    let snap = s.snapshot();
    assert_eq!(snap.layers.len(), 2);
    let layer10 = snap.layers.iter().find(|l| l.layer == 10).unwrap();
    assert_eq!(
        layer10.journal.iter().map(|e| e.seq).collect::<Vec<_>>(),
        vec![5, 6, 7, 8, 9]
    );
    assert_eq!(snap.cued.as_ref().unwrap().layer, 11);
}

#[test]
fn seeding_resyncs_every_registered_page_with_a_snapshot_and_treats_their_results_as_replay() {
    let mut s = ch();
    active(&mut s, 1);
    s.register(7, false, &reg(Role::WebFill, None, None))
        .unwrap();
    // Something already on the layer the journal uses: it is retired like a load would.
    let old = load(&mut s, 10);
    let out = s.seed(
        restored("1")
            .into_iter()
            .map(|i| (i, crate::recovery::ResolvedDeclaration::default()))
            .collect(),
    );
    assert!(out.log.iter().any(
        |r| matches!(r, OnAirRecord::Dispose { instance_id, .. } if *instance_id == old.instance_id)
    ));
    let snapshots: Vec<ConnId> = out
        .sends
        .iter()
        .filter_map(|(c, m)| matches!(m, HostDown::Snapshot(_)).then_some(*c))
        .collect();
    assert_eq!(snapshots, vec![1, 7]);
    let HostDown::Snapshot(snap) = &out.sends[0].1 else {
        panic!()
    };
    assert_eq!(snap.last_seq, s.last_seq());
    assert_eq!(snap.layers.len(), 1, "the retired instance is gone");
    // The authoritative page's results for seeded seqs are replay: never committed again.
    let d = Dispatched {
        seq: 8,
        instance_id: "inst-a".into(),
        generation: 3,
        slot: None,
    };
    let out = s.page(1, result(&d, 8, Some(1)));
    assert!(out.results.is_empty() && out.log.is_empty());
    assert_eq!(s.counters.replay_divergence, 0);
    assert_eq!(s.counters.dropped_results, 0);
    // A live action after the seed commits normally.
    let p = play(&mut s, 10);
    let out = s.page(1, result(&d, p, Some(0)));
    assert_eq!(out.results.len(), 1);
    assert_eq!(
        s.instances()
            .iter()
            .find(|i| i.layer == 10)
            .unwrap()
            .current_step,
        Some(0)
    );
}

#[test]
fn layers_view_names_every_occupancy_with_its_committed_step_and_phase() {
    let mut s = ch();
    assert!(!s.layers_view().active);
    active(&mut s, 1);
    let d = load(&mut s, 10);
    s.dispatch(Command::Load {
        layer: 20,
        graphic_url: "/library/y/c.ograf.json".into(),
        data: None,
        cued: true,
    })
    .unwrap();
    let v = s.layers_view();
    assert!(v.active);
    assert_eq!(v.last_seq, 2);
    assert_eq!(v.instances.len(), 2);
    let on10 = v.instances.iter().find(|i| i.layer == 10).unwrap();
    assert_eq!(
        (on10.cued, on10.phase, on10.current_step, on10.journal_len),
        (false, Phase::Loading, None, 0)
    );
    assert!(v.instances.iter().any(|i| i.cued && i.layer == 20));
    s.page(1, result(&d, d.seq, None));
    let p = play(&mut s, 10);
    s.page(1, result(&d, p, Some(0)));
    let v = s.layers_view();
    let on10 = v.instances.iter().find(|i| i.layer == 10).unwrap();
    assert_eq!(
        (
            on10.phase,
            on10.current_step,
            on10.journal_len,
            on10.generation
        ),
        (Phase::Loaded, Some(0), 1, d.generation)
    );
    assert_eq!(on10.instance_id, d.instance_id);
    assert_eq!(on10.graphic_url, "/library/x/g.ograf.json");
}

/// Ignore only timing traffic; keep one deadline even if timing messages keep arriving.
async fn next_page_message(
    page: &mut super::PageLink,
    expected: &str,
    accepts: impl Fn(&HostDown) -> bool,
) -> HostDown {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut last_message = None;
    loop {
        match tokio::time::timeout_at(deadline, page.recv()).await {
            Ok(Some(Ok(message))) => match message {
                HostDown::TimeSync { .. } | HostDown::Checkpoint { .. } => {
                    last_message = Some(message);
                }
                message if accepts(&message) => return message,
                message => panic!("expected {expected}, got {message:?}"),
            },
            received => {
                panic!("expected {expected}, got {received:?}; last message: {last_message:?}")
            }
        }
    }
}

/// A slow caller can leave a periodic TimeSync queued between Snapshot and Load.
#[tokio::test(start_paused = true)]
async fn page_message_skips_periodic_time_sync_before_load() {
    let bus = super::HostBus::start(&["1"], TimeSource::new(), None, None);
    let channel = bus.channel("1").unwrap();
    let inc = channel.new_incarnation("tok".into()).await.unwrap();
    channel.promote(inc).await;
    let mut page = bus
        .attach_page("1", true, reg(Role::Program, Some(inc), Some("tok")))
        .await
        .unwrap();
    next_page_message(&mut page, "Snapshot", |m| {
        matches!(m, HostDown::Snapshot(_))
    })
    .await;
    tokio::time::advance(super::TIME_SYNC).await;
    channel.inspect().await.unwrap();
    assert!(!page.rx.is_empty(), "the timer queued traffic before Load");
    let (d, _) = channel
        .command(Command::Load {
            layer: 10,
            graphic_url: "/library/x/g.ograf.json".into(),
            data: None,
            cued: false,
        })
        .await
        .unwrap();
    let HostDown::Action(a) =
        next_page_message(&mut page, "Action", |m| matches!(m, HostDown::Action(_))).await
    else {
        unreachable!("next_page_message checked the variant")
    };
    assert_eq!((a.seq, a.method), (d.seq, Method::Load));
    page.gone().await;
    assert!(bus.remove_channel("1").await);
}

/// Actor level: the journal follows `set_onair_log` (and reaches a channel added later), the
/// playout mirror is a watch that moves on dispatch and commit, and an in-process page sees
/// the same Snapshot/Action stream a socket page would.
#[tokio::test(flavor = "multi_thread")]
async fn bus_swaps_the_journal_publishes_layers_and_serves_in_process_pages() {
    let dir = std::env::temp_dir().join(format!("np-bus-{}", crate::new_token()));
    let bus = super::HostBus::start(&["1"], TimeSource::new(), None, None);
    let mut layers = bus.layers_watch();
    assert_eq!(layers.borrow().keys().collect::<Vec<_>>(), vec!["1"]);
    // Journal A, then a command on channel 1 and a channel added afterwards.
    let (log_a, thread_a) = onair::OnAirLog::open(dir.join("a.onair.jsonl")).unwrap();
    bus.set_onair_log(Some(log_a)).await;
    let ch1 = bus.channel("1").unwrap();
    let inc = ch1.new_incarnation("tok".into()).await.unwrap();
    ch1.promote(inc).await;
    let mut page = bus
        .attach_page("1", true, reg(Role::Program, Some(inc), Some("tok")))
        .await
        .unwrap();
    next_page_message(&mut page, "Snapshot", |m| {
        matches!(m, HostDown::Snapshot(_))
    })
    .await;
    let (d, rx) = ch1
        .command(Command::Load {
            layer: 10,
            graphic_url: "/library/x/g.ograf.json".into(),
            data: None,
            cued: false,
        })
        .await
        .unwrap();
    let HostDown::Action(a) =
        next_page_message(&mut page, "Action", |m| matches!(m, HostDown::Action(_))).await
    else {
        unreachable!("next_page_message checked the variant")
    };
    assert_eq!((a.seq, a.method), (d.seq, Method::Load));
    layers.changed().await.unwrap();
    let v = layers.borrow()["1"].clone();
    assert!(v.active);
    assert_eq!(v.instances.len(), 1);
    assert_eq!(v.instances[0].phase, Phase::Loading);
    page.send(result(&d, d.seq, None)).await;
    assert_eq!(rx.await.unwrap().status_code, 200);
    layers.changed().await.unwrap();
    assert_eq!(layers.borrow()["1"].instances[0].phase, Phase::Loaded);
    bus.add_channel("2");
    let (log_b, thread_b) = onair::OnAirLog::open(dir.join("b.onair.jsonl")).unwrap();
    bus.set_onair_log(Some(log_b)).await;
    bus.channel("2")
        .unwrap()
        .command(Command::Load {
            layer: 1,
            graphic_url: "u".into(),
            data: None,
            cued: false,
        })
        .await
        .unwrap();
    bus.add_channel("3");
    bus.channel("3")
        .unwrap()
        .command(Command::Load {
            layer: 1,
            graphic_url: "u".into(),
            data: None,
            cued: false,
        })
        .await
        .unwrap();
    // Removing a channel takes it out of the layers map; the page is closed.
    assert!(bus.remove_channel("3").await);
    page.gone().await;
    drop(bus);
    drop(ch1);
    thread_a.join().unwrap();
    thread_b.join().unwrap();
    let a = onair::read(&dir.join("a.onair.jsonl")).unwrap();
    let b = onair::read(&dir.join("b.onair.jsonl")).unwrap();
    assert_eq!(
        a.iter().map(|i| i.channel.as_str()).collect::<Vec<_>>(),
        vec!["1"]
    );
    assert_eq!(
        b.iter().map(|i| i.channel.as_str()).collect::<Vec<_>>(),
        vec!["2", "3"],
        "a channel added after the swap journals to the new file"
    );
    assert!(!layers.borrow().contains_key("3"));
    let _ = std::fs::remove_dir_all(dir);
}

// ---- ADR 0149: checkpoint lifecycle (scheduling, validation, history, refusal fallback) ----

fn designed() -> crate::recovery::ResolvedDeclaration {
    crate::recovery::ResolvedDeclaration {
        declaration: crate::recovery::Declaration::parse(json!({"recovery":"checkpoint"})).unwrap(),
        source: crate::recovery::DeclarationSource::Manifest,
        graphic_name: "Designed".into(),
    }
}

/// A committed Designed load on `layer` under the active page `conn`.
fn designed_load(s: &mut ChannelState, conn: ConnId, layer: u32) -> Dispatched {
    let d = s
        .dispatch_with_recovery(
            Command::Load {
                layer,
                graphic_url: "/library/x/g.ograf.json".into(),
                data: Some(json!({"value": 0})),
                cued: false,
            },
            designed(),
        )
        .unwrap()
        .0;
    s.page(conn, result(&d, d.seq, None));
    d
}

/// A committed update on `layer`; returns its seq.
fn committed_update(
    s: &mut ChannelState,
    conn: ConnId,
    d: &Dispatched,
    layer: u32,
    value: u64,
) -> u64 {
    let seq = s
        .dispatch(Command::Update {
            target: Target::Layer(layer),
            data: json!({"value": value}),
            skip_animation: false,
        })
        .unwrap()
        .0
        .seq;
    s.page(conn, result(d, seq, None));
    seq
}

fn cut(d: &Dispatched, frontier_seq: u64, cut_ts: crate::time::Ts, n: u64) -> HostUp {
    HostUp::CheckpointResult {
        instance_id: d.instance_id.clone(),
        generation: d.generation,
        frontier_seq,
        cut_ts,
        state: json!({"n": n}),
    }
}

fn snapshots(out: &Out) -> Vec<(ConnId, Snapshot)> {
    out.sends
        .iter()
        .filter_map(|(c, m)| match m {
            HostDown::Snapshot(s) => Some((*c, (**s).clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn checkpoint_frontier_must_be_a_settled_action_of_that_instance() {
    let mut s = ch();
    active(&mut s, 1);
    let a = designed_load(&mut s, 1, 10);
    let b = designed_load(&mut s, 1, 20);
    let ua = committed_update(&mut s, 1, &a, 10, 1);
    let ub = committed_update(&mut s, 1, &b, 20, 1);
    let pending = s
        .dispatch(Command::Update {
            target: Target::Layer(10),
            data: json!({"value": 2}),
            skip_animation: false,
        })
        .unwrap()
        .0
        .seq;
    let after_pending = committed_update(&mut s, 1, &a, 10, 3);
    let now = s.now();
    // A seq borrowed from another layer is not this instance's frontier.
    assert!(s.page(1, cut(&a, ub, now.clone(), 1)).log.is_empty());
    // A cut at a later action while a lower call of this instance is still pending would
    // duplicate or lose that call's effects: not settled.
    assert!(
        s.page(1, cut(&a, after_pending, now.clone(), 2))
            .log
            .is_empty()
    );
    // Once the lower call commits, the same cut is a settled frontier.
    s.page(1, result(&a, pending, None));
    assert_eq!(
        s.page(1, cut(&a, after_pending, now.clone(), 2)).log.len(),
        1
    );
    // A cut taken before the load, or an unbounded state, is refused.
    let early = crate::time::Ts {
        utc_us: 0,
        ..now.clone()
    };
    assert!(s.page(1, cut(&a, ua, early, 3)).log.is_empty());
    let huge = HostUp::CheckpointResult {
        instance_id: a.instance_id.clone(),
        generation: a.generation,
        frontier_seq: ua,
        cut_ts: now.clone(),
        state: json!({"blob": "x".repeat(CHECKPOINT_STATE_MAX_BYTES + 1)}),
    };
    assert!(s.page(1, huge).log.is_empty());
    // A mirror's cut is never recorded.
    s.register(2, false, &reg(Role::Preview, None, None))
        .unwrap();
    assert!(s.page(2, cut(&a, ua, now.clone(), 4)).log.is_empty());
    // The settled update of this instance is; so is the load itself.
    assert_eq!(s.page(1, cut(&a, ua, now.clone(), 5)).log.len(), 1);
    assert_eq!(s.page(1, cut(&b, b.seq, now, 6)).log.len(), 1);
    let snap = s.snapshot();
    assert_eq!(snap.layers[0].checkpoint.as_ref().unwrap().frontier_seq, ua);
    assert_eq!(
        snap.layers[1].checkpoint.as_ref().unwrap().frontier_seq,
        b.seq
    );
    assert_eq!(
        snap.layers[1].journal.len(),
        1,
        "the tail after the load frontier"
    );
}

#[test]
fn refused_checkpoint_falls_back_to_the_older_cut_then_the_load_frontier_for_that_page_only() {
    let mut s = ch();
    active(&mut s, 1);
    let d = designed_load(&mut s, 1, 10);
    let u1 = committed_update(&mut s, 1, &d, 10, 1);
    let u2 = committed_update(&mut s, 1, &d, 10, 2);
    let u3 = committed_update(&mut s, 1, &d, 10, 3);
    for (n, f) in [u1, u2, u3].into_iter().enumerate() {
        assert_eq!(s.page(1, cut(&d, f, s.now(), n as u64)).log.len(), 1);
    }
    let live = committed_update(&mut s, 1, &d, 10, 4);
    // History keeps the newest two cuts; a snapshot carries the newest.
    let fed = s
        .register(2, false, &reg(Role::Preview, None, None))
        .unwrap();
    assert_eq!(fed.layers[0].checkpoint.as_ref().unwrap().frontier_seq, u3);
    assert_eq!(
        fed.layers[0].checkpoint.as_ref().unwrap().state,
        json!({"n": 2})
    );
    s.register(3, false, &reg(Role::Preview, None, None))
        .unwrap();
    let refusal = |frontier_seq: u64| HostUp::CheckpointRefused {
        instance_id: d.instance_id.clone(),
        generation: d.generation,
        frontier_seq,
        reason_code: "restore_refused".into(),
    };
    // A forged report (a frontier that page was not fed) changes nothing.
    assert!(snapshots(&s.page(2, refusal(u1))).is_empty());
    assert!(
        snapshots(&s.page(1, refusal(u3))).is_empty(),
        "the authoritative page was fed no snapshot"
    );
    assert_eq!(s.counters.checkpoint_discarded, 0);
    // The refused newest cut is replaced by the older one, at the SAME snapshot cut (live seqs stay live).
    let out = s.page(2, refusal(u3));
    let sent = snapshots(&out);
    let [(to, snap)] = sent.as_slice() else {
        panic!("one replacement snapshot");
    };
    assert_eq!(*to, 2);
    assert_eq!(snap.last_seq, fed.last_seq);
    assert_eq!(snap.layers[0].checkpoint.as_ref().unwrap().frontier_seq, u2);
    assert_eq!(
        snap.layers[0]
            .journal
            .iter()
            .map(|e| e.seq)
            .collect::<Vec<_>>(),
        vec![u3, live]
    );
    assert_eq!(s.counters.checkpoint_discarded, 1);
    // Repeating the same refusal is counted once per target restore.
    assert!(snapshots(&s.page(2, refusal(u3))).is_empty());
    assert_eq!(s.counters.checkpoint_discarded, 1);
    // Then the load frontier: a timed full replay with no checkpoint.
    let out = s.page(2, refusal(u2));
    let sent = snapshots(&out);
    let [(_, snap)] = sent.as_slice() else {
        panic!("one replacement snapshot");
    };
    assert!(snap.layers[0].checkpoint.is_none());
    assert_eq!(
        snap.layers[0]
            .journal
            .iter()
            .map(|e| e.seq)
            .collect::<Vec<_>>(),
        vec![u1, u2, u3, live]
    );
    assert_eq!(s.counters.checkpoint_discarded, 2);
    let page = s.pages().into_iter().find(|p| p.conn_id == 2).unwrap();
    assert_eq!(
        page.recovery[0].fidelity,
        crate::recovery::Fidelity::ReplayedTimed
    );
    // Nothing older remains: a further report is logged, not acted on.
    assert!(snapshots(&s.page(2, refusal(u2))).is_empty());
    assert_eq!(s.counters.checkpoint_discarded, 2);
    // The other page's stored cuts and the global history are untouched.
    assert_eq!(
        s.register(4, false, &reg(Role::Preview, None, None))
            .unwrap()
            .layers[0]
            .checkpoint
            .as_ref()
            .unwrap()
            .frontier_seq,
        u3
    );
    assert!(s.page(3, refusal(u3)).sends.len() == 1);
}

#[test]
fn checkpoints_are_requested_every_ten_seconds_or_hundred_actions_and_coalesced() {
    use std::time::{Duration, Instant};
    let mut s = ch();
    active(&mut s, 1);
    let t0 = Instant::now();
    let d = designed_load(&mut s, 1, 10);
    let plain = load(&mut s, 20);
    s.page(1, result(&plain, plain.seq, None));
    let requests = |out: &Out| {
        out.sends
            .iter()
            .filter(|(_, m)| matches!(m, HostDown::Checkpoint { .. }))
            .count()
    };
    assert_eq!(
        requests(&s.schedule_checkpoints(t0 + Duration::from_secs(9))),
        0
    );
    let out = s.schedule_checkpoints(t0 + Duration::from_secs(11));
    assert_eq!(requests(&out), 1, "declared instance only");
    assert!(
        matches!(&out.sends[0].1, HostDown::Checkpoint { instance_id, .. } if *instance_id == d.instance_id)
    );
    assert_eq!(
        requests(&s.schedule_checkpoints(t0 + Duration::from_secs(12))),
        0,
        "coalesced"
    );
    assert_eq!(
        requests(&s.schedule_checkpoints(t0 + Duration::from_secs(22))),
        1,
        "re-asked at the next interval"
    );
    s.page(1, cut(&d, d.seq, s.now(), 1));
    assert_eq!(
        requests(&s.schedule_checkpoints(t0 + Duration::from_secs(23))),
        0
    );
    for n in 0..99 {
        committed_update(&mut s, 1, &d, 10, n);
    }
    assert_eq!(
        requests(&s.schedule_checkpoints(t0 + Duration::from_secs(24))),
        0,
        "99 actions since the cut"
    );
    committed_update(&mut s, 1, &d, 10, 99);
    assert_eq!(
        requests(&s.schedule_checkpoints(t0 + Duration::from_secs(24))),
        1,
        "100 actions since the cut"
    );
    // No authoritative page: nothing is asked.
    s.unregister(1);
    assert_eq!(
        requests(&s.schedule_checkpoints(t0 + Duration::from_secs(60))),
        0
    );
}

#[test]
fn checkpoint_history_survives_an_engine_restart_with_the_older_cut() {
    let dir = std::env::temp_dir().join(format!("np-onair-cp-{}", crate::new_token()));
    let path = dir.join("shows/dev.onair.jsonl");
    let (log, thread) = onair::OnAirLog::open(&path).unwrap();
    let mut t = ch();
    active(&mut t, 1);
    let mut all = vec![];
    let (d, o) = t
        .dispatch_with_recovery(
            Command::Load {
                layer: 10,
                graphic_url: "/library/x/g.ograf.json".into(),
                data: Some(json!({"value": 0})),
                cued: false,
            },
            designed(),
        )
        .unwrap();
    all.extend(o.log);
    all.extend(t.page(1, result(&d, d.seq, None)).log);
    let mut seqs = vec![];
    for n in 1..=3u64 {
        let (u, o) = t
            .dispatch(Command::Update {
                target: Target::Layer(10),
                data: json!({"value": n}),
                skip_animation: false,
            })
            .unwrap();
        all.extend(o.log);
        all.extend(t.page(1, result(&d, u.seq, None)).log);
        all.extend(t.page(1, cut(&d, u.seq, t.now(), n)).log);
        seqs.push(u.seq);
    }
    for r in all {
        log.append(r);
    }
    drop(log);
    thread.join().unwrap();
    let back = onair::read(&path).unwrap();
    assert_eq!(back[0].checkpoint.as_ref().unwrap().frontier_seq, seqs[2]);
    assert_eq!(
        back[0]
            .older_checkpoints
            .iter()
            .map(|c| c.frontier_seq)
            .collect::<Vec<_>>(),
        vec![seqs[1]]
    );
    // A new engine run seeds both cuts: a refusal of the newest falls back to the older one.
    let mut s = ChannelState::new("1", TimeSource::with_run("run-b".into()));
    s.seed(back.into_iter().map(|i| (i, designed())).collect());
    let fed = s
        .register(2, false, &reg(Role::Preview, None, None))
        .unwrap();
    assert_eq!(
        fed.layers[0].checkpoint.as_ref().unwrap().frontier_seq,
        seqs[2]
    );
    let out = s.page(
        2,
        HostUp::CheckpointRefused {
            instance_id: d.instance_id.clone(),
            generation: d.generation,
            frontier_seq: seqs[2],
            reason_code: "restore_failed".into(),
        },
    );
    assert_eq!(
        snapshots(&out)[0].1.layers[0]
            .checkpoint
            .as_ref()
            .unwrap()
            .frontier_seq,
        seqs[1]
    );
    let _ = std::fs::remove_dir_all(dir);
}
