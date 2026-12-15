//! ADR 0127 §3–6: the command map on D1's rig. Framebuffer → channel, Take ID and layer
//! ranges, the GPI rule, NEXT at the last item, LAYEROFF ranges, UNCUE not supported.

use crate::playout::ErrorKind;
use crate::playout::tests::rig::*;
use crate::rosstalk::exec::*;
use crate::rosstalk::parser::Command;
use crate::rosstalk::parser::{Parsed, parse};
use serde_json::json;

fn command(line: &str) -> Command {
    match parse(line.as_bytes()) {
        Parsed::Command(c) => c,
        other => panic!("{line:?} → {other:?}"),
    }
}

async fn run(rig: &Rig, line: &str) -> Outcome {
    let out = execute(&command(line), &rig.handle).await;
    rig.settle().await;
    out
}

#[test]
fn framebuffer_maps_to_channel_plus_one_in_one_place() {
    assert_eq!(channel_of_framebuffer(0), "1");
    assert_eq!(channel_of_framebuffer(3), "4");
    assert_eq!(channel_of_framebuffer(u64::MAX), u64::MAX.to_string());
}

#[test]
fn gpi_rule_is_take_unless_state_zero() {
    assert_eq!(gpi_take_id(5, None), Some(5));
    assert_eq!(gpi_take_id(5, Some(1)), Some(5));
    assert_eq!(gpi_take_id(5, Some(7)), Some(5));
    assert_eq!(gpi_take_id(5, Some(0)), None);
}

#[test]
fn ranges_are_checked_here_with_plain_words() {
    assert_eq!(take_id(0), Ok(0));
    assert_eq!(take_id(9999), Ok(9999));
    assert_eq!(take_id(65535), Ok(65535));
    assert_eq!(take_id(65536), Err("No item 65536 in this show".to_owned()));
    assert_eq!(
        take_id(4_294_967_296),
        Err("No item 4294967296 in this show".to_owned())
    );
    assert_eq!(layer(1), Ok(1));
    assert_eq!(layer(998), Ok(998));
    for l in [0, -1, -999, 999, 1000, i64::MAX, i64::MIN] {
        assert_eq!(
            layer(l),
            Err(format!("Layer {l} isn't between 1 and 998.")),
            "{l}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cue_take_seqi_seqo_focus_upnext_act_by_take_id_with_overrides() {
    let rig = Rig::start(RigOptions::default()).await;
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let n = rig.take_id(s).await;
    // CUE id:fb:layer → cued on channel fb+1 at that layer.
    assert_eq!(run(&rig, &format!("CUE {n}:1:7")).await, Outcome::Done);
    assert_eq!(rig.cued("2").await.unwrap().layer, 7);
    // CUE id:fb → the item's own layer on the other channel.
    assert_eq!(run(&rig, &format!("CUE {n}:1")).await, Outcome::Done);
    assert_eq!(rig.cued("2").await.unwrap().layer, 1);
    // FOCUS / UPNEXT → plain cue on the item's own target.
    assert_eq!(run(&rig, &format!("FOCUS {n}")).await, Outcome::Done);
    assert_eq!(rig.cued("1").await.unwrap().layer, 1);
    assert!(rig.cued("2").await.is_none());
    assert_eq!(run(&rig, &format!("UPNEXT {n}")).await, Outcome::Done);
    // TAKE id:fb:layer → on air there.
    assert_eq!(run(&rig, &format!("TAKE {n}:1:5")).await, Outcome::Done);
    assert!(rig.on_layer("2", 5).await.is_some());
    // SEQI id:layer → the item's own channel, that layer.
    assert_eq!(run(&rig, &format!("SEQI {n}:3")).await, Outcome::Done);
    assert!(rig.on_layer("1", 3).await.is_some());
    // SEQI id → own target.
    assert_eq!(run(&rig, &format!("SEQI {n}")).await, Outcome::Done);
    assert!(rig.on_layer("1", 1).await.is_some());
    // SEQO id → OUT the item's on-air instance (the most recent take).
    assert_eq!(run(&rig, &format!("SEQO {n}")).await, Outcome::Done);
    assert!(rig.wait_gone("1", 1).await);
    // CUE with no arguments re-cues the selection.
    assert_eq!(run(&rig, "CUE").await, Outcome::Done);
    assert!(rig.cued("1").await.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_take_ids_and_out_of_range_numbers_are_refused_with_the_same_words() {
    let rig = Rig::start(RigOptions::default()).await;
    rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let seq = rig.last_seq("1").await;
    assert_eq!(
        run(&rig, "TAKE 47:0:1").await,
        Outcome::Refused("No item 47 in this show".into())
    );
    assert_eq!(
        run(&rig, "TAKE 0").await,
        Outcome::Refused("No item 0 in this show".into())
    );
    assert_eq!(
        run(&rig, "CUE 10000").await,
        Outcome::Refused("No item 10000 in this show".into())
    );
    assert_eq!(
        run(&rig, "GPI 4294967296").await,
        Outcome::Refused("No item 4294967296 in this show".into())
    );
    assert_eq!(
        run(&rig, "SEQO 999999999").await,
        Outcome::Refused("No item 999999999 in this show".into())
    );
    assert_eq!(
        run(&rig, "TAKE 1:0:0").await,
        Outcome::Refused("Layer 0 isn't between 1 and 998.".into())
    );
    assert_eq!(
        run(&rig, "CUE 1:0:-5").await,
        Outcome::Refused("Layer -5 isn't between 1 and 998.".into())
    );
    assert_eq!(
        run(&rig, "CLFB 0:999").await,
        Outcome::Refused("Layer 999 isn't between 1 and 998.".into())
    );
    // A framebuffer with no channel behind it.
    assert_eq!(
        run(&rig, "CLFB 7").await,
        Outcome::Refused("Channel 8 isn't running.".into())
    );
    assert_eq!(
        run(&rig, "TAKE 1:7").await,
        Outcome::Refused("Channel 8 isn't running.".into())
    );
    // A held channel.
    rig.gate.hold("1", true);
    assert_eq!(
        run(&rig, "TAKE 1").await,
        Outcome::Refused("Settings for Channel 1 are being applied. Try again in a moment.".into())
    );
    rig.gate.hold("1", false);
    assert_eq!(rig.last_seq("1").await, seq, "nothing sent");
    // Take IDs D1 can hold are listed in its Health; the others never reach it.
    let listed: Vec<u16> = rig
        .health
        .snapshot()
        .playout
        .unwrap()
        .unknown_take_ids
        .iter()
        .map(|u| u.take_id)
        .collect();
    assert_eq!(listed, vec![47, 0, 10000]);
}

#[tokio::test(flavor = "multi_thread")]
async fn read_next_up_down_follow_the_selection() {
    let rig = Rig::start(RigOptions::default()).await;
    let a = rig.add("A", &hash('a'), "1", 1, json!({})).await;
    let b = rig.add("B", &hash('b'), "1", 2, json!({})).await;
    assert_eq!(
        run(&rig, "READ").await,
        Outcome::Refused("Nothing is selected.".into())
    );
    assert_eq!(run(&rig, "DOWN").await, Outcome::Done);
    assert_eq!(rig.handle.snapshot().await.unwrap().selected, Some(a));
    assert_eq!(run(&rig, "READ").await, Outcome::Done);
    assert!(rig.on_layer("1", 1).await.is_some());
    // NEXT: take A again and cue B.
    assert_eq!(run(&rig, "NEXT").await, Outcome::Done);
    assert_eq!(rig.handle.snapshot().await.unwrap().selected, Some(b));
    assert_eq!(rig.cued("1").await.unwrap().layer, 2);
    // NEXT at the last item: the take happens, the advance is a note.
    assert_eq!(
        run(&rig, "NEXT").await,
        Outcome::Note("This is the last item.".into())
    );
    assert!(rig.on_layer("1", 2).await.is_some());
    assert_eq!(run(&rig, "UP").await, Outcome::Done);
    assert_eq!(rig.handle.snapshot().await.unwrap().selected, Some(a));
    assert_eq!(run(&rig, "UP").await, Outcome::Done);
    assert_eq!(rig.handle.snapshot().await.unwrap().selected, Some(a));
}

#[tokio::test(flavor = "multi_thread")]
async fn clears_layer_offs_gpi_and_unsupported_commands() {
    let rig = Rig::start(RigOptions::default()).await;
    let a = rig.add("A", &hash('a'), "1", 1, json!({})).await;
    let b = rig.add("B", &hash('b'), "1", 2, json!({})).await;
    let c = rig.add("C", &hash('c'), "2", 3, json!({})).await;
    let (na, nb, nc) = (
        rig.take_id(a).await,
        rig.take_id(b).await,
        rig.take_id(c).await,
    );
    rig.test_pattern_on("1").await;
    rig.settle().await;
    // GPI n = TAKE n; GPI n:0 is ignored.
    assert_eq!(run(&rig, &format!("GPI {na:02}")).await, Outcome::Done);
    assert!(rig.on_layer("1", 1).await.is_some());
    assert_eq!(
        run(&rig, &format!("GPI {nb}:0")).await,
        Outcome::Ignored("GPI state 0")
    );
    assert!(rig.on_layer("1", 2).await.is_none());
    assert_eq!(run(&rig, &format!("GPI {nb}:1")).await, Outcome::Done);
    assert_eq!(run(&rig, &format!("TAKE {nc}")).await, Outcome::Done);
    assert!(rig.on_layer("1", 2).await.is_some());
    assert!(rig.on_layer("2", 3).await.is_some());
    // CLFB fb:layer → OUT that layer.
    assert_eq!(run(&rig, "CLFB 0:2").await, Outcome::Done);
    assert!(rig.wait_gone("1", 2).await);
    // LAYEROFF fb:l1:l2 → OUT each layer in the range; empty layers are counted, not refused.
    assert_eq!(run(&rig, &format!("GPI {nb}")).await, Outcome::Done);
    assert_eq!(
        run(&rig, "LAYEROFF 0:1:4").await,
        Outcome::Note("2 layer(s) taken off, 2 empty".into())
    );
    assert!(rig.wait_gone("1", 1).await && rig.wait_gone("1", 2).await);
    assert_eq!(
        run(&rig, "LAYEROFF 0:4:1").await,
        Outcome::Refused("The layer range ends before it starts.".into())
    );
    assert_eq!(
        run(&rig, "LAYEROFF 0:5").await,
        Outcome::Refused("Nothing is on air on Channel 1 · Layer 5.".into())
    );
    // CLFB fb → clear the channel's layers except 999 (the test pattern stays).
    assert_eq!(run(&rig, &format!("GPI {na}")).await, Outcome::Done);
    assert_eq!(run(&rig, "CLFB 0").await, Outcome::Done);
    assert!(rig.wait_gone("1", 1).await);
    assert!(rig.on_layer("1", 999).await.is_some());
    assert!(
        rig.on_layer("2", 3).await.is_some(),
        "other channel untouched"
    );
    // CLRA / CRLA → clear all, 999 untouched.
    assert_eq!(run(&rig, &format!("GPI {na}")).await, Outcome::Done);
    assert_eq!(run(&rig, "CRLA").await, Outcome::Done);
    assert!(rig.wait_gone("1", 1).await && rig.wait_gone("2", 3).await);
    assert!(rig.on_layer("1", 999).await.is_some());
    assert_eq!(run(&rig, "CLRA").await, Outcome::Done);
    // UNCUE / UNCUEALL: not supported, nothing sent.
    rig.handle.cue(a).await.unwrap();
    rig.settle().await;
    let seq = rig.last_seq("1").await;
    assert_eq!(
        run(&rig, &format!("UNCUE {na}")).await,
        Outcome::Ignored("This RossTalk command isn't supported by noPlayout.")
    );
    assert_eq!(
        run(&rig, "UNCUEALL").await,
        Outcome::Ignored("This RossTalk command isn't supported by noPlayout.")
    );
    assert_eq!(rig.last_seq("1").await, seq);
    assert!(rig.cued("1").await.is_some());
    // A refused op's kind is not matched by string anywhere above the handle.
    let e = rig.handle.out_layer("1", 7).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotOnAir);
}
