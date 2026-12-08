//! Basketball S1 acceptance against the shipped show and actual OGraf manifest.
use super::*;
use crate::playout::effective::{effective_data, fields_from_schema};
use noplayout_datasource::{VariableStore, format};
use serde_json::Value;
use std::path::PathBuf;

pub(crate) fn document() -> Show {
    Show::from_json(include_str!(
        "../../../../../fixtures/test-shows/basketball-s1.show.json"
    ))
    .unwrap()
}
pub(crate) fn manifest() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../fixtures/basketball-ograf-package/bball-scorebug/bball-scorebug.ograf.json"
    ))
    .unwrap()
}
pub(crate) async fn start(dir: Option<PathBuf>, fresh: bool) -> (Rig, Uuid) {
    let show = document();
    let item = show.items.iter().find(|i| i.take_id == 10).unwrap();
    let id = item.id;
    let graphics = Arc::new(MapGraphics::default());
    graphics.add(&item.graphic.version_hash, manifest());
    let rig = Rig::start(RigOptions {
        graphics: Some(graphics),
        dir,
        ..RigOptions::default()
    })
    .await;
    if fresh {
        let path =
            rig.dir
                .join("shows")
                .join(format!("{}{}", show.id, crate::playout::SHOW_SUFFIX));
        std::fs::write(path, serde_json::to_vec(&show).unwrap()).unwrap();
        rig.handle.open_show(show.id).await.unwrap();
    }
    (rig, id)
}

async fn current_clock_matches(rig: &Rig, page: &FakePage) {
    let state = rig.handle.variables().await.unwrap();
    let clock = state
        .variables
        .iter()
        .find(|v| v.remote_name == "game-clock")
        .unwrap();
    let actual = format::parse_clock(&page.instance_on(1).unwrap().data["gameClock"]).unwrap();
    let expected = format::parse_clock(&json!(clock.display)).unwrap();
    assert!(
        (actual - expected).abs() <= 1000,
        "page {actual} ms, variable {expected} ms"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn k_path_promotion_refreshes_score_and_clock_before_page_registration() {
    use crate::hostbus::wire::{Register, Role};
    let (rig, id) = start(None, true).await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    rig.gate.hold("1", true);
    rig.handle.variable_start("game-clock").await.unwrap();
    rig.handle.variable_add("home-score", 2).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
    let channel = rig.bus.channel("1").unwrap();
    let inc = channel.new_incarnation("s1-recovery".into()).await.unwrap();
    rig.gate.hold("1", false);
    channel.promote(inc).await;
    // Deliberately leave the replacement page unregistered while the refresh dispatches.
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    let link = rig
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
                token: Some("s1-recovery".into()),
            },
        )
        .await
        .unwrap();
    let page = FakePage::spawn(link);
    assert!(
        rig.wait_until(|| async {
            page.instance_on(1)
                .is_some_and(|i| i.data["homeScore"] == json!(2))
        })
        .await
    );
    current_clock_matches(&rig, &page).await;
    assert_eq!(page.state().snapshots, 1);
    assert!(
        page.state()
            .actions
            .iter()
            .any(|a| a.method == crate::hostbus::wire::Method::UpdateAction
                && a.params["data"].get("gameClock").is_some())
    );
    let view = rig.bus.layers_watch().borrow()["1"].clone();
    assert_eq!(view.active_incarnation, Some(inc));
    assert!(
        serde_json::to_value(view)
            .unwrap()
            .get("activeIncarnation")
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn cold_restore_reopens_persisted_scores_and_refreshes_running_clock() {
    let (mut rig, id) = start(None, true).await;
    rig.handle.variable_add("home-score", 12).await.unwrap();
    rig.handle.variable_start("game-clock").await.unwrap();
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    let dir = std::mem::take(&mut rig.dir);
    rig.handle.shutdown().await;
    drop(rig);
    tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
    let (rig, _) = start(Some(dir), false).await;
    assert!(rig.handle.restore_offer().await.unwrap().is_some());
    let result = rig.handle.restore(true).await.unwrap();
    assert!(result.accepted && result.failed.is_empty());
    assert!(
        rig.wait_until(|| async {
            rig.page("1").state().actions.iter().any(|a| {
                a.method == crate::hostbus::wire::Method::UpdateAction
                    && a.params["data"].get("gameClock").is_some()
            })
        })
        .await
    );
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["homeScore"],
        json!(12)
    );
    assert_ne!(
        rig.page("1").instance_on(1).unwrap().data["gameClock"],
        "20:00"
    );
    assert_eq!(
        rig.page("1")
            .state()
            .actions
            .iter()
            .filter(|a| a.method == crate::hostbus::wire::Method::UpdateAction)
            .count(),
        1,
        "one initial recovery refresh before the next display boundary"
    );
    let variables = rig.handle.variables().await.unwrap();
    assert!(matches!(
        variables.variables[0].data,
        VariableViewData::Clock { running: true, .. }
    ));
    current_clock_matches(&rig, rig.page("1")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn out_take_keeps_scores_period_fouls_and_clock_runs_while_off_air() {
    let (rig, id) = start(None, true).await;
    rig.handle.variable_add("home-score", 2).await.unwrap();
    rig.handle
        .variable_set("period", json!("2ND"))
        .await
        .unwrap();
    rig.handle.variable_add("home-fouls", 3).await.unwrap();
    rig.handle.variable_start("game-clock").await.unwrap();
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    let initial = rig.page("1").instance_on(1).unwrap().data["gameClock"].clone();
    rig.handle
        .out(Some(Selector::Item { item_id: id }))
        .await
        .unwrap();
    assert!(rig.wait_gone("1", 1).await);
    let seq = rig.last_seq("1").await;
    tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
    assert_eq!(rig.last_seq("1").await, seq, "no off-air tick stream");
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    let data = rig.page("1").instance_on(1).unwrap().data;
    assert_eq!(data["homeScore"], 2);
    assert_eq!(data["period"], "2ND");
    assert_eq!(data["homeFouls"], 3);
    assert!(
        format::parse_clock(&data["gameClock"]).unwrap() < format::parse_clock(&initial).unwrap()
    );
    current_clock_matches(&rig, rig.page("1")).await;
}

#[tokio::test]
async fn frozen_recovery_only_marks_differing_linked_keys_pending() {
    let (rig, id) = start(None, true).await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    rig.handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        })
        .await
        .unwrap();
    rig.handle.variable_add("home-score", 2).await.unwrap();
    rig.handle.discard_pending(id).await.unwrap();
    assert!(
        !rig.handle
            .snapshot()
            .await
            .unwrap()
            .pending
            .contains_key(&id)
    );
    let seq = rig.last_seq("1").await;
    let channel = rig.bus.channel("1").unwrap();
    let inc = channel
        .new_incarnation("frozen-recovery".into())
        .await
        .unwrap();
    channel.promote(inc).await;
    assert!(
        rig.wait_until(|| async {
            rig.handle
                .snapshot()
                .await
                .unwrap()
                .pending
                .contains_key(&id)
        })
        .await
    );
    assert_eq!(
        rig.handle.snapshot().await.unwrap().pending[&id],
        ["homeScore"]
    );
    assert_eq!(rig.last_seq("1").await, seq);
}

#[test]
fn basketball_s1_preset_validates_against_real_manifest_and_loads_expected_effective_map() {
    let show = document();
    assert!(show.validate().is_empty());
    let old = Show::from_json(include_str!(
        "../../../../../fixtures/test-shows/basketball.show.json"
    ))
    .unwrap();
    for (new, old) in show.items.iter().zip(&old.items) {
        assert_eq!(new.id, old.id);
        assert_eq!(new.graphic, old.graphic);
        assert_eq!(new.target, old.target);
    }
    assert_eq!(
        show.variables
            .iter()
            .map(|v| v.name.as_str())
            .collect::<Vec<_>>(),
        [
            "Game clock",
            "Shot clock",
            "Home score",
            "Away score",
            "Period",
            "Home fouls",
            "Away fouls",
            "Home timeouts",
            "Away timeouts"
        ]
    );
    assert!(show.variables.iter().all(|v| v.id.get_version_num() == 7));
    let item = show.items.iter().find(|i| i.take_id == 10).unwrap();
    let manifest = manifest();
    let fields = fields_from_schema(&manifest["schema"]);
    let settings = serde_json::to_value(&show.variables).unwrap();
    assert_eq!(settings[0]["tenthsUnderMinute"], true);
    assert_eq!(settings[1]["tenthsUnderMinute"], false);
    let store = VariableStore::from_persisted(show.variables.clone(), 0, 0).unwrap();
    for (key, link) in &item.links {
        let field = fields[key].field.as_ref().unwrap();
        let variable = store.by_id(link.variable_id).unwrap();
        assert!(format::incompatible_reason(variable.data.variable_type(), field.kind).is_none());
        assert!(format::formats(variable.data.variable_type(), field.kind).contains(&link.format));
    }
    for id in &item.hidden_actions {
        assert!(
            manifest["customActions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["id"] == *id)
        );
    }
    for visible in ["showMessage", "hideMessage"] {
        assert!(!item.hidden_actions.contains(&visible.into()));
    }
    let effective = effective_data(item, &store, 0, &fields);
    assert!(effective.warnings.is_empty());
    assert_eq!(
        Value::Object(effective.data),
        json!({
            "awayAbbr":"AWAY", "homeAbbr":"HOME", "homeColor":"#b3202a", "clockRunning":false,
            "homeScore":0, "awayScore":0, "gameClock":"20:00", "shotClock":"30", "period":"1ST",
            "homeFouls":0, "awayFouls":0, "homeTimeouts":4, "awayTimeouts":4
        })
    );
}
