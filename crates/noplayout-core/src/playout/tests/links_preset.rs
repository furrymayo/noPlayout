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

pub(crate) fn scorebug_defaults() -> serde_json::Map<String, Value> {
    manifest()["schema"]["properties"]
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(key, property)| property.get("default").map(|v| (key.clone(), v.clone())))
        .collect()
}

async fn reset_scorebug(rig: &Rig, id: Uuid) {
    rig.handle
        .edit(Edit::ResetData {
            item_id: id,
            data: scorebug_defaults(),
        })
        .await
        .unwrap();
}

async fn scored_scorebug() -> (Rig, Uuid) {
    let (rig, id) = start(None, true).await;
    rig.handle.variable_add("home-score", 44).await.unwrap();
    rig.handle.variable_add("away-score", 38).await.unwrap();
    rig.handle
        .edit_data(id, "homeAbbr", Some(json!("EDITED")))
        .await
        .unwrap();
    (rig, id)
}

fn assert_no_score_zeros(page: &FakePage, since: usize) {
    for action in &page.state().actions[since..] {
        if action.method == crate::hostbus::wire::Method::UpdateAction {
            for key in ["homeScore", "awayScore"] {
                assert_ne!(
                    action.params["data"].get(key),
                    Some(&json!(0)),
                    "Reset sent {key}=0: {action:?}"
                );
            }
        }
    }
    let data = page.instance_on(1).unwrap().data;
    assert_eq!(data["homeScore"], 44);
    assert_eq!(data["awayScore"], 38);
}

#[tokio::test(flavor = "multi_thread")]
async fn item_reset_off_air_preserves_variables_links_and_undoes_typed_data_only() {
    let (rig, id) = scored_scorebug().await;
    rig.handle.variable_start("game-clock").await.unwrap();
    let before = rig.handle.document().await.unwrap();
    let old = before.items.iter().find(|i| i.id == id).unwrap();
    reset_scorebug(&rig, id).await;
    let after = rig.handle.document().await.unwrap();
    assert_eq!(
        after.variables, before.variables,
        "item Reset changed shared show variables"
    );
    let item = after.items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(item.links, old.links);
    assert_eq!(item.hidden_actions, old.hidden_actions);
    assert_eq!(item.data, scorebug_defaults());
    rig.handle.undo().await.unwrap();
    let undone = rig.handle.document().await.unwrap();
    assert_eq!(
        undone.items, before.items,
        "Undo must restore the edit immediately before Reset, not coalesce with typing"
    );
    assert_eq!(undone.variables, before.variables);
}

#[tokio::test(flavor = "multi_thread")]
async fn item_reset_off_air_never_sends_zeros_to_second_linked_item_on_air() {
    let (rig, id) = scored_scorebug().await;
    let copied = rig
        .handle
        .edit(Edit::Duplicate { item_id: id })
        .await
        .unwrap();
    let second = copied.inserted_items[0];
    let doc = rig.handle.document().await.unwrap();
    assert_eq!(
        doc.items.iter().find(|i| i.id == second).unwrap().links,
        doc.items.iter().find(|i| i.id == id).unwrap().links
    );
    rig.handle
        .take(Selector::Item { item_id: second })
        .await
        .unwrap();
    rig.settle().await;
    let since = rig.page("1").state().actions.len();
    reset_scorebug(&rig, id).await;
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    rig.settle().await;
    assert_no_score_zeros(rig.page("1"), since);
}

#[tokio::test(flavor = "multi_thread")]
async fn item_reset_on_air_keeps_linked_scores_and_updates_unlinked_defaults() {
    let (rig, id) = scored_scorebug().await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["homeAbbr"],
        "EDITED"
    );
    let since = rig.page("1").state().actions.len();
    reset_scorebug(&rig, id).await;
    assert!(
        rig.wait_until(|| async {
            rig.page("1").instance_on(1).unwrap().data["homeAbbr"]
                == scorebug_defaults()["homeAbbr"]
        })
        .await
    );
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    rig.settle().await;
    assert_no_score_zeros(rig.page("1"), since);
    for key in ["homeAbbr", "awayAbbr", "homeColor", "clockRunning"] {
        assert_eq!(
            rig.page("1").instance_on(1).unwrap().data[key],
            scorebug_defaults()[key]
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn set_data_still_types_linked_keys_into_variables() {
    let (rig, id) = start(None, true).await;
    let mut data = rig
        .handle
        .document()
        .await
        .unwrap()
        .items
        .iter()
        .find(|i| i.id == id)
        .unwrap()
        .data
        .clone();
    data.insert("homeScore".into(), json!(44));
    data.insert("awayScore".into(), json!(38));
    rig.handle
        .edit(Edit::SetData { item_id: id, data })
        .await
        .unwrap();
    let state = rig.handle.variables().await.unwrap();
    for (remote, expected) in [("home-score", 44), ("away-score", 38)] {
        assert!(
            matches!(state.variables.iter().find(|v| v.remote_name == remote).unwrap().data,
            VariableViewData::Number { value, .. } if value == expected)
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn item_reset_uses_existing_frozen_pending_and_refused_link_rules() {
    use crate::show::LinkFieldEdit;
    use noplayout_datasource::LinkFormat;
    for frozen in [false, true] {
        let (rig, id) = scored_scorebug().await;
        rig.handle
            .take(Selector::Item { item_id: id })
            .await
            .unwrap();
        rig.settle().await;
        let mut link = rig
            .handle
            .document()
            .await
            .unwrap()
            .items
            .iter()
            .find(|i| i.id == id)
            .unwrap()
            .links["homeScore"]
            .clone();
        link.format = LinkFormat::MatchChoice;
        rig.handle
            .edit(Edit::SetLinkedFields {
                fields: vec![LinkFieldEdit {
                    item_id: id,
                    field_key: "homeScore".into(),
                    link: Some(link),
                    value: None,
                }],
            })
            .await
            .unwrap();
        if frozen {
            rig.handle
                .edit(Edit::SetLiveUpdate {
                    item_id: id,
                    live_update: false,
                })
                .await
                .unwrap();
        }
        let before = rig.handle.document().await.unwrap();
        let item = before.items.iter().find(|i| i.id == id).unwrap();
        let expected_pending: Vec<_> = scorebug_defaults()
            .into_iter()
            .filter(|(key, value)| {
                !item.links.contains_key(key) && item.data.get(key) != Some(value)
            })
            .map(|(key, _)| key)
            .collect();
        let since = rig.page("1").state().actions.len();
        reset_scorebug(&rig, id).await;
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        rig.settle().await;
        if frozen {
            assert_eq!(rig.page("1").state().actions.len(), since);
            assert_eq!(
                rig.page("1").instance_on(1).unwrap().data["homeAbbr"],
                "EDITED"
            );
            assert_eq!(
                rig.handle.snapshot().await.unwrap().pending[&id],
                expected_pending
            );
            rig.handle.update_now(id).await.unwrap();
            rig.settle().await;
        }
        for action in &rig.page("1").state().actions[since..] {
            if action.method == crate::hostbus::wire::Method::UpdateAction {
                assert!(
                    action.params["data"].get("homeScore").is_none(),
                    "refused link must be omitted"
                );
            }
        }
        assert_no_score_zeros(rig.page("1"), since);
        assert_eq!(
            rig.page("1").instance_on(1).unwrap().data["homeAbbr"],
            scorebug_defaults()["homeAbbr"]
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn item_reset_is_refused_while_a_restore_offer_is_pending() {
    let (mut rig, id) = scored_scorebug().await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    let dir = std::mem::take(&mut rig.dir);
    rig.handle.shutdown().await;
    drop(rig);
    let (rig, _) = start(Some(dir), false).await;
    assert!(rig.handle.restore_offer().await.unwrap().is_some());
    let before = rig.handle.document().await.unwrap();
    let error = rig
        .handle
        .edit(Edit::ResetData {
            item_id: id,
            data: scorebug_defaults(),
        })
        .await
        .unwrap_err();
    assert_eq!(error.message, wording::ANSWER_RESTORE_FIRST);
    assert_eq!(rig.handle.document().await.unwrap(), before);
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

async fn require_prompt_cold_refresh(rig: &Rig, began: std::time::Instant) {
    let limit = std::time::Duration::from_millis(250);
    loop {
        let refreshed = rig.page("1").state().actions.iter().any(|action| {
            action.method == crate::hostbus::wire::Method::UpdateAction
                && action.params["data"].get("gameClock").is_some()
                && action.params["data"]["homeScore"] == json!(12)
        });
        let elapsed = began.elapsed();
        assert!(
            elapsed < limit,
            "no linked clock+score refresh within 250 ms of restore (elapsed {elapsed:?}); a display-boundary push is not recovery"
        );
        if refreshed {
            eprintln!("cold restore clock+score refresh after {elapsed:?}");
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cold_restore_reopens_persisted_scores_and_refreshes_running_clock() {
    let (mut rig, id) = start(None, true).await;
    rig.handle.variable_start("game-clock").await.unwrap();
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    // Persist a newer score while the page cannot receive Updates. Recovery must refresh
    // both it and the clock, not merely wait for the ordinary one-second clock boundary.
    rig.gate.hold("1", true);
    rig.handle.variable_add("home-score", 12).await.unwrap();
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["homeScore"], 0);
    let dir = std::mem::take(&mut rig.dir);
    rig.handle.shutdown().await;
    drop(rig);
    tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
    let (rig, _) = start(Some(dir), false).await;
    assert!(rig.handle.restore_offer().await.unwrap().is_some());
    let began = std::time::Instant::now();
    let result = rig.handle.restore(true).await.unwrap();
    assert!(result.accepted && result.failed.is_empty());
    require_prompt_cold_refresh(&rig, began).await;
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
async fn cold_restore_refreshes_stopped_clock_and_newer_score_without_any_boundary_push() {
    let (mut rig, id) = start(None, true).await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    rig.gate.hold("1", true);
    rig.handle.variable_add("home-score", 12).await.unwrap();
    rig.handle
        .variable_set("game-clock", json!("7:43"))
        .await
        .unwrap();
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["homeScore"], 0);
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["gameClock"],
        "20:00"
    );
    let dir = std::mem::take(&mut rig.dir);
    rig.handle.shutdown().await;
    drop(rig);
    let (rig, _) = start(Some(dir), false).await;
    assert!(rig.handle.restore_offer().await.unwrap().is_some());
    let began = std::time::Instant::now();
    let result = rig.handle.restore(true).await.unwrap();
    assert!(result.accepted && result.failed.is_empty());
    require_prompt_cold_refresh(&rig, began).await;
    let data = rig.page("1").instance_on(1).unwrap().data;
    assert_eq!(data["homeScore"], 12);
    assert_eq!(data["gameClock"], "7:43");
    assert!(matches!(
        rig.handle.variables().await.unwrap().variables[0].data,
        VariableViewData::Clock { running: false, .. }
    ));
    current_clock_matches(&rig, rig.page("1")).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(
        rig.page("1")
            .state()
            .actions
            .iter()
            .filter(|a| a.method == crate::hostbus::wire::Method::UpdateAction)
            .count(),
        1
    );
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
    let effective = effective_data(
        item,
        &store,
        0,
        &fields,
        &crate::playout::effective::NoMedia,
    );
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
