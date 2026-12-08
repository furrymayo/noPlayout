//! Linked-field acceptance, using the real actor and host-bus fake page.
use super::rig::*;
use crate::hostbus::wire::Method;
use crate::playout::*;
use crate::show::{Edit, ItemLink, Position, Show};
use noplayout_datasource::LinkFormat;
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

async fn linked_rig() -> (Rig, Uuid) {
    let graphics = Arc::new(MapGraphics::default());
    graphics.add(
        &hash('a'),
        json!({"id": "scorebug", "schema": {"properties": {
            "score": {"type": "integer"}, "clock": {"type": "string"},
            "possession": {"type": "string", "label": "Possession", "enum": ["home", "away"]}
        }}}),
    );
    let rig = Rig::start(RigOptions {
        graphics: Some(graphics),
        ..RigOptions::default()
    })
    .await;
    let score = rig
        .handle
        .variable_create(
            serde_json::from_value(json!({"name": "Score", "type": "number", "start": 0})).unwrap(),
        )
        .await
        .unwrap()
        .id;
    let clock = rig.handle.variable_create(serde_json::from_value(json!({"name": "Clock", "type": "clock", "direction": "down", "resetValuesMs": [30000], "tenthsUnderMinute": true})).unwrap()).await.unwrap().id;
    let text = rig
        .handle
        .variable_create(
            serde_json::from_value(json!({"name": "Period", "type": "text", "start": "5TH"}))
                .unwrap(),
        )
        .await
        .unwrap()
        .id;
    let mut doc = Show::from_json(include_str!(
        "../../../../../fixtures/test-shows/basketball.show.json"
    ))
    .unwrap();
    let mut item = Arc::unwrap_or_clone(doc.items.remove(0));
    item.id = Uuid::now_v7();
    item.graphic.version_hash = hash('a');
    item.target.channel_id = "1".into();
    item.target.layer = 1;
    item.data = json!({"score": -1, "clock": "typed", "possession": "away"})
        .as_object()
        .unwrap()
        .clone();
    item.links = [
        (
            "score".into(),
            ItemLink {
                variable_id: score,
                format: LinkFormat::Identity,
            },
        ),
        (
            "clock".into(),
            ItemLink {
                variable_id: clock,
                format: LinkFormat::MssTenths,
            },
        ),
        (
            "possession".into(),
            ItemLink {
                variable_id: text,
                format: LinkFormat::MatchChoice,
            },
        ),
    ]
    .into();
    let id = item.id;
    rig.handle
        .edit(Edit::Insert {
            items: vec![item],
            position: Position::end(None),
        })
        .await
        .unwrap();
    (rig, id)
}

#[tokio::test]
async fn off_air_variable_take_and_stale_cue_use_effective_values_without_recue() {
    let (rig, id) = linked_rig().await;
    rig.handle.variable_add("score", 2).await.unwrap();
    rig.handle.variable_start("clock").await.unwrap();
    let cue = rig.handle.cue(id).await.unwrap();
    assert!(cue.preloaded);
    tokio::time::sleep(std::time::Duration::from_millis(160)).await;
    assert!(
        !rig.handle.cue(id).await.unwrap().preloaded,
        "running clock isn't a definition change"
    );
    rig.handle.variable_add("score", 2).await.unwrap();
    let take = rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    assert!(take.from_preload);
    rig.settle().await;
    let page = rig.page("1");
    assert_eq!(page.instance_on(1).unwrap().data["score"], 4);
    let state = page.state();
    let load = state
        .actions
        .iter()
        .find(|a| a.method == Method::Load)
        .unwrap();
    assert_eq!(load.params["data"]["score"], 2);
    let update = state
        .actions
        .iter()
        .find(|a| a.method == Method::UpdateAction)
        .unwrap();
    let play = state
        .actions
        .iter()
        .find(|a| a.method == Method::PlayAction)
        .unwrap();
    assert!(update.seq < play.seq);
    assert_ne!(update.params["data"]["clock"], "typed");
}

#[tokio::test]
async fn match_choice_warning_is_in_health_and_keeps_typed_value() {
    let (rig, id) = linked_rig().await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["possession"],
        "away"
    );
    let health = serde_json::to_value(rig.health.snapshot()).unwrap();
    assert!(health.to_string().contains("no choice matches"), "{health}");
}

/// Conservative source invariant: raw item data cannot enter a send path. Named exceptions
/// are definition comparison and typed-document editing, never Load/Update builders.
#[test]
fn no_other_item_data_builder() {
    let sources = [
        ("actor", include_str!("../actor.rs")),
        ("effective", include_str!("../effective.rs")),
        ("variables", include_str!("../variables.rs")),
        ("graphics", include_str!("../graphics.rs")),
        ("restore", include_str!("../restore.rs")),
        ("mod", include_str!("../mod.rs")),
        ("events", include_str!("../events.rs")),
        ("files", include_str!("../files.rs")),
        ("error", include_str!("../error.rs")),
    ];
    for (file, source) in sources {
        let source = source.split("#[cfg(test)]\nmod tests").next().unwrap();
        for function in source.split("fn ").skip(1) {
            let name = function.split('(').next().unwrap().trim();
            let mut compact: String = function.chars().filter(|c| !c.is_whitespace()).collect();
            // effective_data: the one authorized typed-data overlay home.
            if file == "effective" && name == "effective_data" {
                continue;
            }
            // edit_data_many/discard_pending: typed document mutation, not an OGraf send.
            if file == "actor" && ["edit_data_many", "discard_pending"].contains(&name) {
                assert!(!compact.contains("Command::Load") && !compact.contains("Command::Update"));
                continue;
            }
            // cue: exactly this definition comparison, never a value sent to OGraf.
            if file == "actor" && name == "cue" {
                compact = compact.replace("c.definition.data==item.data", "definition_comparison");
            }
            for raw in ["item.data", "current.data", "new.data", "old.data"] {
                assert!(
                    !compact.contains(raw),
                    "{file}::{name} bypasses effective_data using {raw}"
                );
            }
        }
    }
}
