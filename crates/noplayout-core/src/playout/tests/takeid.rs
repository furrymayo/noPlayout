//! Decision 8 and D-032 (b): the Take ID routes, their UI.md §2.10 errors, the RossTalk cue
//! override, Take ID keys, and "nothing sent on any error".

use super::rig::*;
use crate::hostbus::wire::Method;
use crate::playout::*;
use crate::show::{Edit, KeyAction, TakeIdKey, Target};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn unknown_take_ids_answer_not_found_change_nothing_and_are_listed_in_health() {
    let rig = Rig::start(RigOptions::default()).await;
    rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let seq = rig.last_seq("1").await;
    for (n, call) in [
        (47u16, rig.handle.takeid_cue(47, None).await.map(|_| ())),
        (48, rig.handle.takeid_take(48).await.map(|_| ())),
        (49, rig.handle.takeid_next_step(49).await.map(|_| ())),
        (50, rig.handle.takeid_out(50).await.map(|_| ())),
        (
            51,
            rig.handle
                .takeid_action(51, "addPoints", None)
                .await
                .map(|_| ()),
        ),
    ] {
        let e = call.unwrap_err();
        assert_eq!(e.kind, ErrorKind::NotFound);
        assert_eq!(e.message, format!("No item {n} in this show"));
    }
    assert_eq!(rig.last_seq("1").await, seq);
    let health = rig.health.snapshot().playout.unwrap();
    assert_eq!(
        health
            .unknown_take_ids
            .iter()
            .map(|u| u.take_id)
            .collect::<Vec<_>>(),
        vec![47, 48, 49, 50, 51]
    );
    assert!(health.unknown_take_ids.iter().all(|u| u.at_utc_ms > 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn takeid_take_cues_and_takes_in_one_and_the_item_ops_need_it_on_air() {
    let rig = Rig::start(RigOptions::default()).await;
    let m = rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    let n = rig.take_id(m).await;
    let seq = rig.last_seq("1").await;
    for e in [
        rig.handle.takeid_next_step(n).await.unwrap_err(),
        rig.handle.takeid_out(n).await.unwrap_err(),
        rig.handle.takeid_action(n, "x", None).await.unwrap_err(),
    ] {
        assert_eq!(e.kind, ErrorKind::NotOnAir);
        assert_eq!(e.message, format!("{n} Matchup isn't on air"));
    }
    assert_eq!(rig.last_seq("1").await, seq, "nothing sent");
    let take = rig.handle.takeid_take(n).await.unwrap();
    assert_eq!(take.item_id, m);
    rig.settle().await;
    assert_eq!(
        rig.page("1").methods(),
        vec![Method::Load, Method::PlayAction]
    );
    assert_eq!(rig.on_layer("1", 2).await.unwrap().current_step, Some(0));
    rig.handle.takeid_next_step(n).await.unwrap();
    rig.settle().await;
    assert_eq!(rig.on_layer("1", 2).await.unwrap().current_step, Some(1));
    rig.handle.takeid_out(n).await.unwrap();
    rig.settle().await;
    assert!(rig.wait_gone("1", 2).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn takeid_action_validates_the_payload_and_sends_nothing_on_error() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    let n = rig.take_id(s).await;
    rig.handle.takeid_take(n).await.unwrap();
    rig.settle().await;
    let journal_len = || async { rig.on_layer("1", 1).await.unwrap().journal_len };
    let before = journal_len().await;
    let e = rig
        .handle
        .takeid_action(n, "addPoints", Some(json!({"team": "nobody", "points": 9})))
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::Invalid, "Check the highlighted fields.")
    );
    let mut paths: Vec<&str> = e.fields.iter().map(|f| f.path.as_str()).collect();
    paths.sort();
    assert_eq!(paths, vec!["/points", "/team"]);
    let e = rig
        .handle
        .takeid_action(n, "bogus", None)
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (
            ErrorKind::Invalid,
            "This graphic has no action called bogus."
        )
    );
    assert_eq!(
        journal_len().await,
        before,
        "refusals are not journalled (§2.13.2)"
    );
    let ok = rig
        .handle
        .takeid_action(n, "addPoints", Some(json!({"team": "home", "points": 2})))
        .await
        .unwrap();
    assert_eq!(ok.result.await.unwrap().status_code, 200);
    rig.handle
        .takeid_action(n, "startClock", None)
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(journal_len().await, before + 2);
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["homeScore"], 2);
    // The pinned-action path (D-032 a) is the same op on the item's on-air instance.
    rig.handle
        .custom_action(
            ActionTarget::Item { item_id: s },
            "addPoints",
            Some(json!({"team": "away", "points": 3})),
        )
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["awayScore"], 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn rosstalk_cue_override_plays_elsewhere_once_and_is_dropped_on_a_plain_recue() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let n = rig.take_id(s).await;
    let cue = rig
        .handle
        .takeid_cue(
            n,
            Some(Target {
                channel_id: "2".into(),
                layer: 7,
            }),
        )
        .await
        .unwrap();
    assert_eq!((cue.channel.as_str(), cue.layer), ("2", 7));
    rig.settle().await;
    assert_eq!(rig.cued("2").await.unwrap().layer, 7);
    let take = rig.handle.take(Selector::Selected).await.unwrap();
    assert_eq!((take.channel.as_str(), take.layer), ("2", 7));
    rig.settle().await;
    assert!(rig.on_layer("2", 7).await.is_some());
    assert!(rig.on_layer("1", 1).await.is_none());
    // Re-cued without an override: back to the item's own target, the item untouched.
    rig.handle.takeid_cue(n, None).await.unwrap();
    rig.settle().await;
    assert_eq!(rig.cued("1").await.unwrap().layer, 1);
    let take = rig.handle.take(Selector::Selected).await.unwrap();
    assert_eq!((take.channel.as_str(), take.layer), ("1", 1));
    let doc = rig.handle.document().await.unwrap();
    let item = doc.items.iter().find(|i| i.id == s).unwrap();
    assert_eq!(
        (item.target.channel_id.as_str(), item.target.layer),
        ("1", 1)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn take_id_keys_resolve_through_cue_and_cue_and_take() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let m = rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    let (ns, nm) = (rig.take_id(s).await, rig.take_id(m).await);
    for (key, take_id, action) in [
        ("F1", ns, KeyAction::Cue),
        ("F2", nm, KeyAction::CueAndTake),
        ("F3", 47, KeyAction::Cue),
    ] {
        rig.handle
            .edit(Edit::PutTakeIdKey {
                replace: None,
                binding: TakeIdKey {
                    key: key.into(),
                    take_id,
                    action,
                },
            })
            .await
            .unwrap();
    }
    let k = rig.handle.take_id_key("F1").await.unwrap();
    assert!(k.take.is_none() && k.cue.item_id == s);
    let k = rig.handle.take_id_key("F2").await.unwrap();
    assert_eq!(k.take.unwrap().item_id, m);
    let e = rig.handle.take_id_key("F3").await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotFound, "No item 47 in this show")
    );
    let e = rig.handle.take_id_key("F9").await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotFound, "Take ID key not found.")
    );
    rig.settle().await;
    assert!(rig.on_layer("1", 2).await.is_some());
    assert!(rig.cued("1").await.is_none(), "F2's take used the preload");
}
