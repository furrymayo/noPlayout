//! Decisions 9–11 and 13: live update and pending changes, re-cue on retarget, the undo guard,
//! custom-action journalling, the event stream.

use super::rig::*;
use crate::hostbus::wire::Method;
use crate::playout::*;
use crate::show::{Edit, Target};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_cued_item_disposes_from_a_restarting_retained_channel() {
    let rig = Rig::start(RigOptions::default()).await;
    let item = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle.cue(item).await.unwrap();
    rig.settle().await;
    let seq = rig.last_seq("1").await;
    rig.gate.stop("1");
    rig.handle
        .edit(Edit::Delete {
            item_ids: vec![item],
        })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.last_seq("1").await,
        seq + 1,
        "removal-only Dispose must reach the retained bus during restart"
    );
    assert!(rig.cued("1").await.is_none(), "deleted cue is gone");
    rig.gate.stopped.lock().unwrap().remove("1");
    assert!(
        rig.cued("1").await.is_none(),
        "the deleted item's cue must not return after restart"
    );
    assert!(
        rig.handle.snapshot().await.unwrap().channels["1"]
            .cued
            .is_none()
    );
}

#[tokio::test(start_paused = true)]
async fn deferred_live_update_does_not_dispatch_to_a_restarting_retained_channel() {
    let rig = Rig::start(RigOptions::default()).await;
    let item = rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    rig.handle
        .take(Selector::Item { item_id: item })
        .await
        .unwrap();
    rig.settle().await;
    let seq = rig.last_seq("1").await;
    rig.handle
        .edit_data(item, "homeScore", Some(json!(1)))
        .await
        .unwrap();
    // The lifecycle removes its running sender after the edit, before the timer dispatch.
    rig.gate.stop("1");
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 2).await;
    rig.settle().await;
    assert_eq!(
        rig.last_seq("1").await,
        seq,
        "no timer dispatch during restart"
    );
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["homeScore"], 0);
}

#[tokio::test(start_paused = true)]
async fn live_update_debounces_and_merges_changed_keys_per_item() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig
        .add(
            "Scorebug",
            &hash('a'),
            "1",
            1,
            json!({"homeScore": 0, "awayScore": 0, "period": "1ST"}),
        )
        .await;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.settle().await;
    let before = rig.page("1").methods().len();
    rig.handle
        .edit_data(s, "homeScore", Some(json!(1)))
        .await
        .unwrap();
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE / 3).await;
    rig.handle
        .edit_data(s, "homeScore", Some(json!(2)))
        .await
        .unwrap();
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE / 3).await;
    rig.handle
        .edit_data(s, "period", Some(json!("2ND")))
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").methods().len(),
        before,
        "nothing inside the window"
    );
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 2).await;
    rig.settle().await;
    let actions = rig.page("1").state().actions.clone();
    let updates: Vec<_> = actions
        .iter()
        .filter(|a| a.method == Method::UpdateAction)
        .collect();
    assert_eq!(
        updates.len(),
        1,
        "one merged update at the end of the window"
    );
    assert_eq!(
        updates[0].params["data"],
        json!({"homeScore": 2, "period": "2ND"})
    );
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["period"], "2ND");
    // An item that is not on air sends nothing.
    let m = rig
        .add("Matchup", &hash('b'), "1", 2, json!({"home": "A"}))
        .await;
    rig.handle
        .edit_data(m, "home", Some(json!("B")))
        .await
        .unwrap();
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 2).await;
    rig.settle().await;
    assert_eq!(rig.page("1").methods().len(), before + 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn pending_changes_wait_until_update_now_or_are_discarded_undoably_and_take_sends_them() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig
        .add(
            "Scorebug",
            &hash('a'),
            "1",
            1,
            json!({"homeScore": 0, "period": "1ST"}),
        )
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
    let e = rig.handle.update_now(s).await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::Conflict, "There are no changes to send.")
    );
    rig.handle
        .edit_data(s, "homeScore", Some(json!(3)))
        .await
        .unwrap();
    rig.handle
        .edit_data(s, "period", Some(json!("2ND")))
        .await
        .unwrap();
    rig.settle().await;
    let snap = rig.handle.snapshot().await.unwrap();
    assert_eq!(
        snap.pending[&s],
        vec!["homeScore".to_string(), "period".to_string()]
    );
    rig.page_caught_up("1").await;
    assert!(
        !rig.page("1").methods().contains(&Method::UpdateAction),
        "frozen"
    );
    // Discard: the document goes back to the on-air values, as one undoable edit.
    rig.handle.discard_pending(s).await.unwrap();
    let doc = rig.handle.document().await.unwrap();
    let item = doc.items.iter().find(|i| i.id == s).unwrap();
    assert_eq!(item.data["homeScore"], 0);
    assert_eq!(item.data["period"], "1ST");
    assert!(rig.handle.snapshot().await.unwrap().pending.is_empty());
    rig.handle.undo().await.unwrap();
    let doc = rig.handle.document().await.unwrap();
    assert_eq!(
        doc.items.iter().find(|i| i.id == s).unwrap().data["homeScore"],
        3
    );
    rig.settle().await;
    assert_eq!(
        rig.handle.snapshot().await.unwrap().pending[&s].len(),
        2,
        "undo re-pends"
    );
    // Update now: one update with the pending keys.
    let sent = rig.handle.update_now(s).await.unwrap();
    assert_eq!(sent.len(), 1);
    rig.settle().await;
    let actions = rig.page("1").state().actions.clone();
    let update = actions
        .iter()
        .find(|a| a.method == Method::UpdateAction)
        .unwrap();
    assert_eq!(
        update.params["data"],
        json!({"homeScore": 3, "period": "2ND"})
    );
    assert!(rig.handle.snapshot().await.unwrap().pending.is_empty());
    // Pending at TAKE: the current data goes with the take (Update before Play).
    rig.handle.cue(s).await.unwrap();
    rig.handle
        .edit_data(s, "homeScore", Some(json!(5)))
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.handle.snapshot().await.unwrap().pending[&s],
        vec!["homeScore".to_string()]
    );
    rig.handle.take(Selector::Selected).await.unwrap();
    rig.settle().await;
    let methods = rig.page("1").methods();
    assert_eq!(
        &methods[methods.len() - 2..],
        &[Method::UpdateAction, Method::PlayAction]
    );
    assert!(rig.handle.snapshot().await.unwrap().pending.is_empty());
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["homeScore"], 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_target_or_graphic_change_recues_and_deleting_a_cued_item_drops_its_preload() {
    let rig = Rig::start(RigOptions::default()).await;
    let m = rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    rig.handle.cue(m).await.unwrap();
    rig.settle().await;
    rig.handle
        .edit(Edit::SetTarget {
            item_id: m,
            target: Target {
                channel_id: "1".into(),
                layer: 4,
            },
        })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").methods(),
        vec![Method::Load, Method::Dispose, Method::Load]
    );
    assert_eq!(rig.cued("1").await.unwrap().layer, 4);
    rig.handle
        .edit(Edit::Delete { item_ids: vec![m] })
        .await
        .unwrap();
    rig.settle().await;
    assert!(rig.cued("1").await.is_none());
    assert_eq!(rig.handle.snapshot().await.unwrap().selected, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_is_refused_when_it_would_remove_or_retarget_an_on_air_item() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.settle().await;
    let e = rig.handle.undo().await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (
            ErrorKind::Conflict,
            "Undo would remove 1 Scorebug, which is on air."
        )
    );
    rig.handle
        .edit(Edit::SetTarget {
            item_id: s,
            target: Target {
                channel_id: "1".into(),
                layer: 2,
            },
        })
        .await
        .unwrap();
    let e = rig.handle.undo().await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (
            ErrorKind::Conflict,
            "Undo would change 1 Scorebug, which is on air."
        )
    );
    // A data-only undo follows the live-update rules.
    rig.handle
        .edit_data(s, "homeScore", Some(json!(7)))
        .await
        .unwrap();
    let change = rig.handle.undo().await.unwrap();
    assert_eq!(change.kind, crate::show::ChangeKind::Undo);
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 3).await;
    rig.settle().await;
    let actions = rig.page("1").state().actions.clone();
    assert!(
        actions.iter().all(|a| a.method != Method::UpdateAction),
        "S1 gate drops the edit/undo burst: the on-air value is already 0"
    );
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["homeScore"], 0);
    // Redo the data edit, undo it again, and the next undo is the retarget: refused again.
    rig.handle.redo().await.unwrap();
    rig.handle.undo().await.unwrap();
    let e = rig.handle.undo().await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);
}

#[tokio::test(flavor = "multi_thread")]
async fn events_carry_a_monotonic_rev_and_a_lagging_subscriber_gets_a_snapshot() {
    let rig = Rig::start(RigOptions::default()).await;
    let mut stream = rig.handle.subscribe();
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.settle().await;
    let mut last = 0;
    let mut kinds = vec![];
    while let Ok(Some(d)) =
        tokio::time::timeout(std::time::Duration::from_millis(200), stream.next()).await
    {
        let Delivery::Event(e) = d else {
            panic!("no lag yet")
        };
        assert!(e.rev > last);
        last = e.rev;
        kinds.push(e.kind);
    }
    assert!(
        kinds.contains(&EventKind::Show)
            && kinds.contains(&EventKind::Playout)
            && kinds.contains(&EventKind::Tally)
    );
    assert!(kinds.contains(&EventKind::Autosave));
    // Fall behind by more than the buffer: the next delivery is a snapshot at the current rev.
    for i in 0..(EVENT_BUFFER + 50) {
        rig.handle.rename_show(&format!("Show {i}")).await.unwrap();
    }
    let Some(Delivery::Snapshot(snap)) = stream.next().await else {
        panic!("expected a snapshot after lagging")
    };
    assert_eq!(snap.show.name, format!("Show {}", EVENT_BUFFER + 49));
    assert_eq!(snap.channels["1"].on_air[0].label, "1 Scorebug");
    let current = rig.handle.snapshot().await.unwrap();
    assert!(snap.rev <= current.rev);
    // Events after the snapshot continue with higher revs only.
    rig.handle.rename_show("After").await.unwrap();
    let mut saw_newer = false;
    while let Ok(Some(Delivery::Event(e))) =
        tokio::time::timeout(std::time::Duration::from_millis(200), stream.next()).await
    {
        assert!(e.rev > snap.rev);
        saw_newer = true;
    }
    assert!(saw_newer);
}

/// GAP-E3 (ADR 0137 §3): a `show` event carries the edited items' content, the order and
/// groups when the rundown's shape changed, the Take ID keys when they changed, and the show's
/// id and name, so a client applies it without refetching the document.
#[tokio::test(flavor = "multi_thread")]
async fn show_events_carry_the_edited_items_order_groups_and_keys() {
    use crate::show::{Group, KeyAction, Position, TakeIdKey};
    let rig = Rig::start(RigOptions::default()).await;
    let a = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let b = rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    let mut stream = rig.handle.subscribe();
    async fn next_show(stream: &mut crate::playout::EventStream) -> serde_json::Value {
        loop {
            match tokio::time::timeout(std::time::Duration::from_secs(5), stream.next())
                .await
                .expect("an event in time")
                .expect("stream open")
            {
                Delivery::Event(e) if e.kind == EventKind::Show => return e.payload,
                _ => continue,
            }
        }
    }
    // A rename: the item's content, no order (nothing moved), the show.
    rig.handle
        .edit(Edit::RenameItem {
            item_id: a,
            name: "Bug".into(),
        })
        .await
        .unwrap();
    let p = next_show(&mut stream).await;
    assert_eq!(p["kind"], "edit");
    assert_eq!(p["affectedItems"], json!([a]));
    assert_eq!(p["items"].as_array().unwrap().len(), 1);
    assert_eq!(p["items"][0]["id"], a.to_string());
    assert_eq!(p["items"][0]["name"], "Bug");
    assert_eq!(p["items"][0]["takeId"], 1);
    assert!(p.get("order").is_none() && p.get("groups").is_none(), "{p}");
    assert!(p.get("takeIdKeys").is_none());
    assert_eq!(p["show"]["name"], "Untitled show");
    assert!(uuid::Uuid::parse_str(p["show"]["id"].as_str().unwrap()).is_ok());
    // A move: the new order (and the groups) ride along; nothing's content changed.
    rig.handle
        .edit(Edit::Move {
            item_ids: vec![b],
            position: Position {
                group_id: None,
                after: None,
            },
        })
        .await
        .unwrap();
    let _ = rig
        .handle
        .edit(Edit::Move {
            item_ids: vec![a],
            position: Position::end(None),
        })
        .await
        .unwrap();
    let p = next_show(&mut stream).await;
    let p = if p["orderChanged"] == true {
        p
    } else {
        next_show(&mut stream).await
    };
    assert_eq!(p["orderChanged"], true);
    assert_eq!(p["order"], json!([b, a]));
    assert_eq!(p["groups"], json!([]));
    assert_eq!(p["items"], json!([]));
    // A group op: the groups (and order) even though no item's content changed.
    let g = Group {
        id: uuid::Uuid::now_v7(),
        name: "Pregame".into(),
        collapsed: false,
    };
    rig.handle
        .edit(Edit::AddGroup { group: g.clone() })
        .await
        .unwrap();
    let p = next_show(&mut stream).await;
    assert_eq!(p["groups"][0]["name"], "Pregame");
    assert_eq!(p["order"], json!([b, a]));
    // Take ID keys: only when they changed.
    rig.handle
        .edit(Edit::PutTakeIdKey {
            replace: None,
            binding: TakeIdKey {
                key: "F1".into(),
                take_id: 1,
                action: KeyAction::CueAndTake,
            },
        })
        .await
        .unwrap();
    let p = next_show(&mut stream).await;
    assert_eq!(
        p["takeIdKeys"],
        json!([{"key": "F1", "takeId": 1, "action": "cueAndTake"}])
    );
    assert!(p.get("order").is_none(), "{p}");
}
