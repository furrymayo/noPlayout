//! Linked-field acceptance, using the real actor and host-bus fake page.
use super::rig::*;
use crate::hostbus::wire::Method;
use crate::playout::*;
use crate::show::{Edit, ItemLink, Position, Show};
use noplayout_datasource::LinkFormat;
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

#[path = "links_preset.rs"]
pub(crate) mod preset;
#[path = "links_refused.rs"]
mod refused;

fn linked_graphics() -> Arc<MapGraphics> {
    let graphics = Arc::new(MapGraphics::default());
    graphics.add(
        &hash('a'),
        json!({"id": "scorebug", "schema": {"properties": {
            "score": {"type": "integer"}, "clock": {"type": "string"},
            "possession": {"type": "string", "label": "Possession", "enum": ["home", "away"], "gddOptions": {"labels": {"home": "HOME", "away": "AWAY"}}}
        }}}),
    );
    graphics
}

async fn linked_rig() -> (Rig, Uuid) {
    let rig = Rig::start(RigOptions {
        graphics: Some(linked_graphics()),
        ..RigOptions::default()
    })
    .await;
    let score = rig
        .handle
        .variable_create(
            serde_json::from_value(json!({"name": "Score", "type": "number", "start": 0})).unwrap(),
        )
        .await
        .unwrap()
        .id;
    let clock = rig.handle.variable_create(serde_json::from_value(json!({"name": "Clock", "type": "clock", "direction": "down", "resetValuesMs": [30000], "tenthsUnderMinute": true})).unwrap()).await.unwrap().id;
    let text = rig
        .handle
        .variable_create(
            serde_json::from_value(json!({"name": "Period", "type": "text", "start": "5TH"}))
                .unwrap(),
        )
        .await
        .unwrap()
        .id;
    let mut doc = Show::from_json(include_str!(
        "../../../../../fixtures/test-shows/basketball.show.json"
    ))
    .unwrap();
    let mut item = Arc::unwrap_or_clone(doc.items.remove(0));
    item.id = Uuid::now_v7();
    item.graphic.version_hash = hash('a');
    item.target.channel_id = "1".into();
    item.target.layer = 1;
    item.data = json!({"score": -1, "clock": "typed", "possession": "away"})
        .as_object()
        .unwrap()
        .clone();
    item.links = [
        (
            "score".into(),
            ItemLink {
                variable_id: score,
                format: LinkFormat::Identity,
            },
        ),
        (
            "clock".into(),
            ItemLink {
                variable_id: clock,
                format: LinkFormat::MssTenths,
            },
        ),
        (
            "possession".into(),
            ItemLink {
                variable_id: text,
                format: LinkFormat::MatchChoice,
            },
        ),
    ]
    .into();
    let id = item.id;
    rig.handle
        .edit(Edit::Insert {
            items: vec![item],
            position: Position::end(None),
        })
        .await
        .unwrap();
    (rig, id)
}

#[tokio::test]
async fn off_air_variable_take_and_stale_cue_use_effective_values_without_recue() {
    let (rig, id) = linked_rig().await;
    rig.handle.variable_add("score", 2).await.unwrap();
    rig.handle.variable_start("clock").await.unwrap();
    let cue = rig.handle.cue(id).await.unwrap();
    assert!(cue.preloaded);
    tokio::time::sleep(std::time::Duration::from_millis(160)).await;
    assert!(
        !rig.handle.cue(id).await.unwrap().preloaded,
        "running clock isn't a definition change"
    );
    rig.handle.variable_add("score", 2).await.unwrap();
    let take = rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    assert!(take.from_preload);
    rig.settle().await;
    let page = rig.page("1");
    assert_eq!(page.instance_on(1).unwrap().data["score"], 4);
    let state = page.state();
    let load = state
        .actions
        .iter()
        .find(|a| a.method == Method::Load)
        .unwrap();
    assert_eq!(load.params["data"]["score"], 2);
    let update = state
        .actions
        .iter()
        .find(|a| a.method == Method::UpdateAction)
        .unwrap();
    let play = state
        .actions
        .iter()
        .find(|a| a.method == Method::PlayAction)
        .unwrap();
    assert!(update.seq < play.seq);
    assert_ne!(update.params["data"]["clock"], "typed");
}

#[tokio::test]
async fn match_choice_warning_is_in_health_and_keeps_typed_value() {
    let (rig, id) = linked_rig().await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["possession"],
        "away"
    );
    let health = serde_json::to_value(rig.health.snapshot()).unwrap();
    assert!(health.to_string().contains("no choice matches"), "{health}");
}

#[tokio::test]
async fn variable_push_is_prompt_freeze_is_pending_and_update_now_sends_effective_data() {
    let (rig, id) = linked_rig().await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    rig.handle.variable_add("score", 2).await.unwrap();
    let returned = std::time::Instant::now();
    loop {
        if rig.page("1").instance_on(1).unwrap().data["score"] == 2 {
            break;
        }
        assert!(
            returned.elapsed() <= std::time::Duration::from_millis(117),
            "score missed 117 ms"
        );
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    rig.handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        })
        .await
        .unwrap();
    rig.handle.variable_add("score", 2).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["score"], 2);
    assert!(rig.handle.snapshot().await.unwrap().pending[&id].contains(&"score".into()));
    rig.handle.update_now(id).await.unwrap();
    rig.settle().await;
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["score"], 4);
    rig.handle.variable_add("score", 2).await.unwrap();
    let typed = rig.handle.document().await.unwrap().items[0].data.clone();
    rig.handle.discard_pending(id).await.unwrap();
    assert_eq!(rig.handle.document().await.unwrap().items[0].data, typed);
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["score"], 4);
    assert!(
        !rig.handle
            .snapshot()
            .await
            .unwrap()
            .pending
            .contains_key(&id)
    );
}

/// Real-time test (5.2 s). The clock floor is judged per boundary the observed Updates passed
/// (`assert_no_clock_boundary_skipped`), not against wall time: under CPU starvation the actor
/// ticks later and legitimately sends fewer keys (t_5bb39226, option i approved by Caleb
/// 2026-12-14). The gate's 50 ms cadence is pinned in controlled time by
/// `shared_gate_sends_every_fifty_ms_of_actor_time`. The +20% upper bound, 49 ms gap and
/// per-key value checks are unchanged. Don't reintroduce or widen a wall-time ±20% floor.
#[tokio::test]
async fn shared_gate_bounds_clock_and_score_updates_for_five_real_seconds() {
    use crate::playout::VariableViewData;
    use noplayout_datasource::clock::{ClockDirection, display};
    let (rig, id) = linked_rig().await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    let clock = rig.handle.variable_start("clock").await.unwrap();
    let VariableViewData::Clock {
        value_ms,
        anchor_server_us: Some(anchor),
        ..
    } = clock.data
    else {
        panic!("clock anchor")
    };
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_millis(5_200) {
        rig.handle.variable_add("score", 1).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    rig.settle().await;
    let actions = rig.page("1").state().actions.clone();
    let updates: Vec<_> = actions
        .iter()
        .filter(|a| a.method == Method::UpdateAction)
        .collect();
    // ts comes from the host bus's shared TimeSource at dispatch (UTC-at-start + monotonic
    // elapsed µs, ADR 0047), not from the fake page's receive time or a synthetic test clock.
    let gaps: Vec<_> = updates
        .windows(2)
        .map(|a| a[1].ts.utc_us - a[0].ts.utc_us)
        .collect();
    assert!(
        gaps.iter().all(|gap| *gap >= 49_000),
        "min gap: {:?} us",
        gaps.iter().min()
    );
    let clocks: Vec<_> = updates
        .iter()
        .filter(|a| a.params["data"].get("clock").is_some())
        .collect();
    assert!(
        clocks.len() >= MIN_CLOCK_KEYS,
        "only {} clock keys in 5.2 s",
        clocks.len()
    );
    let span_us = clocks.last().unwrap().ts.utc_us - anchor;
    let ideal = span_us / 100_000;
    // Upper bound only: starvation can never add clock keys. The floor is the boundary check.
    assert!(
        clocks.len() as i64 <= ideal * 12 / 10 + 1,
        "{} clock keys vs {ideal} ideal",
        clocks.len()
    );
    let checked = assert_no_clock_boundary_skipped(&updates, "clock", anchor, value_ms);
    for action in &clocks {
        let value = i128::from(value_ms) * 1000 - i128::from(action.ts.utc_us - anchor);
        assert!(
            [-100_000, 0, 100_000]
                .into_iter()
                .any(|delta| action.params["data"]["clock"]
                    == display((value + delta).max(0), ClockDirection::Down, true)),
            "{} at {}",
            action.params["data"],
            action.ts.utc_us
        );
    }
    println!(
        "gate: {} Updates, {} clock keys / {ideal} wall ideal, {checked} post-boundary Updates checked, minimum gap {} us",
        updates.len(),
        clocks.len(),
        gaps.iter().min().unwrap()
    );
}

/// Non-vacuity floor for the gate tests: 5.2 s of a 10 Hz clock is 52 boundaries. Measured
/// 33-40 at 1-min load 140-169 on 16 CPUs; a gate that stalls every send scores 0-1. This is
/// a coarse liveness check with a finite wall-time assumption, not a cadence measurement:
/// the gate's 50 ms cadence is pinned by the controlled-time test
/// `shared_gate_sends_every_fifty_ms_of_actor_time`.
pub(crate) const MIN_CLOCK_KEYS: usize = 10;

/// The gate tests' clock-loss check, judged against the boundaries the observed Updates
/// passed rather than wall time (t_0f21e604, option i).
///
/// Domain: one on-air instance of one item, a running down clock anchored once and not
/// edited during the observation, and every Update sent by `link_tick` (no Update now or
/// re-push). `link_tick` fires due clock boundaries before it sends, and the actor awaits
/// the host bus (which stamps `ts`) before it can tick again. So once an Update was stamped
/// at or after the boundary that ends the clock value the page last received, the actor's
/// next tick is past that boundary and the next Update must carry the clock key. A
/// clock-less one means score sends went out while an armed clock boundary was skipped or
/// dropped. Zero is terminal: the clock clamps there and stops, so after the page received
/// zero there is no further boundary and score-only Updates owe nothing.
///
/// A starved actor ticks later, which this check accepts. It does not measure cadence: a
/// gate that sends every Update late but always with a fresh clock value passes it, so the
/// gate interval has its own controlled-time test. Returns how many Updates were in the
/// owing position (all checked); a healthy run can legitimately check 0.
pub(crate) fn assert_no_clock_boundary_skipped(
    updates: &[&crate::hostbus::wire::Action],
    key: &str,
    anchor_us: i64,
    value_ms: i64,
) -> usize {
    use noplayout_datasource::clock::decimal_tenths;
    let start_us = i128::from(value_ms) * 1000;
    // A down clock shows k tenths (rounded up) until it reaches (k - 1) tenths. At zero it
    // stops: no boundary follows.
    let boundary_after = |tenths: i128| {
        (tenths > 0).then(|| i128::from(anchor_us) + start_us - (tenths - 1) * 100_000)
    };
    let mut shown = (start_us + 99_999) / 100_000;
    let mut previous: Option<i64> = None;
    let mut checked = 0;
    for update in updates {
        let value = update.params["data"].get(key);
        if let Some(prev) = previous
            && let Some(boundary) = boundary_after(shown)
            && i128::from(prev) >= boundary
        {
            checked += 1;
            assert!(
                value.is_some(),
                "Update seq {} at {} us has no {key}, but the Update before it was stamped at \
                 {prev} us, past the {}-tenths boundary at {boundary} us: a send skipped the clock",
                update.seq,
                update.ts.utc_us,
                shown,
            );
        }
        if let Some(value) = value {
            let text = value.as_str().unwrap_or_default();
            let tenths: i128 = text.replace('.', "").parse().unwrap_or(-1);
            assert_eq!(decimal_tenths(tenths), text, "{key} isn't a tenths display");
            shown = tenths;
        }
        previous = Some(update.ts.utc_us);
    }
    checked
}

/// Controlled-time cadence of the shared gate (t_b53d7229, review t_a4f76860). The gate runs
/// on the actor's Tokio clock, which is paused here, so host load can't move this schedule:
/// it only makes the run take longer. With a score press every 20 ms, keys are always waiting
/// on the gate, so the actor must send exactly once per 50 ms of its own time. The real-time
/// gate tests can't tell a slow gate from a starved actor; this one can. The 50 ms is written
/// out, not read from `LINK_PUSH_MIN_INTERVAL`, so a changed constant fails here.
#[tokio::test(start_paused = true)]
async fn shared_gate_sends_every_fifty_ms_of_actor_time() {
    use std::time::Duration;
    let (rig, id) = linked_rig().await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    // Let the take's own sends and the gate behind them clear.
    tokio::time::sleep(Duration::from_secs(1)).await;
    rig.settle().await;
    let updates = || {
        rig.page("1")
            .state()
            .actions
            .iter()
            .filter(|a| a.method == Method::UpdateAction)
            .count()
    };
    let before = updates();
    let window = Duration::from_millis(2_000);
    let began = tokio::time::Instant::now();
    let mut presses: i64 = 0;
    while began.elapsed() < window {
        rig.handle.variable_add("score", 1).await.unwrap();
        presses += 1;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // The last press (1,980 ms) waits for the 2,000 ms gate; give it time to leave.
    tokio::time::sleep(Duration::from_millis(200)).await;
    rig.settle().await;
    let sent = updates() - before;
    // Sends at 0, 50, ..., 2,000 ms of actor time.
    let expected = 2_000 / 50 + 1;
    assert_eq!(
        sent, expected,
        "{sent} Updates for {presses} presses in 2 s of actor time; a 50 ms gate sends {expected}"
    );
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["score"],
        presses,
        "the last send carries the last press"
    );
    println!("controlled gate: {sent} Updates for {presses} presses in 2 s of actor time");
}

/// Zero is terminal (t_b53d7229, review t_a4f76860): a down clock that reaches zero stops,
/// sends no further clock key, and later score-only Updates owe none. Real product path; the
/// waits only bound a hang. The two final presses come well after zero + 100 ms, where the
/// boundary check used to invent one more boundary and demand a clock key.
#[tokio::test]
async fn clock_stopped_at_zero_owes_no_more_clock_keys() {
    use crate::playout::VariableViewData;
    use std::time::{Duration, Instant};
    let (rig, id) = linked_rig().await;
    rig.handle
        .variable_set("clock", json!({"ms": 300}))
        .await
        .unwrap();
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    let clock = rig.handle.variable_start("clock").await.unwrap();
    let VariableViewData::Clock {
        value_ms,
        anchor_server_us: Some(anchor),
        ..
    } = clock.data
    else {
        panic!("clock anchor")
    };
    assert_eq!(value_ms, 300);
    let mut presses: i64 = 0;
    let began = Instant::now();
    while rig.page("1").instance_on(1).unwrap().data["clock"] != "0.0" {
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "the clock never reached zero"
        );
        rig.handle.variable_add("score", 1).await.unwrap();
        presses += 1;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    for _ in 0..2 {
        rig.handle.variable_add("score", 1).await.unwrap();
        presses += 1;
        let waited = Instant::now();
        while rig.page("1").instance_on(1).unwrap().data["score"] != presses {
            assert!(
                waited.elapsed() < Duration::from_secs(30),
                "score {presses} never arrived"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    rig.settle().await;
    let actions = rig.page("1").state().actions.clone();
    let updates: Vec<_> = actions
        .iter()
        .filter(|a| a.method == Method::UpdateAction)
        .collect();
    let zero = updates
        .iter()
        .position(|a| a.params["data"]["clock"] == "0.0")
        .expect("zero was sent");
    let after = &updates[zero + 1..];
    assert!(
        after
            .iter()
            .all(|a| a.params["data"].get("clock").is_none()),
        "a stopped clock sent another key"
    );
    assert!(after.len() >= 2, "only {} Updates after zero", after.len());
    assert!(
        after.last().unwrap().ts.utc_us - updates[zero].ts.utc_us >= 150_000,
        "the last Update should be well past zero"
    );
    let checked = assert_no_clock_boundary_skipped(&updates, "clock", anchor, value_ms);
    println!(
        "zero: {} Updates, {} after zero, {checked} checked",
        updates.len(),
        after.len()
    );
}

/// The boundary check on synthetic traces: it owes the clock after a passed boundary, the
/// step down to zero included, and owes nothing once zero was sent.
#[test]
fn boundary_check_owes_the_clock_after_a_passed_boundary_and_nothing_after_zero() {
    use crate::hostbus::wire::Action;
    use crate::time::{Mono, Ts};
    let action = |seq: u64, us: i64, data: serde_json::Value| Action {
        seq,
        revision: seq,
        ts: Ts {
            utc_us: us,
            mono: Mono {
                run: "synthetic".into(),
                us: us as u64,
            },
            slot: None,
        },
        instance_id: "synthetic".into(),
        generation: 1,
        method: Method::UpdateAction,
        params: json!({ "data": data }),
    };
    let check = |updates: &[&Action]| {
        std::panic::catch_unwind(|| assert_no_clock_boundary_skipped(updates, "clock", 0, 30_000))
    };
    // A 30 s clock anchored at 0 shows "30.0" until 100,000 us.
    let first = action(1, 100_000, json!({"clock": "30.0"}));
    let score = action(2, 150_000, json!({"score": 1}));
    assert!(check(&[&first, &score]).is_err(), "skipped 30.0 -> 29.9");
    let next = action(2, 150_000, json!({"clock": "29.9"}));
    assert_eq!(check(&[&first, &next]).unwrap(), 1);
    let early = action(1, 99_999, json!({"clock": "30.0"}));
    assert_eq!(check(&[&early, &score]).unwrap(), 0, "before the boundary");
    // "0.1" shows until 30,000,000 us; the step to zero is owed like any other.
    let tenth = action(1, 30_000_000, json!({"clock": "0.1"}));
    let late = action(2, 30_050_000, json!({"score": 1}));
    assert!(check(&[&tenth, &late]).is_err(), "skipped 0.1 -> 0.0");
    // Zero is terminal: score-only Updates long after it owe nothing.
    let zero = action(1, 30_000_000, json!({"clock": "0.0"}));
    let later: Vec<_> = [30_200_000, 30_300_000, 60_000_000]
        .into_iter()
        .zip(2..)
        .map(|(us, seq)| action(seq, us, json!({"score": 1})))
        .collect();
    let mut trace = vec![&zero];
    trace.extend(&later);
    assert_eq!(check(&trace).unwrap(), 0);
}

#[tokio::test]
async fn frozen_running_clock_goes_pending_once_and_arms_no_tick_stream() {
    let (rig, id) = linked_rig().await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.handle.variable_start("clock").await.unwrap();
    let mut events = rig.handle.subscribe();
    let _ = events.next().await;
    rig.handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        })
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1_200)).await;
    let mut pending_events = 0;
    while let Ok(Some(event)) =
        tokio::time::timeout(std::time::Duration::from_millis(20), events.next()).await
    {
        if let Delivery::Event(event) = event
            && event.kind == EventKind::Playout
            && event.payload["op"] == "pending"
            && event.payload["keys"]
                .as_array()
                .is_some_and(|keys| keys.contains(&json!("clock")))
        {
            pending_events += 1;
        }
    }
    assert_eq!(pending_events, 1);
    assert!(rig.handle.snapshot().await.unwrap().pending[&id].contains(&"clock".into()));
    rig.handle.discard_pending(id).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(
        !rig.handle
            .snapshot()
            .await
            .unwrap()
            .pending
            .contains_key(&id)
    );
}

#[tokio::test]
async fn typing_sets_variables_atomically_without_changing_linked_fallbacks() {
    let (rig, id) = linked_rig().await;
    let before = rig.handle.document().await.unwrap();
    let changed = rig
        .handle
        .edit_data(id, "clock", Some(json!("7:43")))
        .await
        .unwrap();
    assert!(changed.is_noop());
    assert_eq!(rig.handle.document().await.unwrap().items, before.items);
    assert_eq!(
        rig.handle.variables().await.unwrap().variables[1].display,
        "7:43"
    );
    let before = rig.handle.document().await.unwrap();
    let error = rig
        .handle
        .edit_data_many(
            id,
            vec![
                ("score".into(), Some(json!(12))),
                ("unlinked".into(), Some(json!(true))),
                ("clock".into(), Some(json!("abc"))),
            ],
        )
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Invalid);
    assert_eq!(error.message, "Type a time like 7:43 or 42.3.");
    assert_eq!(error.fields[0].path, "/data/clock");
    assert_eq!(rig.handle.document().await.unwrap(), before);
    rig.handle
        .edit(Edit::PatchData {
            item_id: id,
            field: "score".into(),
            value: Some(json!(7)),
        })
        .await
        .unwrap();
    assert_eq!(
        rig.handle.variables().await.unwrap().variables[0].display,
        "7"
    );
    assert_eq!(
        rig.handle.document().await.unwrap().items[0].data["score"],
        -1
    );
}

#[tokio::test]
async fn unlink_and_delete_bake_values_without_push_and_undo_never_revives_missing_variable() {
    let (rig, id) = linked_rig().await;
    let score = rig.handle.variables().await.unwrap().variables[0].id;
    rig.handle.variable_add("score", 7).await.unwrap();
    rig.handle.item_link_delete(id, "score").await.unwrap();
    rig.handle
        .item_link_put(id, "score", score, None)
        .await
        .unwrap();
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    let seq = rig.last_seq("1").await;
    let change = rig.handle.item_link_delete(id, "score").await.unwrap();
    assert_eq!(change.kind, crate::show::ChangeKind::Edit);
    assert_eq!(
        rig.handle.document().await.unwrap().items[0].data["score"],
        7
    );
    assert!(
        rig.handle
            .item_link_delete(id, "score")
            .await
            .unwrap()
            .is_noop()
    );
    rig.handle.variable_delete("score").await.unwrap();
    for _ in 0..2 {
        rig.handle.undo().await.unwrap();
        let doc = rig.handle.document().await.unwrap();
        assert!(doc.validate().is_empty());
        assert_eq!(doc.items[0].data["score"], 7);
        assert!(doc.items[0].links.values().all(|l| l.variable_id != score));
    }
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 2).await;
    assert_eq!(
        rig.last_seq("1").await,
        seq,
        "unlink/deletion/undo changed no effective data"
    );
}

#[tokio::test]
async fn deleting_variable_converts_every_link_in_one_edit_and_event_matches_response() {
    let (rig, id) = linked_rig().await;
    rig.handle
        .edit(Edit::Duplicate { item_id: id })
        .await
        .unwrap();
    rig.handle.variable_add("score", 9).await.unwrap();
    let before = rig.handle.document().await.unwrap();
    let mut events = rig.handle.subscribe();
    let _ = events.next().await;
    let deleted = rig.handle.variable_delete("score").await.unwrap();
    assert_eq!(deleted.unlinked.len(), 2);
    for (field, item) in deleted.unlinked.iter().zip(&before.items) {
        assert_eq!(
            (field.item_id, field.field_key.as_str()),
            (item.id, "score")
        );
    }
    let doc = rig.handle.document().await.unwrap();
    assert!(doc.validate().is_empty());
    assert!(
        doc.items
            .iter()
            .all(|i| !i.links.contains_key("score") && i.data["score"] == 9)
    );
    let mut show_events = 0;
    loop {
        let event = tokio::time::timeout(std::time::Duration::from_secs(2), events.next())
            .await
            .unwrap()
            .unwrap();
        if let Delivery::Event(event) = event {
            if event.kind == EventKind::Show {
                show_events += 1;
            }
            if event.kind == EventKind::VariableDeleted {
                assert_eq!(event.payload, serde_json::to_value(deleted).unwrap());
                break;
            }
        }
    }
    assert_eq!(show_events, 1);
    rig.handle.undo().await.unwrap();
    assert!(rig.handle.document().await.unwrap().validate().is_empty());
}

/// Conservative source invariant: raw item data cannot enter a send path. Named exceptions
/// are definition comparison and typed-document editing, never Load/Update builders.
#[test]
fn no_other_item_data_builder() {
    let sources = [
        ("actor", include_str!("../actor.rs")),
        ("effective", include_str!("../effective.rs")),
        ("variables", include_str!("../variables.rs")),
        ("link_runtime", include_str!("../link_runtime.rs")),
        ("link_edits", include_str!("../link_edits.rs")),
        ("media_runtime", include_str!("../media_runtime.rs")),
        ("graphics", include_str!("../graphics.rs")),
        ("restore", include_str!("../restore.rs")),
        ("mod", include_str!("../mod.rs")),
        ("events", include_str!("../events.rs")),
        ("files", include_str!("../files.rs")),
        ("error", include_str!("../error.rs")),
    ];
    for (file, source) in sources {
        let source = source.split("#[cfg(test)]\nmod tests").next().unwrap();
        for function in source.split("fn ").skip(1) {
            let name = function.split('(').next().unwrap().trim();
            let mut compact: String = function.chars().filter(|c| !c.is_whitespace()).collect();
            // effective_data: the one authorized typed-data overlay home.
            if file == "effective" && name == "effective_data" {
                continue;
            }
            // discard_pending: typed document revert, not an OGraf send.
            // typed_fields/edit_input: atomic data-edit ingress, never OGraf builders.
            // linked_images: the pin-reference scan for a graphic missing from the library
            // (ADR 0177 §2.4), never a value sent to OGraf.
            if (file == "actor" && name == "discard_pending")
                || (file == "link_edits" && ["typed_fields", "edit_input"].contains(&name))
                || (file == "media_runtime" && name == "linked_images")
            {
                assert!(!compact.contains("Command::Load") && !compact.contains("Command::Update"));
                continue;
            }
            // cue: exactly this definition comparison, never a value sent to OGraf.
            if file == "actor" && name == "cue" {
                compact = compact.replace("c.definition.data==item.data", "definition_comparison");
            }
            for raw in ["item.data", "current.data", "new.data", "old.data"] {
                assert!(
                    !compact.contains(raw),
                    "{file}::{name} bypasses effective_data using {raw}"
                );
            }
        }
    }
}
