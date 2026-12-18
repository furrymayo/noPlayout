//! Real output / real supervisor integration; no NDI runtime or renderer needed.
#[cfg(not(feature = "fault-inject"))]
#[test]
fn ordinary_output_refuses_configure_fault_hook() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_noplayout-output"))
        .args(["--channel", "1"])
        .env("NOPLAYOUT_FAULT_INJECT", "configure-sleep:3000")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("built without the fault-inject feature")
    );
}

#[cfg(feature = "fault-inject")]
mod enabled {
    use noplayout_core::{
        children::{self, Kind, Launch},
        health::{ChildHealth, HealthState},
        hostbus::HostBus,
        supervisor::{Env, Failure, Supervisor},
        time::TimeSource,
    };
    use noplayout_proto::{self as proto, Format};
    use std::sync::{Arc, RwLock};
    use std::time::Duration;

    #[test]
    fn t5_real_output_configure_hang_has_bounded_k6() {
        // No global env mutation: the fixture owns a fresh process and inherits the hook.
        std::process::Command::new(env!("CARGO_BIN_EXE_noplayout-output"))
            .output()
            .unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "enabled::real_output_fixture",
                "--ignored",
                "--nocapture",
            ])
            .env("NOPLAYOUT_FAULT_INJECT", "configure-sleep:3000")
            .status()
            .unwrap();
        assert!(status.success(), "real-output configure hang fixture");
    }

    #[test]
    #[ignore = "subprocess fixture, invoked by T5 with a private fault environment"]
    fn real_output_fixture() {
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap().block_on(async {
            let root = std::env::temp_dir().join(format!("k6-real-{}", noplayout_core::new_token()));
            std::fs::create_dir_all(&root).unwrap();
            let slot = Arc::new(RwLock::new(ChildHealth::starting()));
            let child = children::launch(Launch {
                kind: Kind::Output, exe: env!("CARGO_BIN_EXE_noplayout-output").into(),
                args: vec!["--channel".into(), "1".into()], output_format: Some(Format::HD1080P5994),
                env_remove: vec![], monitor: None,
            }, slot).await.unwrap();
            child.ping(Duration::from_secs(5)).await.unwrap();
            let confirmed_pong_ns = noplayout_frames::clock::mono_ns();
            let policy = noplayout_core::preview_policy::Policy::default();
            let preview = policy.subscribe();
            let env = Env {
                channel: "1".into(), run: "k6-real".into(), port: 0, data: root.clone(),
                format: Format::HD1080P5994, mode: proto::DriveMode::A, epoch_mono_ns: 0,
                bus: HostBus::start(&[], TimeSource::new(), None, None),
                rings: noplayout_frames::shm::Registry::new(root.join("rings")),
                output: None, output_config: proto::OutputConfig { ndi: None, monitor: Default::default() },
                renderer_exe: root.join("no-renderer"), monitor: None, hub: None, preview,
            };
            let mut supervisor = Supervisor::with_standby(env, HealthState::new(), Some(child), false);
            // start sends the startup configure, then fails the deliberately absent renderer.
            assert!(supervisor.start().await.is_err());
            let view = supervisor.view();
            let record = tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let wake = supervisor.wait().await;
                    supervisor.handle(wake).await;
                    let records = view.lock().unwrap().records.clone();
                    if let Some(record) = records.into_iter().find(|r| r.kind == Failure::K6) { break record; }
                }
            }).await.expect("K6 must detect the configure hang");
            let measured = Duration::from_nanos(record.detected_ns.saturating_sub(confirmed_pong_ns));
            supervisor.shutdown().await;
            std::fs::remove_dir_all(root).unwrap();
            println!("T5 real output: K6 {:?} after last confirmed Pong; process-only upper tolerance 2.9 s (scheduler + IPC), deterministic boundary covered separately", measured);
            assert!(measured > Duration::from_millis(2500), "too early: {measured:?}");
            assert!(measured <= Duration::from_millis(2900), "late detection: {measured:?}");
        });
    }
}
