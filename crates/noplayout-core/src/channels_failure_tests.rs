//! New continuation regressions; see untracked .c0-evidence for red/green runs.
use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn startup_waits_for_standby_and_failed_standby_cleans_every_registration() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    fs::write(r.root.join("fail-standby"), "").unwrap();
    let result = r.manager.add(r.spec("1")).await;
    assert!(result.is_err(), "standby launch failed but add succeeded");
    assert!(r.manager.specs().await.unwrap().is_empty());
    assert!(r.bus.channel("1").is_none());
    assert!(r.health.snapshot().channels.is_empty());
    assert!(
        r.monitor
            .subscribe("1", proto::MonitorSource::Program)
            .is_none()
    );
    r.stop().await;
}

/// R3-6: faults, superseded-incarnation kills and output messages reach the channel's
/// supervisor directly; a lifecycle step blocking the manager actor (a restart waiting on a
/// child's Hello) must not delay them.
#[tokio::test(flavor = "multi_thread")]
async fn faults_and_superseded_kills_bypass_a_blocking_lifecycle_step() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    r.manager.add(r.spec("1")).await.unwrap();
    r.manager.add(r.spec("2")).await.unwrap();
    // Every child launched from now on delays its Hello 3 s: the restart below holds the actor.
    fs::write(r.root.join("hold-hello"), "").unwrap();
    let mut changed = r.spec("2");
    changed.layers = 12;
    let manager = r.manager.clone();
    let restart = tokio::spawn(async move { manager.restart(changed).await });
    tokio::time::sleep(Duration::from_millis(200)).await;
    let at = std::time::Instant::now();
    r.manager.kill_incarnation("1", u64::MAX).await.unwrap();
    r.manager
        .fault(crate::ctl::Fault::Hang {
            channel: "1".into(),
            ms: 1,
        })
        .await
        .unwrap();
    r.manager
        .send_output("1", Down::NdiCheckAgain)
        .await
        .unwrap();
    assert!(
        at.elapsed() < Duration::from_millis(100),
        "faults waited for the lifecycle actor: {:?}",
        at.elapsed()
    );
    fs::remove_file(r.root.join("hold-hello")).unwrap();
    restart.await.unwrap().unwrap();
    // An absent channel: a fault is "not running"; a superseded kill is a no-op.
    let e = r
        .manager
        .fault(crate::ctl::Fault::KillOutput {
            channel: "3".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(e.kind, ChannelOpErrorKind::NotRunning);
    r.manager.kill_incarnation("3", 1).await.unwrap();
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn timeout_with_failed_recycle_never_reports_the_old_spec_as_running() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut s = r.spec("1");
    r.manager.add(s.clone()).await.unwrap();
    fs::rename(r.root.join("output"), r.root.join("output.saved")).unwrap();
    s.output.ndi.as_mut().unwrap().name = "TIMEOUT".into();
    let result = r.manager.reconfigure_output(s).await.unwrap_err();
    assert!(result.message.contains("could not be restored"), "{result}");
    assert!(
        r.manager.specs().await.unwrap().is_empty(),
        "a failed undo must not invent a running config"
    );
    assert!(r.health.snapshot().channels.is_empty());
    assert!(
        r.bus.channel("1").is_some(),
        "keep the journal available for a later add"
    );
    r.stop().await;
}

/// The channel's live process pids as the supervisor publishes them (renderer, standby,
/// output); `None` while that process is absent (an output in back-off reads `None`).
fn pids(r: &Rig, id: &str) -> (Option<u64>, Option<u64>, Option<u64>) {
    let h = r.health.snapshot();
    let c = h
        .channels
        .iter()
        .find(|c| c.id == id)
        .expect("channel health");
    let v = c.supervisor.as_ref().expect("supervisor view");
    (
        v["activePid"].as_u64(),
        v["standbyPid"].as_u64(),
        v["outputPid"].as_u64(),
    )
}

/// R3-1 (a): the output answers `ok=false` to the new config AND to the restore of the old one
/// (no NDI runtime does exactly this). The output is alive on its old config, so the channel
/// keeps running on the old spec; nothing is retired.
#[tokio::test(flavor = "multi_thread")]
async fn nack_on_both_configs_keeps_the_channel_running_on_the_old_spec() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut s = r.spec("1");
    s.output.ndi.as_mut().unwrap().name = "NACK old".into();
    r.manager.add(s.clone()).await.unwrap();
    let before = pids(&r, "1");
    assert!(before.0.is_some() && before.1.is_some() && before.2.is_some());
    let mut bad = s.clone();
    bad.output.ndi.as_mut().unwrap().name = "NACK new".into();
    let err = r.manager.reconfigure_output(bad).await.unwrap_err();
    assert!(err.message.contains("name is in use"), "{err}");
    assert!(
        !err.message.contains("could not be restored"),
        "a live output that nacked the restore is on its old config: {err}"
    );
    assert_eq!(r.manager.specs().await.unwrap(), vec![s.clone()]);
    assert_eq!(r.health.channel_name("1").as_deref(), Some(s.name.as_str()));
    assert_eq!(pids(&r, "1"), before, "no process was retired or recycled");
    // The output's current config is the old one again.
    assert_eq!(r.log().last().unwrap()["config"]["ndi"]["name"], "NACK old");
    r.stop().await;
}

/// R3-1 (b): a reconfigure while the output is in a loop-guard back-off (no output process,
/// respawn due) is refused as "restored" and the pending respawn still happens.
#[tokio::test(flavor = "multi_thread")]
async fn reconfigure_during_output_backoff_is_refused_and_the_respawn_still_happens() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let s = r.spec("1");
    let added_ns = noplayout_frames::clock::mono_ns();
    r.manager.add(s.clone()).await.unwrap();
    let first = pids(&r, "1");
    let kill = || async {
        r.manager
            .fault(crate::ctl::Fault::KillOutput {
                channel: "1".into(),
            })
            .await
            .unwrap();
    };
    let rig = &r;
    let wait_output = move |want: Box<dyn Fn(Option<u64>) -> bool>| async move {
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                if want(pids(rig, "1").2) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("output pid change");
    };
    // First recycle respawns at once; the second within 60 s backs off 5 s (§5.4).
    kill().await;
    wait_output(Box::new(move |pid| pid.is_some() && pid != first.2)).await;
    let second = pids(&r, "1").2;
    kill().await;
    wait_output(Box::new(move |pid| pid.is_none() || pid != second)).await;
    let mut renamed = s.clone();
    renamed.output.ndi.as_mut().unwrap().name = "Renamed".into();
    let at = std::time::Instant::now();
    let err = r.manager.reconfigure_output(renamed).await.unwrap_err();
    assert!(at.elapsed() < Duration::from_secs(2), "{:?}", at.elapsed());
    assert!(err.message.contains("restarting"), "{err}");
    assert!(!err.message.contains("could not be restored"), "{err}");
    assert_eq!(r.manager.specs().await.unwrap(), vec![s.clone()]);
    assert!(r.health.channel_name("1").is_some(), "health entry retired");
    // The refusal touched no renderer: the active is the one started by `add`.
    assert_eq!(
        pids(&r, "1").0,
        first.0,
        "the refused reconfigure replaced the active renderer"
    );
    // The back-off ends and the respawn happens on the old config.
    wait_output(Box::new(move |pid| pid.is_some() && pid != second)).await;
    // The fake renderers never register a program page, so the D-028 start-up bound fails the
    // active as K3a five seconds after its launch and cold-restores it (the standby is rebuilt
    // as stale after 2 s). That is the supervisor working on a page-less fake, not this
    // test's subject; the back-off ends around the same moment, so the pid read here is not
    // evidence. What is: every renderer-side record was detected after the start-up bound,
    // so nothing on this path (the refusal, the back-off, the respawn) failed a renderer.
    let supervisor = r.health.snapshot().channels[0]
        .supervisor
        .clone()
        .expect("supervisor view");
    let records = supervisor["records"].as_array().expect("records").clone();
    let bound_ns = added_ns + supervisor::STARTUP_BOUND.as_nanos() as u64;
    for record in &records {
        if record["path"] == "output" {
            continue;
        }
        let detected = record["detectedNs"].as_u64().expect("detectedNs");
        assert!(
            detected >= bound_ns,
            "a renderer failed {:.3} s after add, before the start-up bound: {records:?}",
            detected.saturating_sub(added_ns) as f64 / 1e9
        );
    }
    assert_eq!(
        records.iter().filter(|r| r["path"] == "output").count(),
        2,
        "exactly the two injected output kills: {records:?}"
    );
    let output_pid = pids(&r, "1").2.expect("respawned output pid");
    let log = r
        .wait_log("ConfigureOutput for the current respawn", |log| {
            log.iter().any(|v| {
                v["role"] == "output"
                    && v["pid"].as_u64() == Some(output_pid)
                    && v.get("config").is_some()
            })
        })
        .await;
    let config = log
        .iter()
        .find(|v| {
            v["role"] == "output"
                && v["pid"].as_u64() == Some(output_pid)
                && v.get("config").is_some()
        })
        .unwrap();
    assert_eq!(config["config"]["ndi"]["name"], "Source 1");
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn manager_rejects_impossible_frame_allocations_before_launch() {
    let r = Rig::start();
    let mut s = r.spec("1");
    s.format.width = u32::MAX;
    s.format.height = u32::MAX;
    assert!(r.manager.add(s).await.is_err());
    assert!(
        r.log().is_empty(),
        "invalid resources must never launch children"
    );
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn health_exposes_exact_per_channel_process_scopes() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    r.manager.add(r.spec("1")).await.unwrap();
    r.manager.add(r.spec("2")).await.unwrap();
    let h = serde_json::to_value(r.health.snapshot()).unwrap();
    let first = &h["channels"][0];
    let second = &h["channels"][1];
    assert!(first["output"]["pid"].is_number(), "{first}");
    assert!(second["output"]["pid"].is_number(), "{second}");
    assert_ne!(first["output"]["pid"], second["output"]["pid"]);
    assert_ne!(first["renderer"]["pid"], second["renderer"]["pid"]);
    assert_eq!(first["output"], h["output"], "legacy fields stay channel 1");
    assert!(second["standby"]["pid"].is_number());
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn legacy_supervisor_start_keeps_cold_retry_after_initial_renderer_failure() {
    let r = Rig::start();
    r.bus.add_channel("1");
    let mut sup = Supervisor::new(
        supervisor::Env {
            channel: "1".into(),
            run: crate::new_token(),
            port: 1,
            data: r.root.clone(),
            format: proto::Format::HD1080P5994,
            mode: proto::DriveMode::A,
            epoch_mono_ns: noplayout_frames::clock::mono_ns(),
            bus: r.bus.clone(),
            rings: noplayout_frames::shm::Registry::new(r.root.join("rings.txt")),
            output: None,
            output_config: r.spec("1").output,
            renderer_exe: r.root.join("missing-renderer"),
            monitor: None,
            hub: None,
            preview: crate::preview_policy::Policy::default().subscribe(),
        },
        r.health.clone(),
        None,
    );
    let result = sup.start().await;
    drop(result);
    let until = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < until && sup.view().lock().unwrap().cold_restores == 0 {
        let wake = sup.wait().await;
        sup.handle(wake).await;
    }
    let attempts = sup.view().lock().unwrap().cold_restores;
    sup.shutdown().await;
    r.stop().await;
    assert!(attempts > 0, "legacy start must schedule a cold retry");
}
