//! Lifecycle tests use real control sockets and test-child processes, never CEF or NDI.
use super::*;
#[path = "channels_contract_tests.rs"]
mod contract_tests;
#[path = "channels_error_tests.rs"]
mod error_tests;
#[path = "channels_failure_tests.rs"]
mod failure_tests;
#[path = "channels_settings_tests.rs"]
mod settings_tests;
use crate::{health::HealthState, hostbus::HostBus, monitor::Hub, time::TimeSource};
use noplayout_proto::{self as proto, Down, Event, Hello, Up};
use std::{fs, io::Write, os::unix::fs::PermissionsExt, path::PathBuf, time::Duration};

struct Rig {
    manager: ChannelManager,
    bus: HostBus,
    health: HealthState,
    monitor: Hub,
    root: PathBuf,
}
impl Rig {
    fn start() -> Self {
        let root = std::env::temp_dir().join(format!("c0-{}", crate::new_token()));
        fs::create_dir_all(&root).unwrap();
        let exe = std::env::current_exe().unwrap();
        for role in ["output", "renderer"] {
            // Markers the tests drop into `root`: `fail-standby` (slot b exits 7),
            // `fail-channel-2` (channel 2's children exit 7), `hold-hello` (every child
            // delays its Hello 3 s: a lifecycle step that blocks the manager actor).
            let script = format!(
                "#!/bin/sh\nexport C0_FAKE_ROLE='{role}'\nexport C0_FAKE_LOG='{}'\nexport C0_FAKE_ARGS=\"$*\"\ncase \"$*\" in *'--slot b'*) test ! -f '{root}'/fail-standby || exit 7;; esac\ncase \"$*\" in *'--channel 2'*) test ! -f '{root}'/fail-channel-2 || exit 7;; esac\ntest ! -f '{root}'/hold-hello || sleep 3\nexec '{}' --exact channels::process_tests::fake_child_process --ignored --nocapture\n",
                root.join("events.jsonl").display(),
                exe.display(),
                root = root.display(),
            );
            let p = root.join(role);
            fs::write(&p, script).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let (onair, _) = crate::hostbus::onair::OnAirLog::open(root.join("onair.jsonl")).unwrap();
        let bus = HostBus::start(&[], TimeSource::new(), Some(onair), None);
        let health = HealthState::new();
        let monitor = Hub::new();
        let manager = ChannelManager::start(Context {
            bus: bus.clone(),
            health: health.clone(),
            monitor: monitor.clone(),
            data: root.clone(),
            run: crate::new_token(),
            port: 1,
            rings: noplayout_frames::shm::Registry::new(root.join("rings.txt")),
            mode: proto::DriveMode::A,
            output_exe: root.join("output"),
            renderer_exe: root.join("renderer"),
        });
        Self {
            manager,
            bus,
            health,
            monitor,
            root,
        }
    }
    fn spec(&self, id: &str) -> ChannelSpec {
        let mut s = specs_with_env(|_| None).remove(0);
        s.id = id.into();
        s.name = format!("Channel {id}");
        s.output.ndi.as_mut().unwrap().name = format!("Source {id}");
        s
    }
    /// The on-air journal once `ready` holds. The bus actor hands records to the journal's
    /// writer thread, so no actor round trip proves a line is on disk: poll (5 s bound).
    async fn wait_onair(
        &self,
        ready: impl Fn(&[crate::hostbus::onair::RestoredInstance]) -> bool,
    ) -> Vec<crate::hostbus::onair::RestoredInstance> {
        let file = self.root.join("onair.jsonl");
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let live = crate::hostbus::onair::read(&file).unwrap_or_default();
                if ready(&live) {
                    break live;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "on-air journal never reached the expected state: {:?}",
                crate::hostbus::onair::read(&file)
            )
        })
    }
    fn log(&self) -> Vec<serde_json::Value> {
        fs::read_to_string(self.root.join("events.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect()
    }
    async fn stop(self) {
        self.manager.shutdown().await.unwrap();
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
#[ignore = "test-child entry point; invoked only by the per-test launch wrappers"]
fn fake_child_process() {
    use interprocess::local_socket::{Stream, prelude::*};
    let role = std::env::var("C0_FAKE_ROLE").unwrap();
    let name = std::env::var(proto::ENV_IPC_NAME).unwrap();
    let token = std::env::var(proto::ENV_IPC_TOKEN).unwrap();
    let mut stream = Stream::connect(proto::socket_name(&name).unwrap()).unwrap();
    let pid = std::process::id();
    let hello = if role == "output" {
        Hello::Output(proto::OutputHello {
            proto: proto::PROTO_VERSION,
            version: "test".into(),
            pid,
            token,
            epoch: proto::Epoch {
                mono_ns: noplayout_frames::clock::mono_ns(),
                utc_100ns: 0,
            },
        })
    } else {
        Hello::Renderer(proto::RendererHello {
            proto: proto::PROTO_VERSION,
            renderer_version: "test".into(),
            cef_version: "test".into(),
            chromium_version: "test".into(),
            pid,
            token,
        })
    };
    proto::write_frame(&mut stream, &Up::Hello(hello)).unwrap();
    fn record(log: &mut fs::File, value: serde_json::Value) {
        // One append write per record: output and both renderer processes share this file.
        log.write_all(format!("{value}\n").as_bytes()).unwrap();
    }
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(std::env::var("C0_FAKE_LOG").unwrap())
        .unwrap();
    record(
        &mut log,
        serde_json::json!({"pid":pid,"role":role,"args":std::env::var("C0_FAKE_ARGS").unwrap()}),
    );
    let mut current = None;
    while let Ok(msg) = proto::read_frame::<_, Down>(&mut stream) {
        match msg {
            Down::Ping { seq } => proto::write_frame(
                &mut stream,
                &Up::Pong(proto::Pong {
                    seq,
                    last_paint_seq: 0,
                    ui_latency_us: 0,
                }),
            )
            .unwrap(),
            Down::ConfigureOutput(config) => {
                record(
                    &mut log,
                    serde_json::json!({"pid":pid,"role":role,"config":config}),
                );
                let name = config.ndi.as_ref().map(|n| n.name.as_str()).unwrap_or("");
                if name == "TIMEOUT" {
                    continue;
                }
                if name == "STRAY" {
                    let mut wrong = config.clone();
                    wrong.ndi = None;
                    proto::write_frame(
                        &mut stream,
                        &Up::Event(Event::OutputConfigured {
                            config: wrong,
                            ok: false,
                            why: Some("unrelated ack".into()),
                        }),
                    )
                    .unwrap();
                    std::thread::sleep(Duration::from_millis(200));
                }
                if name == "DELAY" {
                    std::thread::sleep(Duration::from_millis(200));
                }
                // Every "NACK…" name is refused, so a channel can start on a nacking config
                // (startup ignores the ack) and then nack on both configure and restore.
                let ok = !name.starts_with("NACK");
                let why = (!ok).then(|| "the name is in use".to_owned());
                current = Some(config.clone());
                proto::write_frame(
                    &mut stream,
                    &Up::Event(Event::OutputConfigured { config, ok, why }),
                )
                .unwrap();
            }
            Down::NdiCheckAgain
                if current
                    .as_ref()
                    .and_then(|c| c.ndi.as_ref())
                    .is_some_and(|n| n.name == "K5") =>
            {
                proto::write_frame(
                    &mut stream,
                    &Up::Event(Event::SenderStuck {
                        plane: "test".into(),
                        in_flight_ms: 2000,
                    }),
                )
                .unwrap();
            }
            Down::Configure(config) => {
                record(
                    &mut log,
                    serde_json::json!({"pid":pid,"role":role,"inc":config.page_inc,"format":config.format}),
                );
            }
            Down::Shutdown => break,
            _ => {}
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn manager_add_remove_and_last_channel_guard() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let a = r.spec("1");
    let b = r.spec("2");
    r.manager.add(a.clone()).await.unwrap();
    assert!(r.manager.add(a.clone()).await.is_err());
    r.manager.add(b).await.unwrap();
    let ch = r.bus.channel("2").unwrap();
    ch.command(crate::hostbus::state::Command::Load {
        layer: 1,
        graphic_url: "/g".into(),
        data: None,
        cued: false,
    })
    .await
    .unwrap();
    assert_eq!(r.manager.onair_count("2").await.unwrap(), 1);
    r.manager.remove("2").await.unwrap();
    assert!(r.bus.channel("2").is_none());
    assert!(ch.inspect().await.is_err());
    assert!(
        r.monitor
            .subscribe("2", proto::MonitorSource::Program)
            .is_none()
    );
    assert_eq!(r.health.snapshot().channels.len(), 1);
    assert_eq!(r.manager.specs().await.unwrap(), vec![a]);
    assert!(
        r.manager
            .remove("1")
            .await
            .unwrap_err()
            .message
            .contains("last channel")
    );
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn manager_reconfigure_ack_and_nack_keep_running_spec_truthful() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut s = r.spec("1");
    r.manager.add(s.clone()).await.unwrap();
    s.name = "Video Board".into();
    s.output.ndi.as_mut().unwrap().name = "Changed".into();
    r.manager.reconfigure_output(s.clone()).await.unwrap();
    assert_eq!(r.manager.specs().await.unwrap(), vec![s.clone()]);
    assert_eq!(r.health.channel_name("1").as_deref(), Some("Video Board"));
    let mut bad = s.clone();
    bad.output.ndi.as_mut().unwrap().name = "NACK".into();
    let err = r.manager.reconfigure_output(bad).await.unwrap_err();
    assert!(
        err.message.contains("Video Board") && err.message.contains("name is in use"),
        "{err}"
    );
    assert_eq!(r.manager.specs().await.unwrap(), vec![s]);
    assert_eq!(r.log().last().unwrap()["config"]["ndi"]["name"], "Changed");
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn manager_timeout_is_five_seconds_and_operations_are_serialized() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let s = r.spec("1");
    r.manager.add(s.clone()).await.unwrap();
    let mut bad = s.clone();
    bad.output.ndi.as_mut().unwrap().name = "TIMEOUT".into();
    let manager = r.manager.clone();
    let at = std::time::Instant::now();
    let apply = tokio::spawn(async move { manager.reconfigure_output(bad).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let reader = r.manager.clone();
    let read = reader.specs();
    tokio::pin!(read);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut read)
            .await
            .is_err()
    );
    let err = apply.await.unwrap().unwrap_err();
    assert!(err.message.contains("5 seconds"), "{err}");
    assert!(at.elapsed() >= Duration::from_secs(5));
    assert_eq!(read.await.unwrap(), vec![s]);
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn manager_restart_preserves_host_state_journal_and_reconfigures_new_output() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut s = r.spec("1");
    r.manager.add(s.clone()).await.unwrap();
    let ch = r.bus.channel("1").unwrap();
    use crate::hostbus::state::{Command, Target};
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
    ch.command(Command::Load {
        layer: 2,
        graphic_url: "/cue".into(),
        data: None,
        cued: true,
    })
    .await
    .unwrap();
    let before = ch.inspect().await.unwrap();
    assert_eq!(
        r.manager.onair_count("1").await.unwrap(),
        1,
        "cue is not on a layer"
    );
    let old_pid = r.health.snapshot().output.pid;
    s.format = crate::channelspec::FORMATS[1].1;
    s.layers = 12;
    r.manager.restart(s.clone()).await.unwrap();
    let after = ch.inspect().await.unwrap();
    assert_eq!(after.last_seq, before.last_seq);
    for (a, b) in after.instances.iter().zip(before.instances.iter()) {
        assert_eq!(
            (&a.instance_id, a.generation, a.journal_len),
            (&b.instance_id, b.generation, b.journal_len)
        );
    }
    assert_ne!(r.health.snapshot().output.pid, old_pid);
    assert_eq!(r.manager.specs().await.unwrap(), vec![s]);
    let outputs: Vec<_> = r
        .log()
        .into_iter()
        .filter(|v| v["role"] == "output" && v.get("config").is_some())
        .collect();
    assert_eq!(outputs.len(), 2);
    assert_ne!(outputs[0]["pid"], outputs[1]["pid"]);
    assert_eq!(outputs[0]["config"], outputs[1]["config"]);
    r.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn manager_k5_k6_respawns_resend_reconfigured_not_original_output() {
    let _fork = crate::FORK_GUARD.read().await;
    for k5 in [true, false] {
        let r = Rig::start();
        let mut s = r.spec("1");
        r.manager.add(s.clone()).await.unwrap();
        s.output.ndi.as_mut().unwrap().name = "K5".into();
        r.manager.reconfigure_output(s).await.unwrap();
        let pid = r.health.snapshot().output.pid;
        if k5 {
            r.manager
                .send_output("1", Down::NdiCheckAgain)
                .await
                .unwrap();
        } else {
            r.manager
                .fault(crate::ctl::Fault::KillOutput {
                    channel: "1".into(),
                })
                .await
                .unwrap();
        }
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                if r.log().iter().any(|v| {
                    v["role"] == "output"
                        && v["pid"].as_u64() != pid.map(u64::from)
                        && v["config"]["ndi"]["name"] == "K5"
                }) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            r.manager.specs().await.unwrap()[0]
                .output
                .ndi
                .as_ref()
                .unwrap()
                .name,
            "K5"
        );
        r.stop().await;
    }
}
