use super::*;
use crate::settings::ChannelOps;

#[derive(Default)]
pub(super) struct Ross(Option<crate::settings::RossTalk>);
impl crate::settings::RossTalkOps for Ross {
    type Lease = Option<crate::settings::RossTalk>;
    fn snapshot(&self) -> Option<crate::settings::RossTalk> {
        self.0.clone()
    }
    async fn apply(
        &mut self,
        config: crate::settings::RossTalk,
        _: crate::settings::Scope,
    ) -> Result<Self::Lease, String> {
        Ok(self.0.replace(config))
    }
    async fn undo(&mut self, previous: Self::Lease) -> Result<(), String> {
        self.0 = previous;
        Ok(())
    }
    fn commit(&mut self, _: Self::Lease) {}
}

#[tokio::test(flavor = "multi_thread")]
async fn committed_preview_preference_reaches_manager_and_failed_save_does_not() {
    use crate::settings::fs::{FaultFs, Op};
    use crate::settings::{EngineResources, SettingsMode, SettingsStore};
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let fs = FaultFs::default();
    let (http, _router) = crate::http::RebindableServer::new();
    let ops = ManagerChannelOps::new(r.manager.clone()).await.unwrap();
    let (handle, _) = SettingsStore::open_in_mode(
        r.root.clone(),
        std::sync::Arc::new(fs.clone()),
        EngineResources::new(http, ops, Ross::default()),
        SettingsMode::Harness,
    )
    .await
    .unwrap();
    let state = std::sync::Arc::new(crate::http::ApiState {
        channels: Some(r.manager.clone()),
        ..crate::http::ApiState::default()
    });
    // Ends on the switch turned on, so the failed save below has something to keep.
    for value in [Some(false), None, Some(true)] {
        let snapshot = handle.snapshot();
        let mut doc = snapshot.document.clone();
        doc.ui.preview_monitors = value;
        handle
            .put(snapshot.rev, serde_json::to_value(&doc).unwrap(), false)
            .await
            .unwrap();
        let policy = r.manager.preview_policy();
        // D-058: automatic (None) is off on every computer.
        assert_eq!(policy.effective, value.unwrap_or(false));
        assert_eq!(policy.automatic, value.is_none());
        let axum::Json(health) =
            crate::http::api_v1::health(axum::extract::State(state.clone())).await;
        assert_eq!(
            health["engine"]["previewMonitorsEffective"],
            policy.effective
        );
        assert_eq!(
            health["engine"]["previewMonitorsAutomatic"],
            policy.automatic
        );
    }
    let snapshot = handle.snapshot();
    let mut doc = snapshot.document.clone();
    doc.ui.preview_monitors = Some(false);
    fs.fail(Op::Rename, "settings.json");
    assert!(
        handle
            .put(snapshot.rev, serde_json::to_value(&doc).unwrap(), false)
            .await
            .is_err()
    );
    assert!(r.manager.preview_policy().effective);
    assert!(!r.manager.preview_policy().automatic);
    handle.close().await;
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_actor_adds_channel_and_requires_real_onair_restart_confirmation() {
    use crate::settings::{self, EngineResources, SettingsStore};
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let port = crate::test_ports::reserve_http(settings::Scope::Localhost);
    let mut doc = settings::Settings::default();
    doc.server.port = port;
    doc.server.scope = settings::Scope::Localhost;
    fs::write(
        r.root.join("settings.json"),
        serde_json::to_vec_pretty(&doc).unwrap(),
    )
    .unwrap();
    let (http, router) = crate::http::RebindableServer::new();
    let ops = ManagerChannelOps::new(r.manager.clone()).await.unwrap();
    let (handle, report) = SettingsStore::open(
        r.root.clone(),
        std::sync::Arc::new(settings::fs::RealFs),
        EngineResources::new(http, ops, Ross::default()),
    )
    .await
    .unwrap();
    router.set_router(settings::routes(handle.clone()));
    assert_eq!(report.running.channels.len(), 1);
    let mut second = doc.channels[0].clone();
    second.id = "2".into();
    second.name = "Video Board".into();
    doc.channels.push(second);
    let applied = handle
        .put(
            handle.snapshot().rev,
            serde_json::to_value(&doc).unwrap(),
            false,
        )
        .await
        .unwrap();
    assert_eq!(r.manager.specs().await.unwrap().len(), 2);
    let ch = r.bus.channel("2").unwrap();
    ch.command(Command::Load {
        layer: 1,
        graphic_url: "/g".into(),
        data: None,
        cued: false,
    })
    .await
    .unwrap();
    doc.channels[1].format = crate::channelspec::FORMATS[1].1.into();
    let problem = handle
        .put(applied.rev, serde_json::to_value(&doc).unwrap(), false)
        .await
        .unwrap_err();
    assert_eq!(problem.status, 428);
    assert_eq!(problem.extra["restartNeeded"][0]["channel"], "2");
    assert_eq!(problem.extra["restartNeeded"][0]["onAir"], 1);
    assert!(
        !r.manager.is_held("2"),
        "confirmation rejection must not begin a transaction"
    );
    handle.close().await;
    r.stop().await;
}

/// Open the real settings store over the rig's manager with `doc` saved as settings.json.
async fn open_settings(
    r: &Rig,
    doc: &crate::settings::Settings,
) -> anyhow::Result<(
    crate::settings::SettingsHandle,
    crate::settings::StartupReport,
)> {
    use crate::settings::{self, EngineResources, SettingsStore};
    fs::write(
        r.root.join("settings.json"),
        serde_json::to_vec_pretty(doc).unwrap(),
    )
    .unwrap();
    let (http, router) = crate::http::RebindableServer::new();
    let ops = ManagerChannelOps::new(r.manager.clone()).await?;
    let opened = SettingsStore::open(
        r.root.clone(),
        std::sync::Arc::new(settings::fs::RealFs),
        EngineResources::new(http, ops, Ross::default()),
    )
    .await?;
    router.set_router(settings::routes(opened.0.clone()));
    Ok(opened)
}

/// A "this computer only" port held from port 0 until the settings store's public listener
/// takes it over (`crate::test_ports`).
fn reserved_port() -> u16 {
    crate::test_ports::reserve_http(crate::settings::Scope::Localhost)
}

/// R1-7: a document that swaps the only channel's slot (1 → 2) applies: the add runs before
/// the remove, so the manager's last-channel guard is never hit. (The new channel runs next
/// to the old one for a moment, so it needs its own display/NDI name: a same-name swap is
/// refused by the running-set name check, not by the guard.)
#[tokio::test(flavor = "multi_thread")]
async fn swapping_the_only_channel_slot_applies() {
    use crate::settings;
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut doc = settings::Settings::default();
    doc.server.port = reserved_port();
    doc.server.scope = settings::Scope::Localhost;
    let (handle, report) = open_settings(&r, &doc).await.unwrap();
    assert_eq!(report.running.channels.len(), 1);
    doc.channels[0].id = "2".into();
    doc.channels[0].name = "Video Board".into();
    handle
        .put(
            handle.snapshot().rev,
            serde_json::to_value(&doc).unwrap(),
            false,
        )
        .await
        .unwrap();
    let specs = r.manager.specs().await.unwrap();
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].id, "2");
    assert!(r.bus.channel("1").is_none());
    assert!(handle.snapshot().status.degraded.is_empty());
    handle.close().await;
    r.stop().await;
}

/// R1-7: a startup transaction whose channel-2 step fails rolls channel 1 back (the undo of a
/// first add removes the last channel while held) without a degraded entry, then runs the
/// defaults; the operator's file stays (R1-1).
#[tokio::test(flavor = "multi_thread")]
async fn startup_rollback_of_the_first_channel_is_not_degraded() {
    use crate::settings;
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut doc = settings::Settings::default();
    doc.server.port = reserved_port();
    doc.server.scope = settings::Scope::Localhost;
    let mut second = doc.channels[0].clone();
    second.id = "2".into();
    second.name = "Video Board".into();
    doc.channels.push(second);
    fs::write(r.root.join("fail-channel-2"), "").unwrap();
    let (handle, report) = open_settings(&r, &doc).await.unwrap();
    assert_eq!(report.status.loaded_from, settings::LoadedFrom::Defaults);
    assert!(
        report.status.degraded.is_empty(),
        "rollback of channel 1 reported as degraded: {:?}",
        report.status.degraded
    );
    assert_eq!(report.status.rejected.len(), 1);
    assert!(report.status.rejected[0].reason.contains("Video Board"));
    let specs = r.manager.specs().await.unwrap();
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].name, "Main");
    assert_eq!(
        serde_json::from_slice::<settings::Settings>(
            &fs::read(r.root.join("settings.json")).unwrap()
        )
        .unwrap(),
        doc,
        "the operator's file was replaced"
    );
    handle.close().await;
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn adapter_hold_remove_undo_replays_and_release_drops_committed_journal() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    r.manager.add(r.spec("1")).await.unwrap();
    r.manager.add(r.spec("2")).await.unwrap();
    let mut ops = ManagerChannelOps::new(r.manager.clone()).await.unwrap();
    let ch = r.bus.channel("2").unwrap();
    ch.command(Command::Load {
        layer: 1,
        graphic_url: "/g".into(),
        data: None,
        cued: false,
    })
    .await
    .unwrap();
    ch.command(Command::Update {
        target: Target::Layer(1),
        data: serde_json::json!({"score":42}),
        skip_animation: true,
    })
    .await
    .unwrap();
    let before = ch.inspect().await.unwrap();
    ops.hold("2");
    ops.hold("2");
    assert!(r.manager.is_held("2"));
    ops.remove("2").await.unwrap();
    assert_eq!(ops.onair_count("2"), 0);
    assert!(r.bus.channel("2").is_some());
    ops.add(r.spec("2")).await.unwrap();
    assert_eq!(ops.onair_count("2"), 1);
    let mut changed = r.spec("2");
    changed.layers = 12;
    ops.restart(changed).await.unwrap();
    assert_eq!(
        ops.onair_count("2"),
        1,
        "restart keeps the real on-air guard"
    );
    let after = ch.inspect().await.unwrap();
    assert_eq!(
        after.instances[0].instance_id,
        before.instances[0].instance_id
    );
    assert_eq!(after.instances[0].journal_len, 1);
    assert_eq!(ops.onair_count("2"), 1);
    // A newly registered cold page receives the retained load and ordered action journal.
    use futures_util::{SinkExt, StreamExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let bus = r.bus.clone();
    let app = axum::Router::new().route(
        "/ws",
        axum::routing::get(move |ws: axum::extract::ws::WebSocketUpgrade| async move {
            ws.on_upgrade(move |s| bus.serve_socket("2".into(), addr, s))
        }),
    );
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let inc = ch.new_incarnation("cold-test".into()).await.unwrap();
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws"))
        .await
        .unwrap();
    ws.send(tokio_tungstenite::tungstenite::Message::Text(serde_json::json!({"type":"Register", "channel":"2", "hostVersion":"test", "role":"program", "inc":inc, "token":"cold-test"}).to_string().into())).await.unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(2), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
    assert_eq!(value["type"], "Snapshot");
    assert_eq!(value["layers"][0]["graphicUrl"], "/g");
    assert_eq!(
        value["layers"][0]["journal"][0]["params"]["data"]["score"],
        42
    );
    ws.close(None).await.unwrap();
    server.abort();
    ops.release("2");
    ops.release("2");
    assert!(!r.manager.is_held("2"));
    assert!(r.bus.channel("2").is_some());
    ops.hold("2");
    ops.remove("2").await.unwrap();
    ops.release("2");
    // Release's cold-path cleanup is actor-ordered before this barrier.
    r.manager.specs().await.unwrap();
    assert!(r.bus.channel("2").is_none());
    assert!(ch.inspect().await.is_err());
    r.stop().await;
}

/// R3-2: a settings-driven remove is always held, so its dispose is skipped for undo; the
/// committing release must journal the dispose, or the on-air file keeps the removed
/// channel's graphics live for the round-2 restore prompt.
#[tokio::test(flavor = "multi_thread")]
async fn committed_held_removal_disposes_so_the_onair_file_has_no_live_instance() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    r.manager.add(r.spec("1")).await.unwrap();
    r.manager.add(r.spec("2")).await.unwrap();
    let mut ops = ManagerChannelOps::new(r.manager.clone()).await.unwrap();
    let ch = r.bus.channel("2").unwrap();
    ch.command(Command::Load {
        layer: 1,
        graphic_url: "/g".into(),
        data: None,
        cued: false,
    })
    .await
    .unwrap();
    ch.command(Command::Load {
        layer: 2,
        graphic_url: "/cue".into(),
        data: None,
        cued: true,
    })
    .await
    .unwrap();
    // `command` returns when the bus queued the action; the journal line lands later.
    r.wait_onair(|live| live.len() == 2).await;
    ops.hold("2");
    ops.remove("2").await.unwrap();
    // The bus state is authoritative and `inspect` is an actor round trip: no dispose ran.
    assert_eq!(
        ch.inspect().await.unwrap().instances.len(),
        2,
        "held removal keeps the graphics for undo"
    );
    assert_eq!(r.wait_onair(|live| live.len() == 2).await.len(), 2);
    ops.release("2");
    // Release's cleanup is actor-ordered before this barrier.
    r.manager.specs().await.unwrap();
    assert!(r.bus.channel("2").is_none());
    let live = r
        .wait_onair(|live| live.iter().all(|i| i.channel != "2"))
        .await;
    assert!(
        live.iter().all(|i| i.channel != "2"),
        "removed channel still live in the on-air file: {live:?}"
    );
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn adapter_count_is_synchronous_after_take_cue_and_dispose() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    r.manager.add(r.spec("1")).await.unwrap();
    r.manager.add(r.spec("2")).await.unwrap();
    let ops = ManagerChannelOps::new(r.manager.clone()).await.unwrap();
    let ch = r.bus.channel("2").unwrap();
    ch.command(Command::Load {
        layer: 1,
        graphic_url: "/g".into(),
        data: None,
        cued: false,
    })
    .await
    .unwrap();
    assert_eq!(ops.onair_count("2"), 1);
    ch.command(Command::Load {
        layer: 2,
        graphic_url: "/cue".into(),
        data: None,
        cued: true,
    })
    .await
    .unwrap();
    assert_eq!(ops.onair_count("2"), 1);
    ch.command(Command::Dispose {
        target: Target::Layer(1),
    })
    .await
    .unwrap();
    assert_eq!(ops.onair_count("2"), 0);
    assert_eq!(ops.onair_count("missing"), 0);
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn adapter_mirrors_success_and_failed_restart_actual_set() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    r.manager.add(r.spec("1")).await.unwrap();
    let mut ops = ManagerChannelOps::new(r.manager.clone()).await.unwrap();
    assert_eq!(ops.snapshot().len(), 1);
    let mut second = r.spec("2");
    ops.add(second.clone()).await.unwrap();
    assert_eq!(ops.snapshot()["2"], second);
    second.output.ndi.as_mut().unwrap().name = "New source".into();
    ops.reconfigure_output(second.clone()).await.unwrap();
    assert_eq!(ops.snapshot()["2"], second);
    second.layers = 12;
    ops.restart(second.clone()).await.unwrap();
    assert_eq!(ops.snapshot()["2"], second);
    ops.remove("2").await.unwrap();
    assert!(!ops.snapshot().contains_key("2"));
    fs::rename(r.root.join("output"), r.root.join("output.saved")).unwrap();
    let mut first = r.spec("1");
    first.layers = 13;
    let error = ops.restart(first).await.unwrap_err();
    assert!(
        error.contains("previous channel could not be restored"),
        "{error}"
    );
    let actual: BTreeMap<_, _> = r
        .manager
        .specs()
        .await
        .unwrap()
        .into_iter()
        .map(|s| (s.id.clone(), s))
        .collect();
    assert_eq!(ops.snapshot(), actual);
    assert!(actual.is_empty());
    r.stop().await;
}
