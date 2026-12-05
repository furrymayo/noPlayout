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
