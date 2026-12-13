use super::rig::*;
use crate::playout::*;
use crate::show::{Edit, Show};
use serde_json::{Value, json};
use std::time::Duration;
fn draft(value: Value) -> noplayout_datasource::VariableDraft {
    serde_json::from_value(value).unwrap()
}
#[tokio::test(start_paused = true)]
async fn variable_op_alone_autosaves_without_revision_or_show_event_and_undo_keeps_it() {
    let fs = Rig::fault_fs();
    let rig = Rig::start(RigOptions {
        fs: std::sync::Arc::new(fs.clone()),
        ..RigOptions::default()
    })
    .await;
    rig.settle().await;
    let before = rig.handle.snapshot().await.unwrap();
    let mut events = rig.handle.subscribe();
    rig.handle
        .variable_create(draft(json!({"name":"Score","type":"number","start":0})))
        .await
        .unwrap();
    rig.handle.variable_add("score", 2).await.unwrap();
    assert_eq!(
        rig.handle.snapshot().await.unwrap().show.revision,
        before.show.revision
    );
    tokio::time::sleep(AUTOSAVE_DEBOUNCE * 2).await;
    rig.settle().await;
    let path = rig
        .dir
        .join("shows")
        .join(format!("{}{}", before.show.id, SHOW_SUFFIX));
    let bytes = fs.files()[&path].clone();
    let saved = Show::from_json(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(&saved.variables[0]).unwrap()["value"],
        2
    );
    // Drain precisely through the current revision: no variable operation emits a show event.
    let ceiling = rig.handle.snapshot().await.unwrap().rev;
    loop {
        let Delivery::Event(e) = events.next().await.unwrap() else {
            panic!()
        };
        assert_ne!(e.kind, EventKind::Show);
        if e.rev == ceiling {
            break;
        }
    }
    rig.handle
        .edit(Edit::RenameShow {
            name: "Edited".into(),
        })
        .await
        .unwrap();
    rig.handle.variable_add("score", 2).await.unwrap();
    rig.handle.undo().await.unwrap();
    assert_eq!(
        rig.handle.variables().await.unwrap().variables[0].display,
        "4"
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn zero_timer_stops_once_and_at_zero_and_no_tick_events() {
    let rig = Rig::start(RigOptions::default()).await;
    rig.handle
        .variable_create(draft(
            json!({"name":"Shot","type":"clock","direction":"down","resetValuesMs":[120]}),
        ))
        .await
        .unwrap();
    let mut events = rig.handle.subscribe();
    rig.handle.variable_start("shot").await.unwrap();
    let mut states = vec![];
    tokio::time::timeout(Duration::from_secs(5), async {
        while states.len() < 2 {
            if let Delivery::Event(e) = events.next().await.unwrap()
                && e.kind == EventKind::VariableChanged
            {
                states.push(e.payload);
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(states[0]["variable"]["running"], true);
    assert_eq!(states[1]["variable"]["running"], false);
    assert_eq!(states[1]["variable"]["valueMs"], 0);
    assert_eq!(states[1]["variable"]["anchorServerUs"], Value::Null);
    let after = rig.handle.variables().await.unwrap().variables[0].clone();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(rig.handle.variables().await.unwrap().variables[0], after);
}
#[tokio::test(start_paused = true)]
async fn running_clock_emits_nothing_during_simulated_three_seconds() {
    let rig = Rig::start(RigOptions::default()).await;
    rig.handle
        .variable_create(draft(
            json!({"name":"Up","type":"clock","direction":"up","resetValuesMs":[0]}),
        ))
        .await
        .unwrap();
    rig.handle.variable_start("up").await.unwrap();
    rig.settle().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    rig.settle().await; // autosave completion first
    let before = rig.handle.variables().await.unwrap().rev;
    tokio::time::sleep(Duration::from_secs(3)).await;
    rig.settle().await;
    assert_eq!(
        rig.handle.variables().await.unwrap().rev,
        before,
        "no periodic variable events"
    );
    rig.handle.variable_stop("up").await.unwrap();
    assert!(rig.handle.variables().await.unwrap().rev > before);
}
#[tokio::test(flavor = "multi_thread")]
async fn reopen_carries_running_clock_and_replaces_store() {
    let rig = Rig::start(RigOptions::default()).await;
    rig.handle
        .variable_create(draft(
            json!({"name":"Game","type":"clock","direction":"down","resetValuesMs":[10000]}),
        ))
        .await
        .unwrap();
    rig.handle.variable_start("game").await.unwrap();
    let original = rig.handle.snapshot().await.unwrap().show.id;
    rig.handle.new_show("Other").await.unwrap();
    assert!(rig.handle.variables().await.unwrap().variables.is_empty());
    tokio::time::sleep(Duration::from_millis(100)).await;
    rig.handle.open_show(original).await.unwrap();
    let v = serde_json::to_value(&rig.handle.variables().await.unwrap().variables[0]).unwrap();
    assert_eq!(v["running"], true);
    assert!(v["valueMs"].as_i64().unwrap() < 10000);
    assert!(v.get("anchorUtcMs").is_none());
}
