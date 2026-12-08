//! Refused links must never replace the copy already on air (ADR 0174).
use super::*;
use crate::show::LinkFieldEdit;
use std::time::Duration;

fn health_warning(rig: &Rig) -> String {
    let health = serde_json::to_value(rig.health.snapshot()).unwrap();
    health["playout"]["instances"][0]["warning"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn refused_choice_holds_on_air_across_every_update_path_then_take_uses_typed() {
    let (rig, id) = linked_rig().await;
    rig.handle
        .variable_set("period", json!("home"))
        .await
        .unwrap();
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["possession"],
        "home"
    );
    let seq = rig.last_seq("1").await;
    rig.handle
        .variable_set("period", json!("5TH"))
        .await
        .unwrap();
    rig.handle.variable_add("score", 2).await.unwrap();
    let began = std::time::Instant::now();
    loop {
        let state = rig.bus.channel("1").unwrap().inspect().await.unwrap();
        if state
            .instances
            .iter()
            .any(|i| i.layer == 1 && i.data["score"] == 2)
        {
            break;
        }
        assert!(
            began.elapsed() <= Duration::from_millis(50),
            "other key missed 50 ms gate"
        );
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(
        health_warning(&rig),
        "Possession: no choice matches “5TH”. On air it keeps HOME. The next TAKE shows its typed value, AWAY."
    );
    // A typed edit goes through its normal debounce and the same send gate.
    rig.handle
        .edit_data(id, "caption", Some(json!("edited")))
        .await
        .unwrap();
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 2).await;
    rig.handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        })
        .await
        .unwrap();
    rig.handle
        .variable_set("period", json!("6TH"))
        .await
        .unwrap();
    rig.handle.variable_add("score", 2).await.unwrap();
    rig.handle.update_now(id).await.unwrap();
    rig.handle
        .variable_set("period", json!("7TH"))
        .await
        .unwrap();
    rig.handle.variable_add("score", 2).await.unwrap();
    rig.handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: true,
        })
        .await
        .unwrap();
    rig.settle().await;
    let state = rig.bus.channel("1").unwrap().inspect().await.unwrap();
    assert_eq!(
        state.instances.iter().find(|i| i.layer == 1).unwrap().data["possession"],
        "home"
    );
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["possession"],
        "home"
    );
    for action in rig
        .page("1")
        .state()
        .actions
        .iter()
        .filter(|a| a.seq > seq && a.method == Method::UpdateAction)
    {
        assert!(
            action.params["data"].get("possession").is_none(),
            "{action:?}"
        );
    }
    rig.handle
        .out(Some(Selector::Item { item_id: id }))
        .await
        .unwrap();
    assert!(rig.wait_gone("1", 1).await);
    rig.handle.cue(id).await.unwrap();
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["possession"],
        "away"
    );
    assert_eq!(
        health_warning(&rig),
        "Possession: no choice matches “7TH”. It shows its typed value, AWAY."
    );
}

#[tokio::test]
async fn cold_restore_and_recovery_refresh_keep_a_refused_choice() {
    use crate::hostbus::wire::{Register, Role};
    let (mut rig, id) = linked_rig().await;
    rig.handle
        .variable_set("period", json!("home"))
        .await
        .unwrap();
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    rig.handle
        .variable_set("period", json!("5TH"))
        .await
        .unwrap();
    rig.settle().await;
    let dir = std::mem::take(&mut rig.dir);
    rig.handle.shutdown().await;
    drop(rig);
    let rig = Rig::start(RigOptions {
        dir: Some(dir),
        graphics: Some(linked_graphics()),
        ..RigOptions::default()
    })
    .await;
    assert!(rig.handle.restore_offer().await.unwrap().is_some());
    assert!(rig.handle.restore(true).await.unwrap().failed.is_empty());
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["possession"],
        "home"
    );
    assert!(
        health_warning(&rig)
            .contains("On air it keeps HOME. The next TAKE shows its typed value, AWAY.")
    );
    assert!(
        rig.page("1")
            .state()
            .actions
            .iter()
            .filter(|a| a.method == Method::UpdateAction)
            .all(|a| a.params["data"].get("possession").is_none())
    );
    // K-path promotion uses the very same refresh, after the journal Snapshot.
    let channel = rig.bus.channel("1").unwrap();
    let inc = channel
        .new_incarnation("refused-test".into())
        .await
        .unwrap();
    channel.promote(inc).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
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
                token: Some("refused-test".into()),
            },
        )
        .await
        .unwrap();
    let page = FakePage::spawn(link);
    assert!(
        rig.wait_until(|| async {
            page.instance_on(1)
                .is_some_and(|i| i.data["possession"] == "home")
        })
        .await
    );
    rig.handle.variable_add("score", 2).await.unwrap();
    assert!(
        rig.wait_until(|| async { page.instance_on(1).is_some_and(|i| i.data["score"] == 2) })
            .await
    );
    assert!(
        page.state()
            .actions
            .iter()
            .filter(|a| a.method == Method::UpdateAction)
            .all(|a| a.params["data"].get("possession").is_none())
    );
    // Frozen recovery must not mark refused keys as a pending typed fallback.
    rig.handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        })
        .await
        .unwrap();
    let inc = channel
        .new_incarnation("frozen-refused-test".into())
        .await
        .unwrap();
    channel.promote(inc).await;
    rig.settle().await;
    assert!(
        !rig.handle
            .snapshot()
            .await
            .unwrap()
            .pending
            .get(&id)
            .is_some_and(|keys| keys.contains(&"possession".into()))
    );
}

#[tokio::test]
async fn incompatible_pair_holds_choice_and_missing_variable_is_refused_at_ingress() {
    let (rig, id) = linked_rig().await;
    rig.handle
        .variable_set("period", json!("home"))
        .await
        .unwrap();
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    let score = rig.handle.variables().await.unwrap().variables[0].id;
    let seq = rig.last_seq("1").await;
    rig.handle
        .edit(Edit::SetLinkedFields {
            fields: vec![LinkFieldEdit {
                item_id: id,
                field_key: "possession".into(),
                link: Some(ItemLink {
                    variable_id: score,
                    format: LinkFormat::Identity,
                }),
                value: None,
            }],
        })
        .await
        .unwrap();
    rig.handle.variable_add("score", 2).await.unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["possession"],
        "home"
    );
    assert_eq!(
        health_warning(&rig),
        "Possession: Score can't feed it anymore. On air it keeps HOME. The next TAKE shows its typed value, AWAY."
    );
    assert!(
        rig.page("1")
            .state()
            .actions
            .iter()
            .filter(|a| a.seq > seq && a.method == Method::UpdateAction)
            .all(|a| a.params["data"].get("possession").is_none())
    );
    let error = rig
        .handle
        .edit(Edit::SetLinkedFields {
            fields: vec![LinkFieldEdit {
                item_id: id,
                field_key: "possession".into(),
                link: Some(ItemLink {
                    variable_id: Uuid::now_v7(),
                    format: LinkFormat::Identity,
                }),
                value: None,
            }],
        })
        .await
        .unwrap_err();
    assert!(
        error
            .fields
            .iter()
            .any(|e| e.message == "Linked variable not found.")
    );
    rig.handle
        .out(Some(Selector::Item { item_id: id }))
        .await
        .unwrap();
    assert!(rig.wait_gone("1", 1).await);
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["possession"],
        "away"
    );
    assert_eq!(
        health_warning(&rig),
        "Possession: Score can't feed it anymore. It shows its typed value, AWAY."
    );
}

#[tokio::test]
async fn incompatible_format_from_document_edit_holds_linked_value() {
    let (rig, id) = linked_rig().await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    let score = rig.handle.variables().await.unwrap().variables[0].id;
    let seq = rig.last_seq("1").await;
    // Dedicated link routes refuse this, but a show definition may carry a bad format.
    rig.handle
        .edit(Edit::SetLinkedFields {
            fields: vec![LinkFieldEdit {
                item_id: id,
                field_key: "score".into(),
                link: Some(ItemLink {
                    variable_id: score,
                    format: LinkFormat::MatchChoice,
                }),
                value: None,
            }],
        })
        .await
        .unwrap();
    rig.handle.variable_add("score", 2).await.unwrap();
    rig.settle().await;
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["score"], 0);
    assert!(health_warning(&rig).contains("“score”: Score can't feed it anymore. On air it keeps 0. The next TAKE shows its typed value, -1."));
    assert!(
        rig.page("1")
            .state()
            .actions
            .iter()
            .filter(|a| a.seq > seq && a.method == Method::UpdateAction)
            .all(|a| a.params["data"].get("score").is_none())
    );
    rig.handle
        .out(Some(Selector::Item { item_id: id }))
        .await
        .unwrap();
    assert!(rig.wait_gone("1", 1).await);
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["score"], -1);
    assert!(
        health_warning(&rig)
            .contains("“score”: Score can't feed it anymore. It shows its typed value, -1.")
    );
}
