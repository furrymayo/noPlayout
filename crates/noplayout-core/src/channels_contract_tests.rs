//! Extra coverage of inherited lifecycle rules; not claimed as original red/green evidence.
use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn unrelated_ack_cannot_complete_a_configuration_and_cancelled_caller_does_not_cancel_actor()
{
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut s = r.spec("1");
    r.manager.add(s.clone()).await.unwrap();
    s.output.ndi.as_mut().unwrap().name = "STRAY".into();
    let at = std::time::Instant::now();
    r.manager.reconfigure_output(s.clone()).await.unwrap();
    assert!(at.elapsed() >= Duration::from_millis(180));
    s.output.ndi.as_mut().unwrap().name = "DELAY".into();
    let cancelled = tokio::time::timeout(
        Duration::from_millis(50),
        r.manager.reconfigure_output(s.clone()),
    )
    .await;
    assert!(cancelled.is_err());
    assert_eq!(r.manager.specs().await.unwrap(), vec![s]);
    let names: Vec<_> = fs::read_to_string(r.root.join("rings.txt"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(names.len(), 2);
    let writers: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, n)| noplayout_frames::Writer::create(n, (i + 1) as u64, 8, 8).unwrap())
        .collect();
    r.manager.shutdown().await.unwrap();
    for n in &names {
        assert!(noplayout_frames::shm::open(n).is_err(), "ring leaked: {n}");
    }
    assert!(r.health.snapshot().channels.is_empty());
    assert!(
        r.monitor
            .subscribe("1", proto::MonitorSource::Program)
            .is_none()
    );
    drop(writers);
    fs::remove_dir_all(r.root).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_keeps_persisted_onair_entries_and_passes_new_rate_to_output() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut s = r.spec("1");
    r.manager.add(s.clone()).await.unwrap();
    let ch = r.bus.channel("1").unwrap();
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
    let file = r.root.join("onair.jsonl");
    let before = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let restored = crate::hostbus::onair::read(&file).unwrap();
            if restored.len() == 1 && restored[0].journal.len() == 1 {
                break restored;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    s.format = crate::channelspec::FORMATS[1].1;
    r.manager.restart(s.clone()).await.unwrap();
    let after = r
        .wait_onair(|live| {
            live.len() == before.len()
                && live[0].render_characteristics
                    == crate::hostbus::state::render_characteristics(&s.format)
                && live[0].journal[0].1.is_some()
        })
        .await;
    assert_eq!(after.len(), before.len());
    // Retiring the old authority resolves unanswered actions as 504 (ADR 0062).
    // ADR 0141 changes only characteristics; the original action and occupancy survive.
    let mut expected = before.clone();
    expected[0].render_characteristics = crate::hostbus::state::render_characteristics(&s.format);
    assert_eq!(after[0].journal[0].1.as_ref().unwrap().status_code, 504);
    expected[0].journal[0].1 = after[0].journal[0].1.clone();
    assert_eq!(after, expected);
    let expected = format!("--rate {}/{}", s.format.rate_num, s.format.rate_den);
    let output_pid = r
        .health
        .snapshot()
        .output
        .pid
        .expect("restarted output pid");
    let log = r
        .wait_log("launch arguments for the restarted output", |log| {
            log.iter().any(|v| {
                v["role"] == "output"
                    && v["pid"].as_u64() == Some(u64::from(output_pid))
                    && v.get("args").is_some()
            })
        })
        .await;
    let output = log
        .iter()
        .find(|v| {
            v["role"] == "output"
                && v["pid"].as_u64() == Some(u64::from(output_pid))
                && v.get("args").is_some()
        })
        .unwrap();
    assert!(
        output["args"].as_str().unwrap().contains(&expected),
        "restarted output arguments: {output}"
    );
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_and_failed_undo_keep_bus_state_but_publish_no_running_channel() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut s = r.spec("1");
    r.manager.add(s.clone()).await.unwrap();
    let ch = r.bus.channel("1").unwrap();
    ch.command(Command::Load {
        layer: 1,
        graphic_url: "/g".into(),
        data: None,
        cued: false,
    })
    .await
    .unwrap();
    let before = ch.inspect().await.unwrap();
    fs::rename(r.root.join("renderer"), r.root.join("renderer.saved")).unwrap();
    s.layers = 10;
    let err = r.manager.restart(s).await.unwrap_err();
    assert!(err.message.contains("could not be restored"), "{err}");
    assert!(r.manager.specs().await.unwrap().is_empty());
    assert!(r.health.snapshot().channels.is_empty());
    let after = ch.inspect().await.unwrap();
    assert_eq!(after.instances.len(), before.instances.len());
    assert_eq!(
        after.instances[0].instance_id,
        before.instances[0].instance_id
    );
    let (dispatched, _) = ch
        .command(Command::Update {
            target: Target::Layer(1),
            data: serde_json::json!({"score":43}),
            skip_animation: true,
        })
        .await
        .unwrap();
    assert!(
        dispatched.slot.is_none(),
        "an unavailable output must not supply slot timestamps"
    );
    let bus = r.bus.clone();
    r.stop().await;
    assert!(
        bus.channel("1").is_none(),
        "shutdown leaked a retained channel actor"
    );
    assert!(ch.inspect().await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn retained_journal_survives_failed_add_then_recovers_and_shutdown_leaves_external_bus_alone()
{
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let s = r.spec("1");
    r.manager.add(s.clone()).await.unwrap();
    let ch = r.bus.channel("1").unwrap();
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
    fs::rename(r.root.join("renderer"), r.root.join("renderer.saved")).unwrap();
    let mut changed = s.clone();
    changed.layers = 10;
    assert!(r.manager.restart(changed).await.is_err());
    let retained = ch.inspect().await.unwrap();
    assert_eq!(retained.instances[0].journal_len, 1);
    // A second failed start must not retire the retained journal or its actor.
    assert!(r.manager.add(s.clone()).await.is_err());
    assert!(
        r.bus.channel("1").is_some(),
        "failed add destroyed the retained journal"
    );
    let after = ch.inspect().await.unwrap();
    assert_eq!(after.last_seq, retained.last_seq);
    assert_eq!(
        after.instances[0].instance_id,
        retained.instances[0].instance_id
    );
    assert_eq!(
        after.instances[0].journal_len,
        retained.instances[0].journal_len
    );
    let (dispatched, _) = ch
        .command(Command::Update {
            target: Target::Layer(1),
            data: serde_json::json!({"score":43}),
            skip_animation: true,
        })
        .await
        .unwrap();
    assert!(dispatched.slot.is_none());
    fs::rename(r.root.join("renderer.saved"), r.root.join("renderer")).unwrap();
    r.manager.add(s.clone()).await.unwrap();
    assert_eq!(r.manager.specs().await.unwrap(), vec![s]);
    assert_eq!(r.manager.onair_count("1").await.unwrap(), 1);
    let recovered = ch.inspect().await.unwrap();
    assert_eq!(
        recovered.instances[0].instance_id,
        retained.instances[0].instance_id
    );
    assert_eq!(recovered.instances[0].journal_len, 2);
    let (dispatched, _) = ch
        .command(Command::Update {
            target: Target::Layer(1),
            data: serde_json::json!({"score":44}),
            skip_animation: true,
        })
        .await
        .unwrap();
    assert!(
        dispatched.slot.is_some(),
        "recovered output must supply a fresh clock"
    );
    assert!(r.bus.add_channel("2"));
    let external = r.bus.channel("2").unwrap();
    let bus = r.bus.clone();
    r.stop().await;
    assert!(bus.channel("1").is_none());
    assert!(ch.inspect().await.is_err());
    assert!(
        external.inspect().await.is_ok(),
        "shutdown retired an unrelated actor"
    );
    assert!(bus.remove_channel("2").await);
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_add_does_not_take_ownership_of_an_external_bus_actor() {
    let r = Rig::start();
    assert!(r.bus.add_channel("2"));
    let external = r.bus.channel("2").unwrap();
    fs::rename(r.root.join("output"), r.root.join("output.saved")).unwrap();
    assert!(r.manager.add(r.spec("2")).await.is_err());
    assert!(
        external.inspect().await.is_ok(),
        "failed add retired an external actor"
    );
    assert!(r.log().is_empty());
    let bus = r.bus.clone();
    r.stop().await;
    assert!(bus.channel("2").is_some());
    assert!(external.inspect().await.is_ok());
    assert!(bus.remove_channel("2").await);
}
