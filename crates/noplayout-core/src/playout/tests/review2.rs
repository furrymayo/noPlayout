//! Round-2 review of D1 (`review-r2/report-d1-playout.md`): the reviewer's probes P1–P5 as
//! tests, plus one test per follow-up finding. Each was red before its fix.

use super::rig::*;
use crate::hostbus::onair;
use crate::hostbus::state::OnAirRecord;
use crate::hostbus::wire::Method;
use crate::playout::*;
use crate::show::{Edit, Group, Position, Target, limits};
use serde_json::json;
use std::sync::Arc;

/// P1 / finding 1: pending changes end with the instance; discard off air applies nothing.
#[tokio::test(flavor = "multi_thread")]
async fn pending_is_dropped_when_the_item_leaves_air_and_discard_off_air_is_refused() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    rig.handle
        .edit(Edit::SetLiveUpdate {
            item_id: s,
            live_update: false,
        })
        .await
        .unwrap();
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.settle().await;
    let mut events = rig.handle.subscribe();
    rig.handle
        .edit_data(s, "homeScore", Some(json!(3)))
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.handle.snapshot().await.unwrap().pending[&s],
        vec!["homeScore".to_string()]
    );
    rig.handle.out(None).await.unwrap();
    assert!(rig.wait_gone("1", 1).await);
    rig.settle().await;
    assert!(
        rig.handle.snapshot().await.unwrap().pending.is_empty(),
        "off air: nothing pending"
    );
    let mut saw_empty = false;
    while let Ok(Some(Delivery::Event(e))) =
        tokio::time::timeout(std::time::Duration::from_millis(100), events.next()).await
    {
        if e.kind == EventKind::Playout
            && e.payload["op"] == "pending"
            && e.payload["itemId"] == json!(s)
        {
            saw_empty |= e.payload["keys"].as_array().is_some_and(|k| k.is_empty());
        }
    }
    assert!(saw_empty, "the UI learns the pending set emptied");
    let e = rig.handle.discard_pending(s).await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotOnAir, "1 Scorebug isn't on air")
    );
    let doc = rig.handle.document().await.unwrap();
    assert_eq!(
        doc.items[0].data["homeScore"], 3,
        "the operator's field is kept"
    );
}

/// P2 / finding 3: Health's journal length follows the mirror, not only the tally.
#[tokio::test(flavor = "multi_thread")]
async fn health_journal_length_follows_every_committed_change() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.settle().await;
    for _ in 0..3 {
        rig.handle
            .custom_action(ActionTarget::Item { item_id: s }, "startClock", None)
            .await
            .unwrap();
    }
    rig.settle().await;
    assert_eq!(rig.on_layer("1", 1).await.unwrap().journal_len, 4);
    let health = rig.health.snapshot().playout.unwrap();
    assert_eq!(health.instances[0].journal_len, 4);
}

/// P3 / finding 4: retargeting a cued item to another channel leaves no preload behind.
#[tokio::test(flavor = "multi_thread")]
async fn retargeting_a_cued_item_to_another_channel_drops_the_old_preload() {
    let rig = Rig::start(RigOptions::default()).await;
    let m = rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    rig.handle.cue(m).await.unwrap();
    rig.settle().await;
    rig.handle
        .edit(Edit::SetTarget {
            item_id: m,
            target: Target {
                channel_id: "2".into(),
                layer: 2,
            },
        })
        .await
        .unwrap();
    rig.settle().await;
    assert!(rig.cued("1").await.is_none(), "channel 1's slot is empty");
    assert_eq!(rig.cued("2").await.unwrap().layer, 2);
    let snap = rig.handle.snapshot().await.unwrap();
    assert!(snap.channels["1"].cued.is_none());
    assert_eq!(snap.tally[0].cued, vec!["2".to_string()]);
    assert_eq!(rig.page("1").methods(), vec![Method::Load, Method::Dispose]);
}

/// P4 / finding 2: edits are capped at the edit boundary; a flushed show always reopens.
///
/// The show starts `CAP_BATCH` items short of `MAX_ITEMS`, written to disk before the engine
/// starts (read at start, outside the handle's deadline), so the batch that reaches the cap is
/// `CAP_BATCH` items, not 5,000. One 5,000-item batch from empty kept a debug actor busy for
/// seconds and ran into `HANDLE_TIMEOUT` (10 s) at 1-minute load ≥ 140 on 16 CPUs (t_5bb39226,
/// t_1f6d104b). The model-level `a_full_cap_batch_from_empty_passes_every_add_check` still
/// commits a single `MAX_ITEMS` batch through the same checks the actor runs.
#[tokio::test(flavor = "multi_thread")]
async fn edits_respect_the_size_caps_and_a_flushed_show_reopens() {
    const CAP_BATCH: usize = 100;
    let seeded = limits::MAX_ITEMS - CAP_BATCH;
    let dir = temp_dir("caps");
    let mut seed = crate::show::Show::new("Caps");
    seed.items = (1..=seeded as u16).map(stored_item).collect();
    seed_last_show(&dir, &seed);
    let rig = Rig::start(RigOptions {
        dir: Some(dir.clone()),
        ..RigOptions::default()
    })
    .await;
    let id = rig.handle.snapshot().await.unwrap().show.id;
    assert_eq!(id, seed.id, "the seeded show is open");
    let drafts = |from: usize, n: usize| -> Vec<_> {
        (from..from + n)
            .map(|i| Rig::draft(&format!("I{i}"), &hash('a'), "1", 1, json!({})))
            .collect()
    };
    // A batch over the cap on its own, and a batch one past the room left, are refused whole.
    for n in [limits::MAX_ITEMS + 1, CAP_BATCH + 1] {
        let e = rig
            .handle
            .edit(Edit::Add {
                items: drafts(seeded, n),
                position: Position::end(None),
                rule: crate::show::AssignmentRule::HighestPlusOne,
            })
            .await
            .unwrap_err();
        assert_eq!(
            (e.kind, e.message.as_str()),
            (ErrorKind::Invalid, limits::TOO_MANY_ITEMS),
            "batch of {n}"
        );
        assert_eq!(rig.handle.document().await.unwrap().items.len(), seeded);
    }
    // Exactly at the cap is fine, one more is not (added one by one, and as a batch).
    rig.handle
        .edit(Edit::Add {
            items: drafts(seeded, CAP_BATCH),
            position: Position::end(None),
            rule: crate::show::AssignmentRule::HighestPlusOne,
        })
        .await
        .unwrap();
    assert_eq!(
        rig.handle.document().await.unwrap().items.len(),
        limits::MAX_ITEMS
    );
    let e = rig
        .handle
        .edit(Edit::Add {
            items: drafts(limits::MAX_ITEMS, 1),
            position: Position::end(None),
            rule: crate::show::AssignmentRule::HighestPlusOne,
        })
        .await
        .unwrap_err();
    assert_eq!(e.message, limits::TOO_MANY_ITEMS);
    let first = rig.handle.document().await.unwrap().items[0].id;
    let e = rig
        .handle
        .edit(Edit::Duplicate { item_id: first })
        .await
        .unwrap_err();
    assert_eq!(e.message, limits::TOO_MANY_ITEMS);
    // Item data: a value that fills the cap exactly passes; one byte more is refused, for
    // SetData and for typing.
    let room = limits::MAX_ITEM_DATA_BYTES - r#"{"blob":""}"#.len();
    rig.handle
        .edit_data(first, "blob", Some(json!("x".repeat(room))))
        .await
        .unwrap();
    let e = rig
        .handle
        .edit_data(first, "blob", Some(json!("x".repeat(room + 1))))
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::Invalid, "1 I0 has too much data.")
    );
    let mut big = serde_json::Map::new();
    big.insert("blob".into(), json!("x".repeat(room + 1)));
    let e = rig
        .handle
        .edit(Edit::SetData {
            item_id: first,
            data: big,
        })
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Invalid);
    // Groups.
    for i in 0..limits::MAX_GROUPS {
        rig.handle
            .edit(Edit::AddGroup {
                group: Group {
                    id: uuid::Uuid::now_v7(),
                    name: format!("G{i}"),
                    collapsed: false,
                },
            })
            .await
            .unwrap();
    }
    let e = rig
        .handle
        .edit(Edit::AddGroup {
            group: Group {
                id: uuid::Uuid::now_v7(),
                name: "one too many".into(),
                collapsed: false,
            },
        })
        .await
        .unwrap_err();
    assert_eq!(e.message, limits::TOO_MANY_GROUPS);
    // The show at every cap is flushed, and the next start opens it, not "Untitled show".
    rig.handle.shutdown().await;
    std::mem::forget(rig);
    let rig = Rig::start(RigOptions {
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    let snap = rig.handle.snapshot().await.unwrap();
    assert_eq!(snap.show.id, id);
    assert!(
        rig.health
            .snapshot()
            .playout
            .unwrap()
            .refused_show_file
            .is_none()
    );
    let doc = rig.handle.document().await.unwrap();
    assert_eq!(
        (doc.items.len(), doc.groups.len()),
        (limits::MAX_ITEMS, limits::MAX_GROUPS)
    );
}

/// P5 / finding 5: an edit landing while a save is in flight does not spin the loop.
#[tokio::test(flavor = "multi_thread")]
async fn the_loop_does_not_spin_while_a_save_is_in_flight() {
    let dir = temp_dir("spin");
    let (fs, key) = GatedFs::new(Arc::new(crate::settings::fs::RealFs), SHOW_SUFFIX);
    let rig = Rig::start(RigOptions {
        fs: Arc::new(fs),
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    // The start show's own write is held; the first edit is due while it is in flight.
    rig.add("A", &hash('a'), "1", 1, json!({})).await;
    tokio::time::sleep(AUTOSAVE_DEBOUNCE + std::time::Duration::from_millis(100)).await;
    let before = rig.handle.test_ticks().await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let ticks = rig.handle.test_ticks().await - before;
    key.release();
    assert!(
        ticks <= 3,
        "the loop ticked {ticks} times in 300 ms with a write in flight"
    );
    assert!(
        rig.wait_until(|| async {
            rig.handle.snapshot().await.unwrap().autosave.state == AutosaveState::Saved
        })
        .await
    );
}

/// Finding 7: a flush waits for the in-flight write and the newest revision wins.
#[tokio::test(flavor = "multi_thread")]
async fn flush_waits_for_the_in_flight_write_and_keeps_the_newest_revision() {
    let dir = temp_dir("race");
    let (fs, key) = GatedFs::new(Arc::new(crate::settings::fs::RealFs), SHOW_SUFFIX);
    let rig = Rig::start(RigOptions {
        fs: Arc::new(fs),
        dir: Some(dir.clone()),
        ..RigOptions::default()
    })
    .await;
    let id = rig.handle.snapshot().await.unwrap().show.id;
    rig.add("A", &hash('a'), "1", 1, json!({})).await;
    tokio::time::sleep(AUTOSAVE_DEBOUNCE + std::time::Duration::from_millis(100)).await;
    // The write of [A] is stuck in fsync; B lands; shutdown flushes while it is stuck.
    rig.add("B", &hash('a'), "1", 2, json!({})).await;
    let handle = rig.handle.clone();
    let flush = tokio::spawn(async move { handle.shutdown().await });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!flush.is_finished(), "the flush waits for the stuck write");
    key.release();
    tokio::time::timeout(std::time::Duration::from_secs(5), flush)
        .await
        .unwrap()
        .unwrap();
    let saved = crate::show::Show::from_json(
        &std::fs::read_to_string(dir.join("shows").join(format!("{id}{SHOW_SUFFIX}"))).unwrap(),
    )
    .unwrap();
    assert_eq!(saved.items.len(), 2, "the file holds the newest revision");
}

/// Finding 8: CLEAR ALL attempts every channel and reports the ones that failed.
#[tokio::test(flavor = "multi_thread")]
async fn clear_all_attempts_every_channel_and_lists_failures() {
    let rig = Rig::start(RigOptions::default()).await;
    let a = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let c = rig.add("Ticker", &hash('c'), "2", 5, json!({})).await;
    for i in [a, c] {
        rig.handle
            .take(Selector::Item { item_id: i })
            .await
            .unwrap();
    }
    rig.settle().await;
    let mut events = rig.handle.subscribe();
    rig.handle.test_fail_dispatch(Some("1".into())).await;
    let out = rig.handle.clear_all().await.unwrap();
    rig.settle().await;
    assert!(
        rig.on_layer("2", 5).await.is_none(),
        "channel 2 was cleared"
    );
    assert!(rig.on_layer("1", 1).await.is_some());
    assert_eq!(out.failed.len(), 1);
    assert_eq!(out.failed[0].0, "1");
    assert_eq!(out.failed[0].1, "The channel didn't answer. Try again.");
    let mut saw = false;
    while let Ok(Some(Delivery::Event(e))) =
        tokio::time::timeout(std::time::Duration::from_millis(100), events.next()).await
    {
        saw |= e.kind == EventKind::Playout && e.payload["op"] == "clearAll";
    }
    assert!(saw, "the event is emitted regardless");
    // Only channel 1 has anything to clear and it fails: nothing succeeded, an error.
    let e = rig.handle.clear_all().await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::Failed, "The channel didn't answer. Try again.")
    );
    rig.handle.test_fail_dispatch(None).await;
    assert!(rig.handle.clear_all().await.unwrap().failed.is_empty());
    rig.settle().await;
    assert!(rig.on_layer("1", 1).await.is_none());
}

/// Finding 6: restore continues past a channel that cannot be seeded and keeps its records.
#[tokio::test(flavor = "multi_thread")]
async fn restore_continues_past_a_channel_that_fails_to_seed() {
    let dir = temp_dir("seedfail");
    let library = crate::library::Library::open(dir.join("library")).unwrap();
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/basketball-ograf-package/bball-scorebug");
    let hash_real = library.import_folder(&fixture).unwrap().content_hash;
    // Channel 1 has a healthy on-air item; channel 2 holds a record whose recovery metadata
    // cannot be resolved (a manifest the version does not have).
    let rig = Rig::start(RigOptions {
        dir: Some(dir.clone()),
        library: Some(library.clone()),
        ..RigOptions::default()
    })
    .await;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.settle().await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    let id = rig.handle.snapshot().await.unwrap().show.id;
    rig.handle.shutdown().await;
    std::mem::forget(rig);
    let journal = dir.join("shows").join(format!("{id}{JOURNAL_SUFFIX}"));
    let ts = crate::time::TimeSource::new().now();
    let bad = OnAirRecord::Load {
        channel: "2".into(),
        instance_id: "stale".into(),
        generation: 1,
        layer: 4,
        cued: false,
        graphic_url: format!("/library/{hash_real}/missing.ograf.json"),
        data_at_load: json!({}),
        render_characteristics: json!({}),
        seq: 1,
        ts,
        origin: None,
    };
    let mut line = serde_json::to_string(&bad).unwrap();
    line.push('\n');
    std::fs::OpenOptions::new()
        .append(true)
        .open(&journal)
        .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()))
        .unwrap();
    let rig = Rig::start(RigOptions {
        dir: Some(dir.clone()),
        library: Some(library),
        ..RigOptions::default()
    })
    .await;
    let offer = rig.handle.restore_offer().await.unwrap().unwrap();
    assert_eq!(offer.channels.len(), 2);
    let mut events = rig.handle.subscribe();
    let out = rig.handle.restore(true).await.unwrap();
    assert_eq!(out.restored, vec![("1".to_string(), 1)]);
    assert_eq!(out.failed.len(), 1);
    assert_eq!(out.failed[0].0, "2");
    assert!(rig.handle.restore_offer().await.unwrap().is_none());
    let mut saw = false;
    while let Ok(Some(Delivery::Event(e))) =
        tokio::time::timeout(std::time::Duration::from_millis(100), events.next()).await
    {
        saw |= e.kind == EventKind::Restore && e.payload.get("answered").is_some();
    }
    assert!(saw);
    rig.settle().await;
    assert_eq!(rig.layers("1").await.len(), 1);
    // The failed channel's record stays live for the next start; nothing on channel 2 now.
    assert!(rig.layers("2").await.is_empty());
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    rig.handle.shutdown().await;
    let live = onair::read(&journal).unwrap();
    assert!(
        live.iter()
            .any(|i| i.channel == "2" && i.instance_id == "stale"),
        "the failed channel's record is offered again next time"
    );
    assert!(
        live.iter().any(|i| i.channel == "1"),
        "the restored instance is live"
    );
    std::mem::forget(rig);
}

/// Finding 9: shutdown hands back the journal writer so the engine can join it.
#[tokio::test(flavor = "multi_thread")]
async fn shutdown_returns_the_journal_writer_thread_which_ends_with_the_last_clone() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.settle().await;
    let thread = rig.handle.shutdown().await.expect("the writer thread");
    let bus = rig.bus.clone();
    drop(rig);
    assert!(bus.remove_channel("1").await && bus.remove_channel("2").await);
    drop(bus);
    let joined = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        tokio::task::spawn_blocking(move || thread.join()),
    )
    .await;
    assert!(
        matches!(joined, Ok(Ok(Ok(())))),
        "the writer ends once every clone is gone"
    );
}

/// Findings 11 and 13: a later-opened show's stale live records are ended, not resurfaced.
#[tokio::test(flavor = "multi_thread")]
async fn opening_a_show_with_stale_live_records_ends_them() {
    let dir = temp_dir("stale");
    let rig = Rig::start(RigOptions {
        dir: Some(dir.clone()),
        ..RigOptions::default()
    })
    .await;
    let a = rig.handle.snapshot().await.unwrap().show.id;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.settle().await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    rig.handle.shutdown().await;
    std::mem::forget(rig);
    // The next start names another show: A's journal still says its scorebug is live.
    let rig = Rig::start(RigOptions {
        dir: Some(dir.clone()),
        options: PlayoutOptions {
            open_last_show: false,
            after_take_select_next: false,
        },
        ..RigOptions::default()
    })
    .await;
    assert!(rig.handle.restore_offer().await.unwrap().is_none());
    rig.handle.open_show(a).await.unwrap();
    rig.settle().await;
    assert!(rig.layers("1").await.is_empty(), "nothing replayed");
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    rig.handle.shutdown().await;
    std::mem::forget(rig);
    let live = onair::read(&dir.join("shows").join(format!("{a}{JOURNAL_SUFFIX}"))).unwrap();
    assert!(live.is_empty(), "stale records were ended with Dispose");
    let rig = Rig::start(RigOptions {
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    assert_eq!(rig.handle.snapshot().await.unwrap().show.id, a);
    assert!(
        rig.handle.restore_offer().await.unwrap().is_none(),
        "no offer resurfaces"
    );
}

/// Finding 12: an instance op names the occupancy it expects.
#[tokio::test(flavor = "multi_thread")]
async fn instance_ops_refuse_when_the_expected_instance_is_gone() {
    let rig = Rig::start(RigOptions::default()).await;
    let load = rig
        .handle
        .instance_load("1", 3, &hash('b'), Some(json!({})))
        .await
        .unwrap();
    rig.settle().await;
    let first = (
        load.dispatched.instance_id.clone(),
        load.dispatched.generation,
    );
    rig.handle
        .instance_play("1", 3, None, None, false, Some(first.clone()))
        .await
        .unwrap();
    // A re-load replaces the instance; the stale id is refused everywhere, nothing sent.
    rig.handle
        .instance_load("1", 3, &hash('b'), Some(json!({})))
        .await
        .unwrap();
    rig.settle().await;
    let seq = rig.last_seq("1").await;
    let stale = Some(first);
    for e in [
        rig.handle
            .instance_update("1", 3, json!({"a": 1}), stale.clone())
            .await
            .unwrap_err(),
        rig.handle
            .instance_play("1", 3, None, None, false, stale.clone())
            .await
            .unwrap_err(),
        rig.handle
            .instance_stop("1", 3, false, stale.clone())
            .await
            .unwrap_err(),
        rig.handle
            .instance_custom_action("1", 3, "x", None, stale.clone())
            .await
            .unwrap_err(),
        rig.handle
            .instance_clear("1", Some(3), stale.clone())
            .await
            .unwrap_err(),
    ] {
        assert_eq!(
            (e.kind, e.message.as_str()),
            (
                ErrorKind::NotFound,
                "That graphic instance is no longer on air."
            )
        );
    }
    assert_eq!(rig.last_seq("1").await, seq);
    let current = rig.on_layer("1", 3).await.unwrap();
    rig.handle
        .instance_stop(
            "1",
            3,
            true,
            Some((current.instance_id, current.generation)),
        )
        .await
        .unwrap();
}

/// Finding 14: NEXT STEP right after TAKE on a one-step graphic is refused before the play
/// result commits.
#[tokio::test(flavor = "multi_thread")]
async fn next_step_is_refused_at_the_last_step_before_the_first_play_commits() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.page("1").state().hold_plays = true;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(rig.on_layer("1", 1).await.unwrap().current_step, None);
    let seq = rig.last_seq("1").await;
    let e = rig.handle.next_step(None).await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::Conflict, "This is the last step.")
    );
    assert_eq!(rig.last_seq("1").await, seq);
    // An API instance that was never played is not at its last step: NEXT STEP is its first play.
    rig.handle
        .instance_load("2", 2, &hash('a'), None)
        .await
        .unwrap();
    rig.settle().await;
    rig.handle
        .next_step(Some(Selector::Channel {
            channel: "2".into(),
        }))
        .await
        .unwrap();
}

/// Finding 15: a cue whose dispatch fails leaves the selection where it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_cue_leaves_the_selection_unchanged() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let m = rig.add("Matchup", &hash('b'), "2", 2, json!({})).await;
    rig.handle.cue(s).await.unwrap();
    rig.handle.test_fail_dispatch(Some("2".into())).await;
    let e = rig.handle.cue(m).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Failed);
    assert_eq!(rig.handle.snapshot().await.unwrap().selected, Some(s));
}

/// Finding 16: TAKE clears pending only when no other on-air instance of the item remains.
#[tokio::test(flavor = "multi_thread")]
async fn take_keeps_pending_for_the_items_other_on_air_instance() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    rig.handle
        .edit(Edit::SetLiveUpdate {
            item_id: s,
            live_update: false,
        })
        .await
        .unwrap();
    let n = rig.take_id(s).await;
    rig.handle.takeid_take(n).await.unwrap();
    rig.settle().await;
    rig.handle
        .edit_data(s, "homeScore", Some(json!(2)))
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(rig.handle.snapshot().await.unwrap().pending[&s].len(), 1);
    // The same item on channel 2 through a RossTalk override: the take there carries the new
    // data, but channel 1's instance still shows the old value.
    rig.handle
        .takeid_cue(
            n,
            Some(Target {
                channel_id: "2".into(),
                layer: 1,
            }),
        )
        .await
        .unwrap();
    rig.handle.take(Selector::Selected).await.unwrap();
    rig.settle().await;
    assert!(rig.on_layer("2", 1).await.is_some() && rig.on_layer("1", 1).await.is_some());
    assert_eq!(
        rig.handle.snapshot().await.unwrap().pending[&s].len(),
        1,
        "channel 1 is still behind"
    );
    rig.handle.update_now(s).await.unwrap();
    rig.settle().await;
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["homeScore"], 2);
}

/// Finding 17: re-opening the open show answers its info even on air.
#[tokio::test(flavor = "multi_thread")]
async fn reopening_the_open_show_on_air_just_answers() {
    let rig = Rig::start(RigOptions::default()).await;
    let id = rig.handle.snapshot().await.unwrap().show.id;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(rig.handle.open_show(id).await.unwrap().id, id);
}
