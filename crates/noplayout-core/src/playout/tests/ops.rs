//! Decisions 6, 7, 12: cue, TAKE, TAKE & ADVANCE, NEXT STEP, OUT, CLEAR, held/not-running
//! channels, the reserved layer. Every refusal asserts nothing was sent (`last_seq` unchanged).

use super::rig::*;
use crate::hostbus::state::Phase;
use crate::hostbus::wire::Method;
use crate::playout::*;
use crate::show::{Edit, Group, Position, Target};
use serde_json::json;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread")]
async fn cue_preloads_recue_is_a_noop_and_a_different_item_replaces_the_preload() {
    let rig = Rig::start(RigOptions::default()).await;
    let a = rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    let b = rig.add("Matchup", &hash('b'), "1", 3, json!({})).await;
    let cue = rig.handle.cue(a).await.unwrap();
    assert!(cue.preloaded && cue.load.is_some());
    assert_eq!((cue.channel.as_str(), cue.layer), ("1", 1));
    rig.settle().await;
    assert_eq!(rig.page("1").methods(), vec![Method::Load]);
    let cued = rig.cued("1").await.unwrap();
    assert_eq!((cued.layer, cued.phase), (1, Phase::Loaded));
    assert_eq!(
        cued.origin.as_ref().map(|o| o.name.as_str()),
        Some("Scorebug")
    );
    // Same item, unchanged: nothing is sent, the selection stays.
    let seq = rig.last_seq("1").await;
    let again = rig.handle.cue(a).await.unwrap();
    assert!(!again.preloaded && again.load.is_none());
    assert_eq!(rig.last_seq("1").await, seq);
    // Another item on the same channel: the slot's preload is disposed, then the new load.
    rig.handle.cue(b).await.unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").methods(),
        vec![Method::Load, Method::Dispose, Method::Load]
    );
    assert_eq!(rig.cued("1").await.unwrap().layer, 3);
    let snap = rig.handle.snapshot().await.unwrap();
    assert_eq!(snap.selected, Some(b));
    assert_eq!(snap.channels["1"].cued.as_ref().unwrap().name, "Matchup");
    assert_eq!(snap.channels["1"].renderer, RendererState::Active);
    let tally = snap.tally.iter().find(|t| t.item_id == b).unwrap();
    assert_eq!(tally.cued, vec!["1".to_string()]);
    assert!(tally.on_air.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn take_uses_the_preload_updates_changed_data_first_or_loads_when_nothing_is_cued() {
    let rig = Rig::start(RigOptions::default()).await;
    let a = rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    // 1. With a preload and unchanged data: Play{Cued} alone.
    rig.handle.cue(a).await.unwrap();
    rig.settle().await;
    let take = rig.handle.take(Selector::Selected).await.unwrap();
    assert!(take.from_preload);
    assert_eq!(take.selected, Some(a), "D-007: the selection stays");
    rig.settle().await;
    assert_eq!(
        rig.page("1").methods(),
        vec![Method::Load, Method::PlayAction]
    );
    let on = rig.on_layer("1", 1).await.unwrap();
    assert_eq!((on.phase, on.current_step), (Phase::Loaded, Some(0)));
    assert!(
        rig.cued("1").await.is_none(),
        "the slot is empty after TAKE"
    );
    let r = take.play.result.await.unwrap();
    assert_eq!((r.status_code, r.current_step), (200, Some(0)));
    // 2. Re-take of an item on air: a fresh preload, then Play replaces the instance.
    rig.handle.cue(a).await.unwrap();
    rig.handle
        .edit_data(a, "homeScore", Some(json!(2)))
        .await
        .unwrap();
    rig.settle().await;
    let before = rig.on_layer("1", 1).await.unwrap().instance_id;
    let take = rig
        .handle
        .take(Selector::Item { item_id: a })
        .await
        .unwrap();
    assert!(take.from_preload);
    rig.settle().await;
    let methods = rig.page("1").methods();
    // Load (cue), Update (data changed since preload), Play: Update strictly before Play.
    assert_eq!(
        &methods[2..],
        &[Method::Load, Method::UpdateAction, Method::PlayAction]
    );
    let actions = rig.page("1").state().actions.clone();
    let update = actions
        .iter()
        .find(|x| x.method == Method::UpdateAction)
        .unwrap();
    let play = actions
        .iter()
        .rfind(|x| x.method == Method::PlayAction)
        .unwrap();
    assert!(update.seq < play.seq);
    assert_eq!(update.params["data"], json!({"homeScore": 2}));
    assert_eq!(update.params["skipAnimation"], true);
    let after = rig.on_layer("1", 1).await.unwrap();
    assert_ne!(
        after.instance_id, before,
        "a new instance replaced the old one"
    );
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data,
        json!({"homeScore": 2})
    );
    assert_eq!(
        rig.layers("1").await.len(),
        1,
        "the replaced instance is gone"
    );
    // 3. No preload: Load{cued} then Play{Cued}.
    let b = rig.add("Matchup", &hash('b'), "1", 3, json!({})).await;
    let take = rig
        .handle
        .take(Selector::Item { item_id: b })
        .await
        .unwrap();
    assert!(!take.from_preload);
    rig.settle().await;
    let methods = rig.page("1").methods();
    assert_eq!(
        &methods[methods.len() - 2..],
        &[Method::Load, Method::PlayAction]
    );
    assert_eq!(rig.on_layer("1", 3).await.unwrap().current_step, Some(0));
    let snap = rig.handle.snapshot().await.unwrap();
    let on_air: Vec<(u32, &str)> = snap.channels["1"]
        .on_air
        .iter()
        .map(|e| (e.layer, e.label.as_str()))
        .collect();
    assert_eq!(on_air, vec![(1, "1 Scorebug"), (3, "2 Matchup")]);
    // A Take ID selector and a channel selector (nothing cued) are refusals with nothing sent.
    let seq = rig.last_seq("1").await;
    let e = rig
        .handle
        .take(Selector::Channel {
            channel: "1".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);
    assert_eq!(e.message, "Nothing is cued on Channel 1.");
    let e = rig
        .handle
        .take(Selector::TakeId { take_id: 47 })
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotFound, "No item 47 in this show")
    );
    assert_eq!(rig.last_seq("1").await, seq);
}

#[tokio::test(flavor = "multi_thread")]
async fn take_and_advance_cues_the_next_item_across_a_group_end_and_reports_the_last_item() {
    let rig = Rig::start(RigOptions::default()).await;
    let g1 = Group {
        id: Uuid::now_v7(),
        name: "Pregame".into(),
        collapsed: false,
    };
    let g2 = Group {
        id: Uuid::now_v7(),
        name: "1st Half".into(),
        collapsed: false,
    };
    rig.handle
        .edit(Edit::AddGroup { group: g1.clone() })
        .await
        .unwrap();
    rig.handle
        .edit(Edit::AddGroup { group: g2.clone() })
        .await
        .unwrap();
    let add = |g: Uuid, name: &'static str, layer: u32| {
        let h = rig.handle.clone();
        async move {
            h.edit(Edit::Add {
                items: vec![Rig::draft(name, &hash('b'), "1", layer, json!({}))],
                position: Position::end(Some(g)),
                rule: crate::show::AssignmentRule::HighestPlusOne,
            })
            .await
            .unwrap()
            .inserted_items[0]
        }
    };
    let a = add(g1.id, "Sponsor", 1).await;
    let b = add(g2.id, "Matchup", 2).await;
    let c = add(g2.id, "Lineups", 3).await;
    rig.handle.cue(a).await.unwrap();
    let out = rig
        .handle
        .take_and_advance(Selector::Selected)
        .await
        .unwrap();
    assert_eq!(out.take.item_id, a);
    assert_eq!(
        out.advanced.unwrap(),
        b,
        "into the next group at a group's end"
    );
    rig.settle().await;
    assert_eq!(rig.handle.snapshot().await.unwrap().selected, Some(b));
    assert_eq!(rig.cued("1").await.unwrap().layer, 2);
    let out = rig
        .handle
        .take_and_advance(Selector::Selected)
        .await
        .unwrap();
    assert_eq!(out.advanced.unwrap(), c);
    let out = rig
        .handle
        .take_and_advance(Selector::Selected)
        .await
        .unwrap();
    assert_eq!(out.take.item_id, c, "the take still happens");
    let e = out.advanced.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::Conflict, "This is the last item.")
    );
    rig.settle().await;
    assert!(rig.on_layer("1", 3).await.is_some());
    // The General setting makes plain TAKE advance too (UI.md §2.3).
    rig.handle
        .set_options(PlayoutOptions {
            open_last_show: true,
            after_take_select_next: true,
        })
        .await;
    rig.handle.cue(a).await.unwrap();
    let take = rig.handle.take(Selector::Selected).await.unwrap();
    assert_eq!(take.selected, Some(b));
}

#[tokio::test(flavor = "multi_thread")]
async fn next_step_and_out_act_on_the_selected_or_last_taken_item_and_refuse_the_last_step() {
    let rig = Rig::start(RigOptions::default()).await;
    let m = rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    let t = rig.add("Ticker", &hash('c'), "2", 5, json!({})).await;
    let e = rig.handle.next_step(None).await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotOnAir, "Nothing is on air.")
    );
    assert_eq!(
        rig.handle.out(None).await.unwrap_err().kind,
        ErrorKind::NotOnAir
    );
    rig.handle.cue(m).await.unwrap();
    rig.handle.take(Selector::Selected).await.unwrap();
    rig.handle.cue(t).await.unwrap();
    rig.handle.take(Selector::Selected).await.unwrap();
    rig.settle().await;
    // Selected = ticker (on air on channel 2): NEXT STEP goes there, forever (stepCount -1).
    for n in 1..=5u64 {
        let o = rig.handle.next_step(None).await.unwrap();
        assert_eq!(o.channel, "2");
        rig.settle().await;
        assert_eq!(rig.on_layer("2", 5).await.unwrap().current_step, Some(n));
    }
    // Select the matchup (cue it again): NEXT STEP acts on its on-air instance; step 1 is last.
    rig.handle.cue(m).await.unwrap();
    rig.settle().await;
    let o = rig.handle.next_step(None).await.unwrap();
    assert_eq!((o.channel.as_str(), o.dispatched.seq > 0), ("1", true));
    rig.settle().await;
    assert_eq!(rig.on_layer("1", 2).await.unwrap().current_step, Some(1));
    let seq = rig.last_seq("1").await;
    let e = rig.handle.next_step(None).await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::Conflict, "This is the last step.")
    );
    assert_eq!(rig.last_seq("1").await, seq, "nothing sent");
    // OUT on the selected item: stop, then dispose once the result lands.
    rig.handle.out(None).await.unwrap();
    rig.settle().await;
    assert!(
        rig.wait_gone("1", 2).await,
        "disposed after the stop's result"
    );
    let methods = rig.page("1").methods();
    assert_eq!(
        &methods[methods.len() - 2..],
        &[Method::StopAction, Method::Dispose]
    );
    assert!(
        rig.cued("1").await.is_some(),
        "the fresh preload stays cued"
    );
    // Nothing selected on air any more: OUT falls back to the most recently taken (ticker).
    rig.handle.out(None).await.unwrap();
    rig.settle().await;
    assert!(rig.wait_gone("2", 5).await);
}

#[tokio::test(start_paused = true)]
async fn out_disposes_after_five_seconds_when_the_stop_never_resolves() {
    let rig = Rig::start(RigOptions::default()).await;
    let m = rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    rig.handle.cue(m).await.unwrap();
    rig.handle.take(Selector::Selected).await.unwrap();
    rig.settle().await;
    rig.page("1").state().hold_stops = true;
    rig.handle.out(None).await.unwrap();
    rig.settle().await;
    tokio::time::sleep(OUT_DISPOSE_FALLBACK / 2).await;
    rig.settle().await;
    assert!(
        rig.on_layer("1", 2).await.is_some(),
        "still on air before the fallback"
    );
    tokio::time::sleep(OUT_DISPOSE_FALLBACK).await;
    rig.settle().await;
    assert!(
        rig.on_layer("1", 2).await.is_none(),
        "disposed by the 5 s fallback"
    );
    assert_eq!(rig.page("1").methods().last(), Some(&Method::Dispose));
}

#[tokio::test(start_paused = true)]
async fn out_fallback_disposes_from_retained_bus_during_restart() {
    let rig = Rig::start(RigOptions::default()).await;
    let m = rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    rig.handle.cue(m).await.unwrap();
    rig.handle.take(Selector::Selected).await.unwrap();
    rig.settle().await;
    rig.page("1").state().hold_stops = true;
    rig.handle.out(None).await.unwrap();
    rig.settle().await;
    // Lifecycle has removed the running sender, but retains the bus for replay.
    rig.gate.stop("1");
    tokio::time::sleep(OUT_DISPOSE_FALLBACK * 2).await;
    rig.settle().await;
    assert!(
        rig.on_layer("1", 2).await.is_none(),
        "OUT'd instance must not survive on the retained bus and replay after restart"
    );
    rig.gate.stopped.lock().unwrap().remove("1");
    assert!(rig.on_layer("1", 2).await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn clear_layer_and_clear_all_cut_at_once_and_leave_the_test_pattern() {
    let rig = Rig::start(RigOptions::default()).await;
    let a = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let b = rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    let c = rig.add("Ticker", &hash('c'), "2", 5, json!({})).await;
    for i in [a, b, c] {
        rig.handle
            .take(Selector::Item { item_id: i })
            .await
            .unwrap();
    }
    rig.test_pattern_on("1").await;
    rig.settle().await;
    assert_eq!(rig.layers("1").await.len(), 3);
    // CLEAR LAYER on the selected item's layer: stop(skipAnimation) + dispose, no waiting.
    rig.handle.cue(b).await.unwrap();
    let out = rig.handle.clear_layer(None).await.unwrap();
    assert_eq!(out.len(), 2);
    rig.settle().await;
    assert!(rig.on_layer("1", 2).await.is_none());
    let actions = rig.page("1").state().actions.clone();
    let stop = actions
        .iter()
        .rfind(|x| x.method == Method::StopAction)
        .unwrap();
    assert_eq!(stop.params["skipAnimation"], true);
    // Explicit channel + layer with nothing there.
    let e = rig
        .handle
        .clear_layer(Some(("2".into(), 7)))
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotOnAir);
    assert_eq!(e.message, "Nothing is on air on Channel 2 · Layer 7.");
    // CLEAR ALL: every channel, layer 999 untouched, preloads untouched.
    let out = rig.handle.clear_all().await.unwrap();
    assert_eq!(out.actions.len(), 4, "two instances × (stop + dispose)");
    assert!(out.failed.is_empty());
    rig.settle().await;
    let on1 = rig.layers("1").await;
    assert_eq!(
        on1.iter()
            .filter(|i| !i.cued)
            .map(|i| i.layer)
            .collect::<Vec<_>>(),
        vec![999]
    );
    assert!(
        on1.iter().any(|i| i.cued),
        "the preload of the selected item stays"
    );
    assert!(rig.layers("2").await.iter().all(|i| i.cued));
    let snap = rig.handle.snapshot().await.unwrap();
    assert!(
        snap.channels["1"].on_air.is_empty(),
        "999 is not an on-air entry"
    );
    assert!(rig.handle.clear_all().await.unwrap().actions.is_empty());
}

// Adopted from review-r3/i6-probes/review_i6_sibling_probe.rs.
#[tokio::test(flavor = "multi_thread")]
async fn new_show_during_restart_disposes_the_old_show_preload() {
    let rig = Rig::start(RigOptions::default()).await;
    let item = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle.cue(item).await.unwrap();
    rig.settle().await;
    assert!(rig.cued("1").await.is_some());
    rig.gate.stop("1");
    rig.handle.new_show("Other").await.unwrap();
    rig.settle().await;
    assert!(rig.cued("1").await.is_none());
    rig.gate.stopped.lock().unwrap().remove("1");
    assert!(rig.cued("1").await.is_none());
    assert!(
        rig.handle.snapshot().await.unwrap().channels["1"]
            .cued
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn clear_all_during_restart_disposes_retained_layers() {
    let rig = Rig::start(RigOptions::default()).await;
    let item = rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    rig.handle.cue(item).await.unwrap();
    rig.handle.take(Selector::Selected).await.unwrap();
    rig.test_pattern_on("1").await;
    rig.settle().await;
    assert!(rig.on_layer("1", 2).await.is_some());
    let before = rig.page("1").methods().len();
    rig.gate.stop("1");
    let out = rig.handle.clear_all().await.unwrap();
    assert!(out.failed.is_empty());
    assert_eq!(out.actions.len(), 1, "Dispose only; Stop stays gated");
    rig.settle().await;
    assert!(rig.on_layer("1", 2).await.is_none());
    assert!(rig.layers("1").await.iter().any(|i| i.layer == 999));
    assert_eq!(&rig.page("1").methods()[before..], &[Method::Dispose]);
    rig.gate.stopped.lock().unwrap().remove("1");
    assert!(rig.on_layer("1", 2).await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn cue_elsewhere_during_restart_disposes_the_retained_old_preload() {
    let rig = Rig::start(RigOptions::default()).await;
    let item = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle.cue(item).await.unwrap();
    rig.settle().await;
    assert!(rig.cued("1").await.is_some());
    rig.gate.stop("1");
    rig.handle
        .takeid_cue(
            rig.take_id(item).await,
            Some(Target {
                channel_id: "2".into(),
                layer: 1,
            }),
        )
        .await
        .unwrap();
    rig.settle().await;
    assert!(rig.cued("1").await.is_none());
    assert!(rig.cued("2").await.is_some());
    rig.gate.stopped.lock().unwrap().remove("1");
    assert!(rig.cued("1").await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_reserved_layer_is_refused_for_items_overrides_and_instances() {
    let rig = Rig::start(RigOptions::default()).await;
    let a = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let e = rig
        .handle
        .edit(Edit::SetTarget {
            item_id: a,
            target: Target {
                channel_id: "1".into(),
                layer: 999,
            },
        })
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Invalid);
    assert_eq!(e.fields[0].message, "Use a layer from 1 to 998.");
    let n = rig.take_id(a).await;
    let seq = rig.last_seq("1").await;
    let e = rig
        .handle
        .takeid_cue(
            n,
            Some(Target {
                channel_id: "1".into(),
                layer: 999,
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (
            ErrorKind::Invalid,
            "Layer 999 is reserved for the test pattern."
        )
    );
    let e = rig
        .handle
        .instance_load("1", 999, &hash('a'), None)
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Invalid);
    rig.test_pattern_on("1").await;
    let e = rig
        .handle
        .instance_clear("1", Some(999), None)
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Invalid);
    assert_eq!(
        rig.last_seq("1").await,
        seq + 1,
        "only the test pattern's own load was sent"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn held_and_stopped_channels_refuse_and_a_missing_renderer_still_journals() {
    let rig = Rig::start(RigOptions {
        channels: vec!["1", "2", "3"],
        program_pages: vec!["1"],
        ..RigOptions::default()
    })
    .await;
    let a = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let b = rig.add("Matchup", &hash('b'), "2", 2, json!({})).await;
    let c = rig.add("Ticker", &hash('c'), "3", 3, json!({})).await;
    let d = rig.add("Other", &hash('b'), "4", 1, json!({})).await;
    // Held: kind Held, nothing sent.
    rig.gate.hold("1", true);
    let seq = rig.last_seq("1").await;
    let e = rig.handle.cue(a).await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (
            ErrorKind::Held,
            // m4-wording §5.2 / W1: no name in Health for this channel → the "Channel 1" fallback.
            "Settings for Channel 1 are being applied. Try again in a moment."
        )
    );
    assert_eq!(rig.last_seq("1").await, seq);
    rig.gate.hold("1", false);
    rig.handle.cue(a).await.unwrap();
    // Not running (retained actor, no processes) and a channel the bus never had.
    rig.gate.stop("3");
    let e = rig.handle.cue(c).await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotFound, "Channel 3 isn't running.")
    );
    let e = rig.handle.cue(d).await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotFound, "Channel 4 isn't running.")
    );
    // Channel 2 runs with no active renderer: the op lands in the journal, result says so.
    let take = rig
        .handle
        .take(Selector::Item { item_id: b })
        .await
        .unwrap();
    assert_eq!(take.play.renderer, RendererState::Restarting);
    rig.settle().await;
    let on = rig.on_layer("2", 2).await.unwrap();
    assert_eq!(on.phase, Phase::Loading, "no page answered");
    assert_eq!(rig.last_seq("2").await, 2);
    let snap = rig.handle.snapshot().await.unwrap();
    assert_eq!(snap.channels["2"].renderer, RendererState::Restarting);
    assert_eq!(snap.channels["2"].on_air[0].label, "2 Matchup");
}
