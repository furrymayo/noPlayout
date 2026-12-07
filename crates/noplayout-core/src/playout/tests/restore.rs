//! Decision 5: the cold-start restore offer, accept (seed + page resync), decline, channels not
//! running, and an app-only reattach.

use super::rig::*;
use crate::hostbus::onair;
use crate::hostbus::wire::Method;
use crate::playout::*;
use serde_json::json;

/// Run a show on `dir`, leave graphics on air, and "kill the engine" (drop everything).
async fn run_and_kill(dir: &std::path::Path) -> (uuid::Uuid, uuid::Uuid) {
    let rig = Rig::start(RigOptions {
        dir: Some(dir.to_path_buf()),
        ..RigOptions::default()
    })
    .await;
    let s = rig
        .add(
            "Scorebug",
            &hash('a'),
            "1",
            1,
            json!({"homeScore": 0, "awayScore": 0}),
        )
        .await;
    let m = rig
        .add("Matchup", &hash('b'), "1", 3, json!({"home": "A"}))
        .await;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.handle
        .custom_action(
            ActionTarget::Item { item_id: s },
            "addPoints",
            Some(json!({"team": "home", "points": 2})),
        )
        .await
        .unwrap();
    rig.handle
        .custom_action(
            ActionTarget::Item { item_id: s },
            "addPoints",
            Some(json!({"team": "home", "points": 3})),
        )
        .await
        .unwrap();
    rig.handle
        .take(Selector::Item { item_id: m })
        .await
        .unwrap();
    rig.handle.next_step(None).await.unwrap();
    rig.handle
        .edit_data(m, "home", Some(json!("B")))
        .await
        .unwrap();
    rig.handle
        .instance_load("2", 5, &hash('c'), Some(json!({"n": 1})))
        .await
        .unwrap();
    rig.handle
        .instance_play("2", 5, None, None, false, None)
        .await
        .unwrap();
    rig.handle.cue(s).await.unwrap(); // a preload: not offered
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 3).await;
    rig.settle().await;
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["homeScore"], 5);
    assert_eq!(rig.on_layer("1", 3).await.unwrap().current_step, Some(1));
    assert!(
        rig.handle.restore_offer().await.unwrap().is_none(),
        "an app reattach sees no offer"
    );
    // The journal's fsync is debounced 200 ms; a kill is simulated by dropping without flush.
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    let id = rig.handle.snapshot().await.unwrap().show.id;
    rig.handle.shutdown().await;
    std::mem::forget(rig);
    (id, s)
}

#[tokio::test(flavor = "multi_thread")]
async fn cold_start_offers_the_live_instances_and_accept_brings_them_back_as_they_were() {
    let dir = temp_dir("restore");
    let (show_id, s) = run_and_kill(&dir).await;
    let rig = Rig::start(RigOptions {
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    let snap = rig.handle.snapshot().await.unwrap();
    assert_eq!(snap.show.id, show_id);
    let offer = snap.restore_offer.clone().expect("an offer");
    assert_eq!(offer.channels.len(), 2);
    let ch1 = &offer.channels[0];
    assert!(ch1.running && ch1.note.is_none());
    let labels: Vec<(u32, &str, Option<u64>)> = ch1
        .instances
        .iter()
        .map(|i| (i.layer, i.label.as_str(), i.step))
        .collect();
    assert_eq!(
        labels,
        vec![(1, "1 Scorebug", Some(0)), (3, "2 Matchup", Some(1))]
    );
    assert_eq!(ch1.instances[0].item_id, Some(s));
    assert_eq!(ch1.instances[0].graphic_name, "Scorebug");
    assert_eq!(offer.channels[1].instances[0].label, "API: Ticker");
    assert!(rig.health.snapshot().playout.unwrap().restore_offer_pending);
    // Ops wait for the answer; edits do not.
    let e = rig
        .handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::Busy, "Answer the restore prompt first.")
    );
    assert_eq!(
        rig.handle.clear_all().await.unwrap_err().kind,
        ErrorKind::Busy
    );
    rig.handle
        .rename_show("Edited while waiting")
        .await
        .unwrap();
    assert!(
        rig.layers("1").await.is_empty(),
        "nothing replayed on its own"
    );
    assert_eq!(
        rig.page("1").state().snapshots,
        1,
        "only the registration snapshot"
    );
    // Accept: the bus is seeded, the pages rebuild from a Snapshot, steps and data come back.
    let floor = rig.handle.snapshot().await.unwrap().rev;
    let mut stream = rig.handle.subscribe();
    let outcome = rig.handle.restore(true).await.unwrap();
    assert!(outcome.accepted && outcome.skipped.is_empty());
    assert_eq!(
        outcome.restored,
        vec![("1".to_string(), 2), ("2".to_string(), 1)]
    );
    rig.settle().await;
    let changed = super::channels_events::channels_after(&rig, &mut stream, floor).await;
    assert_eq!(
        changed["channels"]["1"]["onAir"].as_array().unwrap().len(),
        2
    );
    assert_eq!(
        changed["channels"]["2"]["onAir"].as_array().unwrap().len(),
        1
    );
    assert_eq!(rig.page("1").state().snapshots, 2);
    let bug = rig.page("1").instance_on(1).unwrap();
    assert_eq!(
        bug.data["homeScore"], 5,
        "data changed by addPoints is intact"
    );
    assert_eq!(bug.step, Some(0));
    let matchup = rig.page("1").instance_on(3).unwrap();
    assert_eq!(
        (matchup.step, matchup.data["home"].as_str()),
        (Some(1), Some("B"))
    );
    assert_eq!(rig.page("2").instance_on(5).unwrap().step, Some(0));
    // D7: a restored engine assigns fresh process-local sequence numbers in restore order.
    let restored = serde_json::to_value(rig.handle.snapshot().await.unwrap()).unwrap();
    let mut sequences: Vec<u64> = restored["channels"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|c| c["onAir"].as_array().unwrap())
        .map(|e| e["takeSeq"].as_u64().expect("restore carries takeSeq"))
        .collect();
    assert!(sequences.iter().all(|n| *n > 0));
    sequences.sort_unstable();
    sequences.dedup();
    assert_eq!(sequences.len(), 3, "restore sequence numbers are unique");
    let on3 = rig.on_layer("1", 3).await.unwrap();
    assert_eq!(on3.current_step, Some(1));
    let snap = rig.handle.snapshot().await.unwrap();
    assert!(snap.restore_offer.is_none());
    let labels: Vec<&str> = snap.channels["1"]
        .on_air
        .iter()
        .map(|e| e.label.as_str())
        .collect();
    assert_eq!(labels, vec!["1 Scorebug", "2 Matchup"]);
    assert_eq!(snap.channels["2"].on_air[0].label, "API: Ticker");
    assert_eq!(
        snap.tally
            .iter()
            .find(|t| t.item_id == s)
            .unwrap()
            .on_air
            .len(),
        1
    );
    assert!(!rig.health.snapshot().playout.unwrap().restore_offer_pending);
    // Ops continue from the restored state: the matchup is at its last step; OUT works.
    let e = rig
        .handle
        .next_step(Some(Selector::Item { item_id: s }))
        .await;
    assert!(e.is_err(), "the scorebug has one step");
    let m = rig.handle.document().await.unwrap().items[1].id;
    let e = rig
        .handle
        .next_step(Some(Selector::Item { item_id: m }))
        .await
        .unwrap_err();
    assert_eq!(e.message, "This is the last step.");
    rig.handle
        .out(Some(Selector::Item { item_id: m }))
        .await
        .unwrap();
    rig.settle().await;
    assert!(rig.wait_gone("1", 3).await);
    assert_eq!(rig.page("1").methods().last(), Some(&Method::Dispose));
}

// Adopted from review_take_seq_probe.rs: preload order differs from TAKE order.
#[tokio::test(flavor = "multi_thread")]
async fn cold_restore_keeps_take_order_when_a_preload_is_taken_after_a_direct_load() {
    let dir = temp_dir("restore-take-order");
    let rig = Rig::start(RigOptions {
        dir: Some(dir.clone()),
        ..RigOptions::default()
    })
    .await;
    let a = rig.add("A", &hash('a'), "1", 1, json!({})).await;
    rig.handle.cue(a).await.unwrap();
    rig.settle().await;
    rig.handle
        .instance_load("1", 5, &hash('c'), None)
        .await
        .unwrap();
    rig.settle().await;
    rig.handle
        .take(Selector::Item { item_id: a })
        .await
        .unwrap();
    rig.settle().await;
    let newest_layer = |snapshot: &PlayoutSnapshot| {
        snapshot.channels["1"]
            .on_air
            .iter()
            .max_by_key(|entry| entry.take_seq)
            .unwrap()
            .layer
    };
    assert_eq!(newest_layer(&rig.handle.snapshot().await.unwrap()), 1);
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    rig.handle.shutdown().await;
    std::mem::forget(rig);
    let rig = Rig::start(RigOptions {
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    rig.handle.restore(true).await.unwrap();
    rig.settle().await;
    assert_eq!(
        newest_layer(&rig.handle.snapshot().await.unwrap()),
        1,
        "restore keeps A as the most recently taken"
    );
    rig.handle.out(None).await.unwrap();
    rig.settle().await;
    assert!(rig.wait_gone("1", 1).await, "default OUT still targets A");
    assert!(rig.on_layer("1", 5).await.is_some());
    rig.handle.shutdown().await;
}

// Adopted from review_take_seq_probe2.rs: a later direct PlayAction must not reorder its load.
#[tokio::test(flavor = "multi_thread")]
async fn cold_restore_keeps_direct_load_order_when_played_after_a_rundown_take() {
    let dir = temp_dir("restore-direct-load-order");
    let rig = Rig::start(RigOptions {
        dir: Some(dir.clone()),
        ..RigOptions::default()
    })
    .await;
    let a = rig.add("A", &hash('a'), "1", 1, json!({})).await;
    rig.handle
        .instance_load("1", 5, &hash('c'), None)
        .await
        .unwrap();
    rig.settle().await;
    rig.handle
        .take(Selector::Item { item_id: a })
        .await
        .unwrap();
    rig.settle().await;
    rig.handle
        .instance_play("1", 5, None, None, false, None)
        .await
        .unwrap();
    rig.settle().await;
    let seq = |snapshot: &PlayoutSnapshot, layer| {
        snapshot.channels["1"]
            .on_air
            .iter()
            .find(|i| i.layer == layer)
            .unwrap()
            .take_seq
    };
    let live = rig.handle.snapshot().await.unwrap();
    assert!(seq(&live, 1) > seq(&live, 5));
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    rig.handle.shutdown().await;
    std::mem::forget(rig);
    let rig = Rig::start(RigOptions {
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    rig.handle.restore(true).await.unwrap();
    rig.settle().await;
    let restored = rig.handle.snapshot().await.unwrap();
    assert_eq!(
        seq(&live, 1) > seq(&live, 5),
        seq(&restored, 1) > seq(&restored, 5),
        "restore keeps live order"
    );
    rig.handle.out(None).await.unwrap();
    rig.settle().await;
    assert!(rig.wait_gone("1", 1).await, "default OUT still targets A");
    assert!(rig.on_layer("1", 5).await.is_some());
    rig.handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn decline_starts_clear_and_the_journal_reads_empty_afterwards() {
    let dir = temp_dir("decline");
    let (show_id, _) = run_and_kill(&dir).await;
    let rig = Rig::start(RigOptions {
        dir: Some(dir.clone()),
        ..RigOptions::default()
    })
    .await;
    assert!(rig.handle.restore_offer().await.unwrap().is_some());
    let outcome = rig.handle.restore(false).await.unwrap();
    assert!(!outcome.accepted && outcome.restored.is_empty());
    rig.settle().await;
    assert!(rig.layers("1").await.is_empty() && rig.layers("2").await.is_empty());
    assert_eq!(rig.page("1").state().snapshots, 1);
    assert!(rig.handle.restore_offer().await.unwrap().is_none());
    let e = rig.handle.restore(true).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);
    // The dispose records are in the file: a third start offers nothing.
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    rig.handle.shutdown().await;
    std::mem::forget(rig);
    let live = onair::read(&dir.join("shows").join(format!("{show_id}{JOURNAL_SUFFIX}"))).unwrap();
    assert!(live.is_empty());
    let rig = Rig::start(RigOptions {
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    assert!(rig.handle.restore_offer().await.unwrap().is_none());
    let s = rig.handle.document().await.unwrap().items[0].id;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.settle().await;
    assert!(rig.on_layer("1", 1).await.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn channels_that_are_not_running_are_listed_and_skipped() {
    let dir = temp_dir("skipped");
    let (show_id, _) = run_and_kill(&dir).await;
    let rig = Rig::start(RigOptions {
        dir: Some(dir.clone()),
        channels: vec!["1"],
        program_pages: vec!["1"],
        ..RigOptions::default()
    })
    .await;
    let offer = rig.handle.restore_offer().await.unwrap().unwrap();
    let ch2 = offer.channels.iter().find(|c| c.channel == "2").unwrap();
    assert!(!ch2.running);
    assert_eq!(
        ch2.note.as_deref(),
        Some("Channel 2 isn't running, so its graphics can't come back.")
    );
    assert_eq!(ch2.instances.len(), 1);
    let outcome = rig.handle.restore(true).await.unwrap();
    assert_eq!(outcome.restored, vec![("1".to_string(), 2)]);
    assert_eq!(outcome.skipped, vec!["2".to_string()]);
    rig.settle().await;
    assert_eq!(rig.layers("1").await.len(), 2);
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    rig.handle.shutdown().await;
    let live = onair::read(&dir.join("shows").join(format!("{show_id}{JOURNAL_SUFFIX}"))).unwrap();
    assert!(
        live.iter().all(|i| i.channel == "1"),
        "channel 2's records ended with the skip"
    );
    std::mem::forget(rig);
}
