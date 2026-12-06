//! The thin ops package R added for the RossTalk listener (ADR 0127 §5): `cue_selected`
//! (`CUE` with no arguments), `select_adjacent` (`UP`/`DOWN`), `takeid_cue_at` /
//! `takeid_take_at` (partial channel/layer overrides) and `out_layer` (`CLFB fb:layer`,
//! `LAYEROFF`). Every refusal asserts nothing was sent.

use super::rig::*;
use crate::hostbus::wire::Method;
use crate::playout::*;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn cue_selected_recues_the_selection_and_refuses_with_nothing_selected() {
    let rig = Rig::start(RigOptions::default()).await;
    let seq = rig.last_seq("1").await;
    let e = rig.handle.cue_selected().await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotFound, "Nothing is selected.")
    );
    assert_eq!(rig.last_seq("1").await, seq);
    let a = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle.cue(a).await.unwrap();
    rig.settle().await;
    // Already cued unchanged: the cue is a no-op that keeps the selection.
    let seq = rig.last_seq("1").await;
    let cue = rig.handle.cue_selected().await.unwrap();
    assert_eq!((cue.item_id, cue.preloaded), (a, false));
    assert_eq!(rig.last_seq("1").await, seq);
    // Taken, so the slot is empty: CUE preloads it again.
    rig.handle.take(Selector::Selected).await.unwrap();
    rig.settle().await;
    let cue = rig.handle.cue_selected().await.unwrap();
    assert!(cue.preloaded);
    rig.settle().await;
    assert!(rig.cued("1").await.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn select_adjacent_starts_at_the_first_item_moves_and_clamps_at_both_ends() {
    let rig = Rig::start(RigOptions::default()).await;
    let e = rig
        .handle
        .select_adjacent(Direction::Next)
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotFound, "This show has no items.")
    );
    let a = rig.add("A", &hash('a'), "1", 1, json!({})).await;
    let b = rig.add("B", &hash('b'), "1", 2, json!({})).await;
    let c = rig.add("C", &hash('c'), "2", 1, json!({})).await;
    // No selection yet: either direction selects the first item.
    assert_eq!(
        rig.handle
            .select_adjacent(Direction::Previous)
            .await
            .unwrap()
            .item_id,
        a
    );
    assert_eq!(rig.handle.snapshot().await.unwrap().selected, Some(a));
    for (dir, want) in [
        (Direction::Next, b),
        (Direction::Next, c),
        (Direction::Next, c),
        (Direction::Previous, b),
        (Direction::Previous, a),
        (Direction::Previous, a),
    ] {
        let cue = rig.handle.select_adjacent(dir).await.unwrap();
        assert_eq!(cue.item_id, want, "{dir:?}");
        assert_eq!(rig.handle.snapshot().await.unwrap().selected, Some(want));
    }
    rig.settle().await;
    // Selecting cues (D1's select semantics): the selected item holds its channel's slot.
    assert_eq!(rig.cued("1").await.unwrap().layer, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn takeid_cue_at_fills_the_missing_half_from_the_item_and_an_equal_override_is_plain() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let n = rig.take_id(s).await;
    let cue = rig
        .handle
        .takeid_cue_at(
            n,
            CueOverride {
                channel_id: Some("2".into()),
                layer: None,
            },
        )
        .await
        .unwrap();
    assert_eq!((cue.channel.as_str(), cue.layer), ("2", 1));
    rig.settle().await;
    assert_eq!(rig.cued("2").await.unwrap().layer, 1);
    let cue = rig
        .handle
        .takeid_cue_at(
            n,
            CueOverride {
                channel_id: None,
                layer: Some(5),
            },
        )
        .await
        .unwrap();
    assert_eq!((cue.channel.as_str(), cue.layer), ("1", 5));
    rig.settle().await;
    assert_eq!(rig.cued("1").await.unwrap().layer, 5);
    assert!(rig.cued("2").await.is_none(), "one preload per item");
    // An override equal to the item's own target is a plain cue: the following plain re-cue
    // is a no-op (nothing sent).
    rig.handle
        .takeid_cue_at(
            n,
            CueOverride {
                channel_id: Some("1".into()),
                layer: Some(1),
            },
        )
        .await
        .unwrap();
    rig.settle().await;
    let seq = rig.last_seq("1").await;
    let again = rig.handle.takeid_cue(n, None).await.unwrap();
    assert!(!again.preloaded);
    assert_eq!(rig.last_seq("1").await, seq);
    // Unknown Take ID: nothing changes, listed in Health.
    let e = rig
        .handle
        .takeid_cue_at(47, CueOverride::default())
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotFound, "No item 47 in this show")
    );
    assert_eq!(rig.last_seq("1").await, seq);
    assert_eq!(
        rig.health.snapshot().playout.unwrap().unknown_take_ids[0].take_id,
        47
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn takeid_take_at_cues_with_the_override_and_takes_there_in_one() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let n = rig.take_id(s).await;
    let take = rig
        .handle
        .takeid_take_at(
            n,
            Some(CueOverride {
                channel_id: Some("2".into()),
                layer: Some(7),
            }),
        )
        .await
        .unwrap();
    assert_eq!((take.channel.as_str(), take.layer), ("2", 7));
    rig.settle().await;
    assert!(rig.on_layer("2", 7).await.is_some());
    assert!(rig.on_layer("1", 1).await.is_none());
    assert_eq!(
        rig.page("2").methods(),
        vec![Method::Load, Method::PlayAction]
    );
    // Without an override it is the plain Take ID take, on the item's own target.
    let take = rig.handle.takeid_take_at(n, None).await.unwrap();
    assert_eq!((take.channel.as_str(), take.layer), ("1", 1));
    rig.settle().await;
    assert!(rig.on_layer("1", 1).await.is_some());
    // Unknown Take ID: NotFound, nothing sent anywhere.
    let (s1, s2) = (rig.last_seq("1").await, rig.last_seq("2").await);
    let e = rig.handle.takeid_take_at(48, None).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);
    assert_eq!((rig.last_seq("1").await, rig.last_seq("2").await), (s1, s2));
    // The reserved layer is refused before anything is sent.
    let e = rig
        .handle
        .takeid_take_at(
            n,
            Some(CueOverride {
                channel_id: None,
                layer: Some(999),
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Invalid);
    assert_eq!(rig.last_seq("1").await, s1);
}

#[tokio::test(flavor = "multi_thread")]
async fn out_layer_outs_the_instance_on_that_layer_and_refuses_an_empty_or_reserved_layer() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let n = rig.take_id(s).await;
    let seq = rig.last_seq("1").await;
    let e = rig.handle.out_layer("1", 3).await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (
            ErrorKind::NotOnAir,
            "Nothing is on air on Channel 1 · Layer 3."
        )
    );
    let e = rig.handle.out_layer("1", 999).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Invalid);
    let e = rig.handle.out_layer("9", 1).await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotFound, "Channel 9 isn't running.")
    );
    assert_eq!(rig.last_seq("1").await, seq);
    rig.handle.takeid_take(n).await.unwrap();
    rig.settle().await;
    let out = rig.handle.out_layer("1", 1).await.unwrap();
    assert_eq!(out.channel, "1");
    assert!(
        rig.wait_gone("1", 1).await,
        "disposed after the stop's result"
    );
    let methods = rig.page("1").methods();
    assert_eq!(
        &methods[methods.len() - 2..],
        &[Method::StopAction, Method::Dispose]
    );
}
