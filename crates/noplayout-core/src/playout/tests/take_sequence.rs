//! D7: the actor, not any controller's arrival order, owns the process-wide take order.
use super::channels_events::channels_after;
use super::rig::*;
use crate::playout::*;
use serde_json::json;

fn seq(snapshot: &PlayoutSnapshot, channel: &str, layer: u32) -> u64 {
    let wire = serde_json::to_value(snapshot).unwrap();
    wire["channels"][channel]["onAir"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["layer"] == layer)
        .unwrap()["takeSeq"]
        .as_u64()
        .expect("every on-air entry carries a u64 takeSeq")
}

#[tokio::test(flavor = "multi_thread")]
async fn take_sequence_is_process_wide_and_survives_snapshot_channels_step_and_out() {
    let rig = Rig::start(RigOptions::default()).await;
    let a = rig.add("A", &hash('b'), "1", 1, json!({})).await;
    let b = rig.add("B", &hash('b'), "1", 3, json!({})).await;
    let c = rig.add("C", &hash('b'), "2", 1, json!({})).await;
    rig.handle
        .take(Selector::Item { item_id: a })
        .await
        .unwrap();
    rig.settle().await;
    let first = seq(&rig.handle.snapshot().await.unwrap(), "1", 1);
    assert!(first > 0);
    rig.handle
        .take(Selector::Item { item_id: c })
        .await
        .unwrap();
    rig.settle().await;
    let second = seq(&rig.handle.snapshot().await.unwrap(), "2", 1);
    assert!(second > first, "sequence is not per-channel");
    let floor = rig.handle.snapshot().await.unwrap().rev;
    let mut stream = rig.handle.subscribe();
    rig.handle
        .take(Selector::Item { item_id: b })
        .await
        .unwrap();
    rig.settle().await;
    let third = seq(&rig.handle.snapshot().await.unwrap(), "1", 3);
    assert!(third > second);
    let frame = channels_after(&rig, &mut stream, floor).await;
    let entries = frame["channels"]["1"]["onAir"].as_array().unwrap();
    assert_eq!(
        entries.iter().find(|e| e["layer"] == 3).unwrap()["takeSeq"],
        third
    );
    rig.handle
        .next_step(Some(Selector::Layer {
            channel: "1".into(),
            layer: 3,
        }))
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(seq(&rig.handle.snapshot().await.unwrap(), "1", 3), third);
    rig.handle
        .instance_load("2", 5, &hash('b'), None)
        .await
        .unwrap();
    rig.settle().await;
    let direct = seq(&rig.handle.snapshot().await.unwrap(), "2", 5);
    assert!(
        direct > third,
        "direct API occupancy participates in actor order"
    );
    rig.handle
        .instance_play("2", 5, None, None, false, None)
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(seq(&rig.handle.snapshot().await.unwrap(), "2", 5), direct);
    rig.handle.clear_layer(Some(("2".into(), 5))).await.unwrap();
    rig.settle().await;
    let remaining = serde_json::to_value(rig.handle.snapshot().await.unwrap()).unwrap();
    assert!(
        remaining["channels"]["2"]["onAir"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["takeSeq"] != direct)
    );
    rig.handle
        .take(Selector::Item { item_id: a })
        .await
        .unwrap();
    rig.settle().await;
    assert!(
        seq(&rig.handle.snapshot().await.unwrap(), "1", 1) > direct,
        "counter never resets on removal or retake"
    );
    rig.handle.shutdown().await;
}
