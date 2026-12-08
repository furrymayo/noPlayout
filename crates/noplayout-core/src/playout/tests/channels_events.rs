//! Events contract v2: every authoritative channel slice change is revisioned, regardless
//! of whether it came from rundown transport, a page Result, OGraf, restore or channel life.
use super::rig::*;
use crate::playout::*;
use crate::show::Edit;
use serde_json::{Value, json};
use std::time::Duration;

pub(super) async fn channels_after(rig: &Rig, stream: &mut EventStream, floor: u64) -> Value {
    let snapshot = rig.handle.snapshot().await.unwrap();
    let expected = serde_json::to_value(&snapshot.channels).unwrap();
    assert!(snapshot.rev > floor, "channel changes must bump rev");
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match stream.next().await.unwrap() {
                Delivery::Event(e)
                    if e.kind == EventKind::Channels
                        && e.rev > floor
                        && e.payload["channels"] == expected =>
                {
                    assert!(
                        e.rev <= snapshot.rev,
                        "event belongs to this snapshot or earlier"
                    );
                    return e.payload;
                }
                _ => {}
            }
        }
    })
    .await
    .expect("a channels event matching the authoritative snapshot")
}

#[tokio::test(flavor = "multi_thread")]
async fn channels_events_cover_cue_uncue_take_step_out_dispose_and_clear() {
    let rig = Rig::start(RigOptions::default()).await;
    let item = rig.add("Matchup", &hash('b'), "1", 3, json!({})).await;
    let mut stream = rig.handle.subscribe();
    let floor = rig.handle.snapshot().await.unwrap().rev;
    rig.handle.cue(item).await.unwrap();
    rig.settle().await;
    let cue = channels_after(&rig, &mut stream, floor).await;
    assert_eq!(cue["channels"]["1"]["cued"]["itemId"], item.to_string());

    let floor = rig.handle.snapshot().await.unwrap().rev;
    rig.handle
        .take(Selector::Selected)
        .await
        .unwrap()
        .play
        .result
        .await
        .unwrap();
    rig.settle().await;
    let taken = channels_after(&rig, &mut stream, floor).await;
    assert!(taken["channels"]["1"]["cued"].is_null());
    assert_eq!(taken["channels"]["1"]["onAir"][0]["step"], 0);

    let floor = rig.handle.snapshot().await.unwrap().rev;
    rig.handle
        .next_step(None)
        .await
        .unwrap()
        .result
        .await
        .unwrap();
    rig.settle().await;
    let stepped = channels_after(&rig, &mut stream, floor).await;
    assert_eq!(stepped["channels"]["1"]["onAir"][0]["step"], 1);
    // A defined currentStep is not OGraf's atEnd sentinel, even on the final numbered step.
    assert_eq!(stepped["channels"]["1"]["onAir"][0]["atEnd"], false);

    let floor = rig.handle.snapshot().await.unwrap().rev;
    rig.handle.out(None).await.unwrap().result.await.unwrap();
    assert!(rig.wait_gone("1", 3).await);
    rig.settle().await;
    assert_eq!(
        channels_after(&rig, &mut stream, floor).await["channels"]["1"]["onAir"],
        json!([])
    );

    rig.handle
        .take(Selector::Item { item_id: item })
        .await
        .unwrap();
    rig.settle().await;
    // Drain earlier events through the last matching state before checking CLEAR.
    channels_after(&rig, &mut stream, floor).await;
    let floor = rig.handle.snapshot().await.unwrap().rev;
    rig.handle.clear_all().await.unwrap();
    rig.settle().await;
    assert_eq!(
        channels_after(&rig, &mut stream, floor).await["channels"]["1"]["onAir"],
        json!([])
    );

    rig.handle.cue(item).await.unwrap();
    rig.settle().await;
    channels_after(&rig, &mut stream, floor).await;
    let floor = rig.handle.snapshot().await.unwrap().rev;
    rig.handle
        .edit(Edit::Delete {
            item_ids: vec![item],
        })
        .await
        .unwrap();
    rig.settle().await;
    assert!(channels_after(&rig, &mut stream, floor).await["channels"]["1"]["cued"].is_null());
}

#[tokio::test(flavor = "multi_thread")]
async fn channels_events_cover_show_open_cue_cleanup_and_channel_add_remove() {
    let rig = Rig::start(RigOptions::default()).await;
    let first = rig.handle.snapshot().await.unwrap().show.id;
    let item = rig.add("Matchup", &hash('b'), "1", 3, json!({})).await;
    rig.handle.cue(item).await.unwrap();
    rig.settle().await;
    let mut stream = rig.handle.subscribe();
    let floor = rig.handle.snapshot().await.unwrap().rev;
    rig.handle.new_show("Second").await.unwrap();
    rig.settle().await;
    assert!(channels_after(&rig, &mut stream, floor).await["channels"]["1"]["cued"].is_null());
    rig.handle.open_show(first).await.unwrap();
    rig.handle.cue(item).await.unwrap();
    rig.settle().await;
    let mut stream = rig.handle.subscribe();
    let floor = rig.handle.snapshot().await.unwrap().rev;
    let second = rig.handle.new_show("Third").await.unwrap().id;
    rig.handle.open_show(first).await.unwrap();
    rig.handle.cue(item).await.unwrap();
    rig.handle.open_show(second).await.unwrap();
    rig.settle().await;
    assert!(channels_after(&rig, &mut stream, floor).await["channels"]["1"]["cued"].is_null());

    let floor = rig.handle.snapshot().await.unwrap().rev;
    assert!(rig.bus.add_channel("3"));
    rig.settle().await;
    assert!(channels_after(&rig, &mut stream, floor).await["channels"]["3"].is_object());
    let floor = rig.handle.snapshot().await.unwrap().rev;
    assert!(rig.bus.remove_channel("3").await);
    rig.settle().await;
    assert!(
        channels_after(&rig, &mut stream, floor).await["channels"]
            .get("3")
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn channels_event_follows_a_renderer_result_not_just_transport_dispatch() {
    use crate::hostbus::wire::{HostDown, HostUp, Method, PageResult, Register, Role};
    let rig = Rig::start(RigOptions {
        program_pages: vec![],
        ..RigOptions::default()
    })
    .await;
    let ch = rig.bus.channel("1").unwrap();
    let inc = ch.new_incarnation("page-test".into()).await.unwrap();
    ch.promote(inc).await;
    let mut page = rig
        .bus
        .attach_page(
            "1",
            true,
            Register {
                channel: "1".into(),
                role: Role::Program,
                host_version: "0.0.1".into(),
                last_seq: None,
                inc: Some(inc),
                token: Some("page-test".into()),
            },
        )
        .await
        .unwrap();
    let item = rig.add("Matchup", &hash('b'), "1", 3, json!({})).await;
    let take = rig
        .handle
        .take(Selector::Item { item_id: item })
        .await
        .unwrap();
    let play = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match page.recv().await.unwrap().unwrap() {
                HostDown::Snapshot(s) => page.send(HostUp::Synced { seq: s.last_seq }).await,
                HostDown::Action(a) if a.method == Method::PlayAction => break a,
                HostDown::Action(a) => {
                    page.send(HostUp::Result(PageResult {
                        seq: a.seq,
                        instance_id: a.instance_id,
                        generation: a.generation,
                        status_code: 200,
                        status_message: None,
                        current_step: None,
                        payload: None,
                        replay: false,
                    }))
                    .await
                }
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    let before = rig.handle.snapshot().await.unwrap();
    assert_eq!(before.channels["1"].on_air[0].step, None);
    let mut stream = rig.handle.subscribe();
    // A real active-page Result, held independently of the request/response path.
    page.send(HostUp::Result(PageResult {
        seq: play.seq,
        instance_id: play.instance_id,
        generation: play.generation,
        status_code: 200,
        status_message: None,
        current_step: Some(0),
        payload: None,
        replay: false,
    }))
    .await;
    take.play.result.await.unwrap();
    rig.settle().await;
    assert_eq!(
        channels_after(&rig, &mut stream, before.rev).await["channels"]["1"]["onAir"][0]["step"],
        0
    );
    let floor = rig.handle.snapshot().await.unwrap().rev;
    let next = rig
        .handle
        .instance_play("1", 3, Some(1), None, false, None)
        .await
        .unwrap();
    let mut stream = rig.handle.subscribe();
    // OGraf signals its end by omitting currentStep, independently of stepCount.
    page.send(HostUp::Result(PageResult {
        seq: next.dispatched.seq,
        instance_id: next.dispatched.instance_id,
        generation: next.dispatched.generation,
        status_code: 200,
        status_message: None,
        current_step: None,
        payload: None,
        replay: false,
    }))
    .await;
    next.result.await.unwrap();
    rig.settle().await;
    assert_eq!(
        channels_after(&rig, &mut stream, floor).await["channels"]["1"]["onAir"][0]["atEnd"],
        true
    );
}
