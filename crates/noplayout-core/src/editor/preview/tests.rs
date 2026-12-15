//! The editor preview supervisor against a fake renderer child (the channel tests' entry
//! point, launched through a shell wrapper): lease rules, the launch, priority, crash,
//! lease expiry, stop and the memory guard. No CEF, no channel, no frame path.
use super::*;
use crate::designed::{FrameRate, Raster};
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

mod drafts;
mod loading;

struct Fx {
    root: PathBuf,
    health: HealthState,
}
impl Fx {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("np-editor-preview-{}", crate::new_token()));
        std::fs::create_dir_all(&root).unwrap();
        // The child is this test binary. The shared target dir may relink it while the test
        // runs (another worktree's cargo); a hard link pins the inode we were started from.
        let exe = root.join("test-exe");
        let current = std::env::current_exe().unwrap();
        if std::fs::hard_link(&current, &exe).is_err() {
            std::fs::copy(&current, &exe).unwrap();
        }
        // `exit-early` marker: the renderer refuses the role (what a build without the editor
        // role does today).
        let script = format!(
            "#!/bin/sh\nexport C0_FAKE_ROLE='renderer'\nexport C0_FAKE_LOG='{}'\nexport C0_FAKE_ARGS=\"$*\"\nprintf 'wrapper-start %s\\n' \"$$\" >> '{root}'/launch.trace\nif test -f '{root}'/delay-editor-startup; then printf 'held-before-exec\\n' >> '{root}'/launch.trace; sleep 5; fi\ntest ! -f '{root}'/exit-early || exit 1\nprintf 'before-exec %s\\n' \"$$\" >> '{root}'/launch.trace\nexec '{}' --exact channels::process_tests::fake_child_process --ignored --nocapture\n",
            root.join("events.jsonl").display(),
            exe.display(),
            root = root.display(),
        );
        let p = root.join("renderer");
        std::fs::write(&p, script).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700)).unwrap();
        if std::env::var_os("NOPLAYOUT_E_R11_SLOW_START").is_some() {
            std::fs::write(root.join("delay-editor-startup"), b"").unwrap();
        }
        Self {
            root,
            health: HealthState::new(),
        }
    }
    fn config(&self) -> PreviewConfig {
        let mut c = PreviewConfig::new(self.root.join("renderer"), self.root.join("cef-cache"));
        c.tick = Duration::from_millis(50);
        // Shorter than ADR 0145's 6 s so expiry runs in seconds. Active clients must renew
        // during startup too: the separately bounded Hello may take longer than this TTL.
        c.lease_ttl = Duration::from_secs(4);
        // The first exec of a freshly linked test binary can be slow on macOS; the engine's
        // own bound is `Kind::Renderer.hello_timeout()`.
        c.hello_timeout = Duration::from_secs(30);
        c
    }
    fn handle(&self, meter: Box<dyn Meter>, priority: Arc<dyn Priority>) -> PreviewHandle {
        PreviewHandle::start(self.config(), meter, priority, self.health.clone())
    }
    fn editor_health(&self) -> serde_json::Value {
        self.health.snapshot().editor.unwrap_or_default()
    }
    fn log(&self) -> Vec<serde_json::Value> {
        std::fs::read_to_string(self.root.join("events.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
}
impl Drop for Fx {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!(
                "E_R11_FIXTURE test={} launch_trace={:?} launch_log_present={}",
                std::thread::current().name().unwrap_or("unnamed"),
                std::fs::read_to_string(self.root.join("launch.trace")).unwrap_or_default(),
                self.root.join("events.jsonl").exists()
            );
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Records the pid it was asked to lower; `fail` refuses.
struct FakePriority {
    lowered: Mutex<Vec<u32>>,
    fail: bool,
}
impl Priority for FakePriority {
    fn lower(&self, pid: u32) -> Result<String, String> {
        self.lowered.lock().unwrap().push(pid);
        if self.fail {
            Err("EPERM".into())
        } else {
            Ok("nice +10 (fake)".into())
        }
    }
}
fn priority(fail: bool) -> Arc<FakePriority> {
    Arc::new(FakePriority {
        lowered: Mutex::new(Vec::new()),
        fail,
    })
}

/// A scripted meter: the tree MiB shared with the test, combined fixed.
struct FakeMeter {
    tree_mib: Arc<AtomicU64>,
    combined_mib: u64,
}
impl Meter for FakeMeter {
    fn sample(&mut self, _root_pid: u32) -> Option<Sample> {
        Some(Sample {
            tree_mib: self.tree_mib.load(Ordering::Relaxed),
            combined_mib: self.combined_mib,
        })
    }
}
fn meter(tree_mib: &Arc<AtomicU64>, combined_mib: u64) -> Box<FakeMeter> {
    Box::new(FakeMeter {
        tree_mib: tree_mib.clone(),
        combined_mib,
    })
}

fn designed_start() -> PreviewStart {
    PreviewStart::Designed {
        document_id: "doc".into(),
        document_revision: 3,
        request_id: "r1".into(),
        edit_sequence: 7,
        raster: Raster {
            width: 1920,
            height: 1080,
            frame_rate: FrameRate {
                numerator: 60000,
                denominator: 1001,
            },
        },
    }
}

fn lease_id(status: &PreviewStatus) -> String {
    match status {
        PreviewStatus::Starting { lease_id, .. }
        | PreviewStatus::Failed { lease_id, .. }
        | PreviewStatus::Running { lease_id, .. }
        | PreviewStatus::Stopped { lease_id, .. } => lease_id.clone(),
    }
}

/// The live UI renews independently of a pending launch/load/state request.
/// Model that protocol, not a retry or a longer timeout. Drop this before observing expiry.
struct LeaseClient(tokio::task::JoinHandle<()>);

impl Drop for LeaseClient {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn live_client(handle: &PreviewHandle, lease: &str) -> LeaseClient {
    let handle = handle.clone();
    let lease = lease.to_owned();
    LeaseClient(tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            if handle.renew(lease.clone()).await.is_err() {
                break;
            }
        }
    }))
}

async fn wait_for(
    handle: &PreviewHandle,
    lease: &str,
    ready: impl Fn(&PreviewStatus) -> bool,
) -> PreviewStatus {
    let began = std::time::Instant::now();
    let mut previous = None;
    tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            let s = handle.state(lease.into()).await.unwrap();
            let tag = match &s {
                PreviewStatus::Starting { .. } => "starting",
                PreviewStatus::Running { .. } => "running",
                PreviewStatus::Failed { .. } => "failed",
                PreviewStatus::Stopped { .. } => "stopped",
            };
            if previous != Some(tag) {
                eprintln!(
                    "E_R11_WAIT test={} elapsed_ms={} state={tag}",
                    std::thread::current().name().unwrap_or("unnamed"),
                    began.elapsed().as_millis()
                );
                previous = Some(tag);
            }
            if ready(&s) {
                return s;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("preview state never arrived")
}

#[tokio::test(flavor = "multi_thread")]
async fn renderer_pair_drop_counts_reach_only_editor_health_and_never_decrease() {
    let _fork = crate::FORK_GUARD.read().await;
    let fx = Fx::new();
    let handle = fx.handle(meter(&Arc::new(AtomicU64::new(100)), 1000), priority(false));
    let lease = lease_id(&handle.start_preview(designed_start()).await.unwrap());
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            handle.renew(lease.clone()).await.unwrap();
            if fx.editor_health()["droppedFrames"] == 3 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("renderer drop count must be visible in editor Health");
    // A State request is a barrier after the already queued renderer events.
    handle.state(lease.clone()).await.unwrap();
    assert_eq!(fx.editor_health()["droppedFrames"], 3);
    handle.stop(lease).await.unwrap();
    handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_lease_launches_a_niced_tree_renews_and_stops_it_whole() {
    let _fork = crate::FORK_GUARD.read().await;
    let fx = Fx::new();
    // A slow launch-log append must finish before Hello makes its PID visible in Health.
    std::fs::write(fx.root.join("delay-editor-launch-log"), b"").unwrap();
    // A legal cold start exceeds the lease but not the separately bounded Hello.
    std::fs::write(fx.root.join("delay-editor-startup"), b"").unwrap();
    let tree_mib = Arc::new(AtomicU64::new(100));
    let prio = priority(false);
    let handle = fx.handle(meter(&tree_mib, 1000), prio.clone());
    let mut events = handle.subscribe();
    assert_eq!(fx.editor_health()["state"], "idle");

    let started = handle.start_preview(designed_start()).await.unwrap();
    let lease = lease_id(&started);
    let _client = live_client(&handle, &lease);
    // The lease's editor session is open (ADR 0156 §11), named by the lease id, no page yet.
    assert_eq!(
        handle.sessions().info(&lease),
        Some(crate::editor::session::SessionInfo::default())
    );
    assert!(matches!(
        &started,
        PreviewStatus::Starting {
            source_kind: PreviewSourceKind::Designed,
            document_revision: 3,
            edit_sequence: 7,
            draft_hash: None,
            ..
        }
    ));
    // A second view: conflict, it may edit and save but not preview (ADR 0145 §2).
    assert_eq!(
        handle.start_preview(designed_start()).await,
        Err(PreviewError::LeaseHeld)
    );
    // The tree comes up, says hello and is niced; health shows the pid and the figures.
    let began = std::time::Instant::now();
    let mut previous = None;
    let health = tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            let h = fx.editor_health();
            let tag = h["state"].as_str().unwrap_or("unset").to_owned();
            if previous.as_ref() != Some(&tag) {
                eprintln!("E_R11_HEALTH test={} elapsed_ms={} state={} pid_present={} priority_present={}", std::thread::current().name().unwrap_or("unnamed"), began.elapsed().as_millis(), tag, h["pid"].is_number(), h["priority"].is_string());
                previous = Some(tag);
            }
            if h["pid"].is_number() && h["priority"].is_string() {
                return h;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(health["state"], "starting");
    assert_eq!(health["priority"], "nice +10 (fake)");
    assert_eq!(health["cefVersion"], "test");
    assert_eq!(health["softMib"], SOFT_MIB);
    assert_eq!(health["stopMib"], STOP_MIB);
    assert_eq!(health["combinedLimitMib"], COMBINED_MIB);
    assert_eq!(health["capFps"], 0, "hidden editor reports its actual cap");
    let pid = health["pid"].as_u64().unwrap() as u32;
    assert_eq!(*prio.lowered.lock().unwrap(), vec![pid]);
    // The child was launched as the editor role with its own cache dir, never a channel/slot.
    let launched = fx.log().into_iter().find(|l| l["pid"] == pid).unwrap();
    let args = launched["args"].as_str().unwrap();
    assert!(args.contains("--role editor"), "{args}");
    assert!(args.contains("--cache-dir"), "{args}");
    assert!(
        !args.contains("--channel") && !args.contains("--slot"),
        "{args}"
    );
    // The browser opened on the lease's private page at the document's raster, with the
    // page identity the session checks registrations against, hidden (cap 0) while no one
    // watches the frame route, relaying 960×540 q80 every paint (franky round 5 Q3 (a)).
    let opened = tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            if let Some(l) = fx.log().into_iter().find(|l| l["openEditor"].is_object()) {
                return l["openEditor"].clone();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        opened["url"],
        format!("http://127.0.0.1:0/host/editor.html?session={lease}")
    );
    assert_eq!(opened["width"], 1920);
    assert_eq!(opened["height"], 1080);
    assert_eq!(opened["pageInc"], 1);
    assert!(opened["pageToken"].as_str().is_some_and(|t| !t.is_empty()));
    assert_eq!(opened["capFps"], 0);
    assert_eq!(opened["monitor"], serde_json::json!([960, 540, 80, 1]));
    // A frame-route viewer: the cap goes to 10 and the tree's paints reach the route
    // (ADR 0145 §4, §8). No identity yet: no draft is loaded (that is Load, the D4.2 slice).
    let mut frames = handle.frames(&lease).expect("the lease has a frame route");
    assert!(handle.frames("nope").is_none());
    let latest = tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            if let Some(f) = frames.latest.borrow_and_update().clone() {
                return f;
            }
            frames.latest.changed().await.unwrap();
        }
    })
    .await
    .expect("a relayed paint");
    assert_eq!((latest.frame.width, latest.frame.height), (480, 270));
    assert!(frames.identity.borrow().is_none());
    let caps = |fx: &Fx| -> Vec<u64> {
        fx.log()
            .into_iter()
            .filter_map(|l| l["editorCap"].as_u64())
            .collect()
    };
    tokio::time::timeout(Duration::from_secs(40), async {
        while caps(&fx) != vec![10] {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the cap follows the viewer");
    assert_eq!(fx.editor_health()["capFps"], 10);
    drop(frames);
    tokio::time::timeout(Duration::from_secs(40), async {
        while caps(&fx) != vec![10, 0] {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the last viewer gone pauses the browser");
    assert_eq!(fx.editor_health()["capFps"], 0);
    // Samples arrive; the lease stays active while renewed.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let renewed = handle.renew(lease.clone()).await.unwrap();
    assert!(matches!(renewed, PreviewStatus::Starting { .. }));
    let h = fx.editor_health();
    assert_eq!(h["treeMib"], 100);
    assert_eq!(h["combinedMib"], 1000);
    assert_eq!(h["admission"], true);
    // Unknown lease ids are gone, not conflicts.
    assert_eq!(
        handle.renew("nope".into()).await,
        Err(PreviewError::LeaseGone)
    );
    assert_eq!(
        handle.state("nope".into()).await,
        Err(PreviewError::LeaseGone)
    );
    // Stop closes the whole tree now and releases the lease; a new Start is allowed.
    let stopped = handle.stop(lease.clone()).await.unwrap();
    assert!(matches!(stopped, PreviewStatus::Stopped { .. }));
    assert_eq!(fx.editor_health()["state"], "stopped");
    assert!(fx.editor_health()["pid"].is_null());
    // Stop closed the session with the tree.
    assert!(!handle.sessions().exists(&lease));
    assert_eq!(
        handle.renew(lease.clone()).await,
        Err(PreviewError::LeaseGone)
    );
    assert!(matches!(
        handle.state(lease.clone()).await.unwrap(),
        PreviewStatus::Stopped { .. }
    ));
    // Lifecycle frames went out in order: starting, then stopped.
    let first = events.recv().await.unwrap();
    assert!(matches!(first, PreviewStatus::Starting { .. }));
    let mut last = first;
    while let Ok(s) = events.try_recv() {
        last = s;
    }
    assert!(matches!(last, PreviewStatus::Stopped { .. }));
    let again = handle.start_preview(designed_start()).await.unwrap();
    assert_ne!(lease_id(&again), lease);
    assert!(handle.sessions().exists(&lease_id(&again)));
    handle.shutdown().await;
    assert!(!handle.sessions().exists(&lease_id(&again)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_renderer_that_refuses_the_role_fails_plainly_and_a_retry_is_a_new_lease() {
    let _fork = crate::FORK_GUARD.read().await;
    let fx = Fx::new();
    std::fs::write(fx.root.join("exit-early"), b"").unwrap();
    let tree_mib = Arc::new(AtomicU64::new(0));
    let handle = fx.handle(meter(&tree_mib, 0), priority(false));
    let lease = lease_id(&handle.start_preview(designed_start()).await.unwrap());
    let _client = live_client(&handle, &lease);
    let failed = wait_for(&handle, &lease, |s| {
        matches!(s, PreviewStatus::Failed { .. })
    })
    .await;
    let PreviewStatus::Failed { issues, health, .. } = failed else {
        unreachable!()
    };
    assert_eq!(issues[0].reason_code, "rendererStart");
    assert_eq!(issues[0].reason, wording::DID_NOT_START);
    assert_eq!(issues[0].r#where, "Preview");
    let health = health.unwrap();
    assert_eq!(
        health.last_failure.as_ref().map(|f| f.reason_code.as_str()),
        Some("rendererStart")
    );
    assert_eq!(fx.editor_health()["state"], "failed");
    // No auto-restart: the state stays failed until Try again (a new Start, no conflict).
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(matches!(
        handle.state(lease.clone()).await.unwrap(),
        PreviewStatus::Failed { .. }
    ));
    std::fs::remove_file(fx.root.join("exit-early")).unwrap();
    let retry = handle.start_preview(designed_start()).await.unwrap();
    assert_ne!(lease_id(&retry), lease);
    assert!(matches!(retry, PreviewStatus::Starting { .. }));
    assert_eq!(
        handle.state(lease).await,
        Err(PreviewError::LeaseGone),
        "the failed lease is superseded"
    );
    handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_priority_failure_fails_closed_and_a_crash_ends_only_this_tree() {
    let _fork = crate::FORK_GUARD.read().await;
    let fx = Fx::new();
    let tree_mib = Arc::new(AtomicU64::new(0));
    // Priority cannot be applied: the tree is closed again and the lease fails (ADR 0145 §5).
    let handle = fx.handle(meter(&tree_mib, 0), priority(true));
    let lease = lease_id(&handle.start_preview(designed_start()).await.unwrap());
    let _client = live_client(&handle, &lease);
    let failed = wait_for(&handle, &lease, |s| {
        matches!(s, PreviewStatus::Failed { .. })
    })
    .await;
    let PreviewStatus::Failed { issues, .. } = failed else {
        unreachable!()
    };
    assert_eq!(issues[0].reason_code, "priority");
    assert_eq!(issues[0].reason, wording::PRIORITY);
    assert!(fx.editor_health()["pid"].is_null());
    handle.shutdown().await;

    // A running tree that dies: failed with the crash wording, nothing restarted by itself.
    let handle = fx.handle(meter(&tree_mib, 0), priority(false));
    let lease = lease_id(&handle.start_preview(designed_start()).await.unwrap());
    let _crash_client = live_client(&handle, &lease);
    let pid = tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            if let Some(pid) = fx.editor_health()["pid"].as_u64() {
                return pid as u32;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    // SAFETY: plain kill(2) of a child we spawned.
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGKILL);
    }
    let failed = wait_for(&handle, &lease, |s| {
        matches!(s, PreviewStatus::Failed { .. })
    })
    .await;
    let PreviewStatus::Failed { issues, .. } = failed else {
        unreachable!()
    };
    assert_eq!(issues[0].reason_code, "rendererExited");
    assert_eq!(issues[0].reason, wording::CRASHED);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(fx.editor_health()["pid"].is_null(), "no restart");
    assert_eq!(fx.editor_health()["state"], "failed");
    handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_samples_over_the_stop_line_close_the_tree_and_an_unrenewed_lease_expires() {
    let _fork = crate::FORK_GUARD.read().await;
    let fx = Fx::new();
    let tree_mib = Arc::new(AtomicU64::new(700));
    let handle = fx.handle(meter(&tree_mib, 7000), priority(false));
    let lease = lease_id(&handle.start_preview(designed_start()).await.unwrap());
    let client = live_client(&handle, &lease);
    let pid = tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            let h = fx.editor_health();
            if let Some(pid) = h["pid"].as_u64()
                && h["treeMib"].is_number()
            {
                return pid as u32;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    // Over the soft line (700 > 640) and the combined line (7000 > 6144): still running, but
    // admission for new loads/captures is refused.
    let h = fx.editor_health();
    assert_eq!(h["state"], "starting");
    assert_eq!(h["admission"], false);
    // One sample over the stop line is not enough; two consecutive are.
    tree_mib.store(800, Ordering::Relaxed);
    let failed = wait_for(&handle, &lease, |s| {
        matches!(s, PreviewStatus::Failed { .. })
    })
    .await;
    let PreviewStatus::Failed { issues, .. } = failed else {
        unreachable!()
    };
    assert_eq!(issues[0].reason_code, "overBudget");
    assert_eq!(issues[0].reason, wording::STOPPED_OVER_BUDGET);
    assert!(fx.editor_health()["pid"].is_null());
    // The process is gone (SIGKILL after Shutdown grace at worst; the fake exits on Shutdown).
    tokio::time::timeout(Duration::from_secs(40), async {
        // SAFETY: kill with signal 0 only probes existence.
        while unsafe { libc::kill(pid as libc::pid_t, 0) } == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the editor tree should be gone");
    assert!(
        fx.health
            .snapshot()
            .events
            .iter()
            .any(|e| e.text.contains(wording::STOPPED_OVER_BUDGET))
    );

    // Expiry: a lease that is not renewed within the TTL ends and its tree closes.
    drop(client);
    tree_mib.store(10, Ordering::Relaxed);
    let lease = lease_id(&handle.start_preview(designed_start()).await.unwrap());
    let client = live_client(&handle, &lease);
    tokio::time::timeout(Duration::from_secs(40), async {
        while fx.editor_health()["pid"].is_null() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    drop(client);
    let stopped = wait_for(&handle, &lease, |s| {
        matches!(s, PreviewStatus::Stopped { .. })
    })
    .await;
    assert!(matches!(stopped, PreviewStatus::Stopped { .. }));
    assert!(fx.editor_health()["pid"].is_null());
    assert_eq!(handle.renew(lease).await, Err(PreviewError::LeaseGone));
    handle.shutdown().await;
}

#[tokio::test]
async fn invalid_preview_rasters_are_refused_before_any_tree_is_launched() {
    let fx = Fx::new();
    let memory = Arc::new(AtomicU64::new(1));
    let handle = fx.handle(meter(&memory, 1), priority(false));
    for (width, height, numerator, denominator) in [
        (0, 1080, 60000, 1001),
        (1920, 0, 60000, 1001),
        (u32::MAX, 1080, 60000, 1001),
        (8192, 8192, 60000, 1001),
        (1920, 1080, 0, 1001),
        (1920, 1080, 60000, 0),
    ] {
        let mut request = designed_start();
        let PreviewStart::Designed { raster, .. } = &mut request else {
            unreachable!()
        };
        *raster = Raster {
            width,
            height,
            frame_rate: FrameRate {
                numerator,
                denominator,
            },
        };
        assert_eq!(
            handle.start_preview(request).await,
            Err(PreviewError::Invalid)
        );
    }
    assert_eq!(fx.editor_health()["state"], "idle");
    assert!(fx.log().is_empty());
    handle.shutdown().await;
}

#[test]
fn the_sysinfo_meter_reads_this_process_tree() {
    let mut meter = SysinfoMeter::default();
    let sample = meter.sample(std::process::id()).expect("sysinfo available");
    assert!(sample.tree_mib > 0, "{sample:?}");
    // The combined figure counts noPlayout-named processes machine-wide; this test binary is
    // one. It is not bounded below by the tree: sibling tests' fake children are not so named.
    assert!(sample.combined_mib > 0, "{sample:?}");
}
