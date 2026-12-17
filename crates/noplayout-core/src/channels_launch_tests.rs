//! ADR 0138: isolated engine-side environments, real manager/child control sockets.
use super::*;

const RT: &str = "NOPLAYOUT_RT_POLICY";
const PIN: &str = "NOPLAYOUT_CEF_PIN_FRAMES";
const SCENARIO: &str = "C0_LAUNCH_SCENARIO";

async fn isolated(scenario: &str, explicit: bool) {
    let _fork = crate::FORK_GUARD.read().await;
    let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
    command.args([
        "--exact",
        "channels::process_tests::launch_tests::isolated_launch_scenario",
        "--ignored",
        "--nocapture",
    ]);
    for key in HARNESS_ENV_NAMES.iter().copied().chain([RT, PIN]) {
        command.env_remove(key);
    }
    command.env(SCENARIO, scenario);
    if explicit {
        command.env(RT, "qos").env(PIN, "0");
    }
    if scenario == "format" {
        command
            .env(proto::Format::ENV_RATE, "50")
            .env(proto::Format::ENV_SIZE, "1920x1080");
    }
    let mut child = command.kill_on_drop(true).spawn().unwrap();
    let status = tokio::time::timeout(Duration::from_secs(40), child.wait())
        .await
        .expect("bounded isolated launch test")
        .unwrap();
    assert!(
        status.success(),
        "{scenario}, explicit={explicit}: {status}"
    );
}

#[tokio::test]
async fn settings_launch_and_respawn_share_timing_profile() {
    isolated("profile", false).await;
    isolated("profile", true).await;
}

#[tokio::test]
async fn spec_format_reaches_children_despite_different_engine_environment() {
    isolated("format", true).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "isolated test entry point, invoked with a child-only environment"]
async fn isolated_launch_scenario() {
    use crate::settings::{self, ChannelOps, EngineResources, SettingsStore};
    let scenario = std::env::var(SCENARIO).unwrap();
    let r = Rig::start();
    let mut ops = ManagerChannelOps::new(r.manager.clone()).await.unwrap();
    let store = if scenario == "profile" {
        assert!(
            !harness_mode(),
            "launch-policy knobs must not select harness mode"
        );
        let mut doc = settings::Settings::default();
        // Held from port 0 until the store's public listener takes it over.
        doc.server.port = crate::test_ports::reserve_http(doc.server.scope);
        fs::write(
            r.root.join("settings.json"),
            serde_json::to_vec(&doc).unwrap(),
        )
        .unwrap();
        let (http, _router) = crate::http::RebindableServer::new();
        let (store, report) = SettingsStore::open(
            r.root.clone(),
            std::sync::Arc::new(settings::fs::RealFs),
            EngineResources::new(http, ops, super::settings_tests::Ross::default()),
        )
        .await
        .unwrap();
        assert!(!report.status.harness_mode);
        Some(store)
    } else {
        // Exercise the settings adapter's spec seam, not settings validation: UHD support
        // in the persisted product table is deliberately a separate card (D-055).
        assert_eq!(std::env::var(proto::Format::ENV_RATE).unwrap(), "50");
        assert_eq!(std::env::var(proto::Format::ENV_SIZE).unwrap(), "1920x1080");
        let mut spec = r.spec("1");
        spec.format = proto::Format {
            width: 3840,
            height: 2160,
            rate_num: 25,
            rate_den: 1,
        };
        ops.add(spec).await.unwrap();
        None
    };
    let initial = r
        .wait_log("three launches and renderer Configure", |log| {
            log.iter().filter(|v| v.get("args").is_some()).count() == 3
                && log.iter().filter(|v| v.get("format").is_some()).count() == 2
        })
        .await;
    let old_pid = r.health.snapshot().output.pid.unwrap();
    r.manager
        .fault(crate::ctl::Fault::KillOutput {
            channel: "1".into(),
        })
        .await
        .unwrap();
    let log = r
        .wait_log("output respawn", |log| {
            log.iter().any(|v| {
                v["role"] == "output"
                    && v.get("args").is_some()
                    && v["pid"].as_u64() != Some(u64::from(old_pid))
            })
        })
        .await;
    if scenario == "profile" {
        let first_air = cfg!(all(target_os = "macos", target_arch = "aarch64"));
        let rt = std::env::var(RT)
            .ok()
            .or_else(|| first_air.then(|| "tc-pacer".into()));
        let pin = std::env::var(PIN)
            .ok()
            .or_else(|| first_air.then(|| "1".into()));
        for launch in log.iter().filter(|v| v.get("args").is_some()) {
            assert_eq!(launch["rt"], serde_json::json!(rt), "{launch}");
            assert_eq!(launch["pin"], serde_json::json!(pin), "{launch}");
        }
    } else {
        for launch in log
            .iter()
            .filter(|v| v["role"] == "output" && v.get("args").is_some())
        {
            assert_eq!(launch["rate"], "25/1", "{launch}");
            assert_eq!(launch["size"], "3840x2160", "{launch}");
        }
        for renderer in initial.iter().filter(|v| v.get("format").is_some()) {
            assert_eq!(
                renderer["format"],
                serde_json::json!({"width":3840,"height":2160,"rate_num":25,"rate_den":1})
            );
        }
    }
    let expected_format = r.manager.specs().await.unwrap()[0].format;
    assert_load_format(&r, 10, expected_format).await;
    if scenario == "format" {
        // ADR 0141: retained instances replay their load using the new page's format.
        let mut changed = r.manager.specs().await.unwrap().remove(0);
        changed.format = proto::Format {
            rate_num: 50,
            rate_den: 1,
            ..proto::Format::HD1080P5994
        };
        r.manager.restart(changed.clone()).await.unwrap();
        assert_load_format(&r, 11, changed.format).await;
        let live = r.wait_onair(|live| live.len() == 2).await;
        let old = live.iter().find(|i| i.layer == 10).unwrap();
        assert_eq!(
            old.render_characteristics,
            crate::hostbus::state::render_characteristics(&changed.format),
            "restart must replay an existing instance with the new page's format"
        );
    }
    if let Some(store) = store {
        store.close().await;
    }
    r.stop().await;
}

/// A launch held after set_format lets an already-dispatched bus load land on the failed
/// attempt. Rollback must rebuild that instance too, and persist the corrected format.
#[tokio::test(flavor = "multi_thread")]
async fn failed_format_restart_restores_old_characteristics_for_inflight_loads() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut original = r.spec("1");
    original.format = proto::Format {
        rate_num: 25,
        rate_den: 1,
        ..proto::Format::UHD2160P5994
    };
    r.manager.add(original.clone()).await.unwrap();
    assert_load_format(&r, 10, original.format).await;
    fs::rename(r.root.join("output"), r.root.join("output-real")).unwrap();
    let wrapper = format!(
        "#!/bin/sh\ntest \"$1\" = --warm && exit 0\nif test \"$NOPLAYOUT_RATE\" = '50/1'; then\n touch '{root}/attempt-started'\n while test -f '{root}/hold-attempt'; do sleep 0.01; done\n exit 7\nfi\nexec '{root}/output-real' \"$@\"\n",
        root = r.root.display(),
    );
    fs::write(r.root.join("hold-attempt"), "").unwrap();
    fs::write(r.root.join("output"), wrapper).unwrap();
    fs::set_permissions(r.root.join("output"), fs::Permissions::from_mode(0o700)).unwrap();
    // This wrapper is a newly written executable: exec it once now so macOS's first-exec
    // assessment is paid here, not inside the restart's launch deadline (see `fake_wrapper`).
    let warm = std::process::Command::new(r.root.join("output"))
        .arg("--warm")
        .status();
    assert!(warm.unwrap().success());
    let mut changed = original.clone();
    changed.format = proto::Format {
        rate_num: 50,
        rate_den: 1,
        ..proto::Format::HD1080P5994
    };
    let manager = r.manager.clone();
    let attempted_format = changed.format;
    let restart = tokio::spawn(async move { manager.restart(changed).await });
    tokio::time::timeout(Duration::from_secs(5), async {
        while !r.root.join("attempt-started").exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("failed launch reached the new format");
    assert!(!r.manager.is_running("1"));
    assert_load_format(&r, 12, attempted_format).await;
    fs::remove_file(r.root.join("hold-attempt")).unwrap();
    assert!(restart.await.unwrap().is_err());
    assert_eq!(r.manager.specs().await.unwrap(), vec![original.clone()]);
    assert!(r.manager.is_running("1"));
    let mut page = r
        .bus
        .attach_page(
            "1",
            false,
            crate::hostbus::wire::Register {
                channel: "1".into(),
                role: crate::hostbus::wire::Role::WebFill,
                host_version: "0.0.1".into(),
                last_seq: None,
                inc: None,
                token: None,
            },
        )
        .await
        .unwrap();
    let crate::hostbus::wire::HostDown::Snapshot(snapshot) = page.recv().await.unwrap().unwrap()
    else {
        panic!("expected restored page snapshot");
    };
    assert_eq!(snapshot.layers.len(), 2);
    for layer in &snapshot.layers {
        assert_eq!(
            layer.render_characteristics,
            crate::hostbus::state::render_characteristics(&original.format)
        );
    }
    let live = r
        .wait_onair(|live| {
            live.len() == 2
                && live.iter().all(|i| {
                    i.render_characteristics
                        == crate::hostbus::state::render_characteristics(&original.format)
                })
        })
        .await;
    assert_eq!(live.len(), 2);
    page.gone().await;
    r.stop().await;
}

async fn assert_load_format(r: &Rig, layer: u32, format: proto::Format) {
    r.bus
        .channel("1")
        .unwrap()
        .command(Command::Load {
            layer,
            graphic_url: "/library/format/g.ograf.json".into(),
            data: None,
            cued: false,
        })
        .await
        .unwrap();
    let live = r
        .wait_onair(|live| live.iter().any(|i| i.layer == layer))
        .await;
    assert_eq!(
        live.iter()
            .find(|i| i.layer == layer)
            .unwrap()
            .render_characteristics,
        crate::hostbus::state::render_characteristics(&format)
    );
}
