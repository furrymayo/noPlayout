//! Lifecycle tests use real control sockets and test-child processes, never CEF or NDI.
use super::*;
#[path = "channels_contract_tests.rs"]
mod contract_tests;
#[path = "channels_error_tests.rs"]
mod error_tests;
#[path = "channels_failure_tests.rs"]
mod failure_tests;
#[path = "channels_launch_tests.rs"]
mod launch_tests;
#[path = "channels_poison_tests.rs"]
mod poison_tests;
#[path = "channels_preview_tests.rs"]
mod preview_tests;
#[path = "channels_settings_tests.rs"]
mod settings_tests;
use crate::{health::HealthState, hostbus::HostBus, monitor::Hub, time::TimeSource};
use noplayout_proto::{self as proto, Down, Event, Hello, Up};
use std::{
    fs,
    hash::{Hash, Hasher},
    io::Write,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    time::Duration,
};

/// The one fake-child wrapper script that every rig's `output` and `renderer` symlink to
/// (option E, approved by Caleb 2026-12-14; root cause in t_951272a3).
///
/// macOS assesses every newly written executable on its first exec (syspolicyd/XProtect),
/// and those assessments queue system-wide. When each rig wrote two fresh wrapper scripts,
/// a loaded host pushed child spawns past the product's 5 s output-connect and 10 s
/// renderer deadlines. A fresh symlink to an already-assessed file is not assessed again,
/// so this script is exec'd once here (`--warm`), outside every launch deadline. Product
/// code and every timing constant are unchanged.
///
/// The script takes its rig root and its role from `$0`, the symlink path the supervisor
/// exec'd. That only works because the supervisor spawns the configured `output_exe` /
/// `renderer_exe` path as given, without resolving symlinks. If that ever changes, `$0`
/// names this file, and the wrapper exits 97 with a message saying so rather than letting
/// the tests time out.
///
/// The file is named by a hash of its contents (which include the test binary's path) and
/// published without clobbering. Parallel test processes and later runs of the same test
/// binary therefore share one already-assessed file. It is left in the temp dir on purpose:
/// one small file per test binary path, never rewritten, reused by the next run.
fn fake_wrapper() -> &'static PathBuf {
    static WRAPPER: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    WRAPPER.get_or_init(|| {
        // Markers the tests drop into a rig's root: `fail-standby` (slot b exits 7),
        // `fail-channel-2` (channel 2's children exit 7), `hold-hello` (every child delays
        // its Hello 3 s: a lifecycle step that blocks the manager actor), `fake-pages`
        // (each fake renderer runs a program page on the host bus and, on `OpenPreview`, a
        // preview page plus a preview monitor source; ADR 0124 tests). The role prefixes
        // also cover renamed copies such as `output-real` (launch tests).
        let script = format!(
            "#!/bin/sh\n\
             test \"$1\" = --warm && exit 0\n\
             root=\"${{0%/*}}\"\n\
             case \"${{0##*/}}\" in\n\
             output*) role=output;;\n\
             renderer*) role=renderer;;\n\
             *) echo \"fake child started as $0: the rig needs the configured symlink path, not a resolved one\" >&2; exit 97;;\n\
             esac\n\
             export C0_FAKE_ROLE=\"$role\"\n\
             export C0_FAKE_LOG=\"$root/events.jsonl\"\n\
             export C0_FAKE_ARGS=\"$*\"\n\
             case \"$*\" in *'--slot b'*) test ! -f \"$root\"/fail-standby || exit 7;; esac\n\
             case \"$*\" in *'--channel 2'*) test ! -f \"$root\"/fail-channel-2 || exit 7;; esac\n\
             test ! -f \"$root\"/hold-hello || sleep 3\n\
             exec '{}' --exact channels::process_tests::fake_child_process --ignored --nocapture\n",
            std::env::current_exe().unwrap().display(),
        );
        let mut hash = std::hash::DefaultHasher::new();
        script.hash(&mut hash);
        let dir = std::env::temp_dir();
        let path = dir.join(format!("noplayout-c0-fake-child-{:016x}.sh", hash.finish()));
        if fs::read_to_string(&path).ok().as_deref() != Some(script.as_str()) {
            let tmp = dir.join(format!("noplayout-c0-fake-child-{}.tmp", crate::new_token()));
            fs::write(&tmp, &script).unwrap();
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o700)).unwrap();
            // Publish without clobbering: replacing a file a parallel process already
            // warmed would make it a new, unassessed executable again.
            match fs::hard_link(&tmp, &path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("publishing {}: {e}", path.display()),
            }
            fs::remove_file(&tmp).unwrap();
        }
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            script,
            "stale fake-child wrapper {}: delete it",
            path.display()
        );
        let warm = std::process::Command::new(&path).arg("--warm").status();
        assert!(warm.unwrap().success(), "warming {}", path.display());
        path
    })
}

struct Rig {
    manager: ChannelManager,
    bus: HostBus,
    health: HealthState,
    monitor: Hub,
    root: PathBuf,
    /// The rig's loopback HTTP server (host WebSocket, monitor WebSocket), for fake pages.
    port: u16,
    stop: std::sync::Arc<tokio::sync::Notify>,
}
impl Rig {
    fn start() -> Self {
        let root = std::env::temp_dir().join(format!("c0-{}", crate::new_token()));
        fs::create_dir_all(&root).unwrap();
        // Fresh symlinks, not fresh scripts: see `fake_wrapper` for why.
        for role in ["output", "renderer"] {
            std::os::unix::fs::symlink(fake_wrapper(), root.join(role)).unwrap();
        }
        let (onair, _) = crate::hostbus::onair::OnAirLog::open(root.join("onair.jsonl")).unwrap();
        let bus = HostBus::start(&[], TimeSource::new(), Some(onair), None);
        let health = HealthState::new();
        let monitor = Hub::new();
        // A real loopback server so fake pages can register on `/ws/host/<ch>` (the program
        // URL the supervisor hands each fake renderer names this port).
        let std_listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        std_listener.set_nonblocking(true).unwrap();
        let port = std_listener.local_addr().unwrap().port();
        let listener = tokio::net::TcpListener::from_std(std_listener).unwrap();
        let stop = std::sync::Arc::new(tokio::sync::Notify::new());
        let state = std::sync::Arc::new(crate::http::ApiState {
            health: health.clone(),
            library: None,
            token: crate::token::LaunchToken::fixed(Some("rig".into())),
            shutdown: stop.clone(),
            hostbus: Some(bus.clone()),
            host_dir: None,
            faults: None,
            monitor: Some(monitor.clone()),
            outputs: None,
            ..crate::http::ApiState::default()
        });
        tokio::spawn(crate::http::serve(listener, state, stop.clone()));
        let manager = ChannelManager::start(Context {
            bus: bus.clone(),
            health: health.clone(),
            monitor: monitor.clone(),
            data: root.clone(),
            run: crate::new_token(),
            port,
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
            port,
            stop,
        }
    }
    fn spec(&self, id: &str) -> ChannelSpec {
        let mut s = specs_with_env(|_| None).unwrap().remove(0);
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
    /// Child launch/configure sends do not prove that the fake has logged them yet.
    async fn wait_log(
        &self,
        expected: &str,
        ready: impl Fn(&[serde_json::Value]) -> bool,
    ) -> Vec<serde_json::Value> {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let log = self.log();
                if ready(&log) {
                    break log;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "fake child log did not contain {expected} within 5 s; log so far: {:?}",
                self.log()
            )
        })
    }
    async fn stop(self) {
        self.manager.shutdown().await.unwrap();
        self.stop.notify_one();
        fs::remove_dir_all(&self.root).unwrap();
    }
}

/// What a fake program page does with one action or snapshot under the poison-test markers in
/// the rig root (`channels_poison_tests.rs`). No marker: answer at once, as before.
///
/// - `poison` holds a `customAction` id that hangs the page for good, the way a graphic's
///   endless loop blocks a real page's main thread: no beat, no answer, no `Synced`. It hangs
///   on the live `Action` and on a `Snapshot` journal entry of that id that is not
///   `quarantined` (the page replays it). `poison-inc` (space-separated) limits the hang to
///   those incarnations.
/// - `slow-action` holds lines `<id> <ms>` (every incarnation) or `<id> <ms> <inc>` (that one):
///   the page stays silent (no beat) that long, then answers 200 and beats again (a valid long
///   action); `slow-load` holds `<ms>` (a slow load).
/// - `hold-load` (ADR 0207): a load is held silent until the test writes `release-load`.
/// - `slow-load-beat-lag` holds `<n>` (ADR 0207): the first beat after a slow answer lags `n`
///   beat periods, on a socket with Nagle off.
/// - `stall-after-apply` holds `<id> <inc>`: that incarnation applies the action (one beat with
///   it as `lastAppliedSeq`), then freezes without answering, as a page does when something
///   after the action (a checkpoint tail, a CPU stall) stops it.
///
/// Every hang is appended to the rig's `events.jsonl` as `{"pageEvent":"hung","inc":…,
/// "seq":…,"replay":…}`: the test's own evidence of which incarnation entered which action,
/// live or as replay. It is test-side only; the engine never reads it.
mod page_markers {
    use serde_json::Value;
    use std::path::{Path, PathBuf};

    pub enum Act {
        Answer,
        Hang,
        Slow(u64),
        /// Apply (beat the seq as applied), then freeze without answering.
        StallAfterApply,
    }

    pub fn root() -> Option<PathBuf> {
        let log = PathBuf::from(std::env::var("C0_FAKE_LOG").ok()?);
        Some(log.parent()?.to_path_buf())
    }

    fn read(root: &Path, name: &str) -> Option<String> {
        std::fs::read_to_string(root.join(name))
            .ok()
            .map(|s| s.trim().to_owned())
    }

    fn poisons(root: &Path, inc: Option<u64>, id: &Value) -> bool {
        let Some(poison) = read(root, "poison") else {
            return false;
        };
        let incs = read(root, "poison-inc");
        id == poison.as_str()
            && incs.is_none_or(|l| {
                l.split_whitespace()
                    .any(|i| i.parse::<u64>().ok() == inc && inc.is_some())
            })
    }

    /// The live `Action` `v`.
    pub fn action(root: &Path, inc: Option<u64>, v: &Value) -> Act {
        if v["method"] == "customAction" {
            if let Some(s) = read(root, "stall-after-apply")
                && let Some((id, i)) = s.split_once(' ')
                && v["params"]["id"] == id
                && inc.is_some_and(|inc| i.trim().parse::<u64>().ok() == Some(inc))
            {
                return Act::StallAfterApply;
            }
            if poisons(root, inc, &v["params"]["id"]) {
                return Act::Hang;
            }
            if let Some(ms) = slow_ms(root, inc, &v["params"]["id"]) {
                return Act::Slow(ms);
            }
        }
        if v["method"] == "load"
            && let Some(ms) = read(root, "slow-load").and_then(|s| s.parse().ok())
        {
            return Act::Slow(ms);
        }
        if v["method"] == "load" && read(root, "hold-load").is_some() {
            return Act::Slow(HOLD_LOAD_MS);
        }
        Act::Answer
    }

    /// How long a `hold-load` page holds a load when the test never writes `release-load`.
    const HOLD_LOAD_MS: u64 = 30_000;

    /// `hold-load` (ADR 0207): a load is held silent until the test writes `release-load`; the
    /// page answers on its next beat tick, its beat right behind the answer.
    pub fn load_released(root: &Path) -> bool {
        root.join("release-load").exists()
    }

    /// `slow-load-beat-lag` holds `<n>` (ADR 0207): after answering a slow action or load the
    /// page skips its next `n` beats, so its first beat after the answer lags `n` beat periods
    /// (100 ms each). The page's socket also runs with Nagle off, so the gap is that and only
    /// that (Arm C of t_4965614d).
    pub fn beat_lag(root: &Path) -> Option<u32> {
        read(root, "slow-load-beat-lag").and_then(|s| s.parse().ok())
    }

    /// `slow-action` lines are `<id> <ms>` or `<id> <ms> <inc>`; a line naming this
    /// incarnation wins over one that names none.
    fn slow_ms(root: &Path, inc: Option<u64>, id: &Value) -> Option<u64> {
        let s = read(root, "slow-action")?;
        let mut any = None;
        for line in s.lines() {
            let mut w = line.split_whitespace();
            let (Some(l_id), Some(Ok(ms))) = (w.next(), w.next().map(str::parse::<u64>)) else {
                continue;
            };
            if id != l_id {
                continue;
            }
            match w.next().map(str::parse::<u64>) {
                None => any = any.or(Some(ms)),
                Some(Ok(i)) if Some(i) == inc => return Some(ms),
                Some(_) => {}
            }
        }
        any
    }

    /// The first non-quarantined poison entry a `Snapshot` would replay, if any.
    pub fn snapshot(root: &Path, inc: Option<u64>, v: &Value) -> Option<u64> {
        entries(v)
            .filter(|e| poisons(root, inc, &e["params"]["id"]))
            .filter_map(|e| e["seq"].as_u64())
            .min()
    }

    /// A `Snapshot` that replays a `slow-action` entry is as slow to apply as the live action.
    pub fn snapshot_slow(root: &Path, inc: Option<u64>, v: &Value) -> Option<u64> {
        entries(v).find_map(|e| slow_ms(root, inc, &e["params"]["id"]))
    }

    /// The `customAction` journal entries a `Snapshot` replays (quarantined ones are skipped).
    fn entries(v: &Value) -> impl Iterator<Item = &Value> {
        v["layers"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(v.get("cued").filter(|c| !c.is_null()))
            .flat_map(|l| l["journal"].as_array().into_iter().flatten())
            .filter(|e| e["method"] == "customAction" && e["quarantined"] != true)
    }

    pub fn log_hang(root: &Path, inc: Option<u64>, seq: u64, replay: bool) {
        log(
            root,
            serde_json::json!({"pageEvent": "hung", "inc": inc, "seq": seq, "replay": replay}),
        );
    }

    pub fn log_stall(root: &Path, inc: Option<u64>, seq: u64) {
        log(
            root,
            serde_json::json!({"pageEvent": "stalledAfterApply", "inc": inc, "seq": seq}),
        );
    }

    fn log(root: &Path, line: Value) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("events.jsonl"))
        {
            let _ = f.write_all(format!("{line}\n").as_bytes());
        }
    }
}

/// A fake host page (ADR 0124 tests): registers on the rig's host bus with `role` (and the
/// program identity when given), answers every `Snapshot` with `Synced`, every `Action` with a
/// 200 `Result`, and beats every 100 ms with the newest applied seq. It never runs a graphic.
/// A program page also follows the poison-test markers ([`page_markers`]).
/// Runs on its own thread with its own small runtime: the fake child's control loop is
/// synchronous.
fn fake_page(
    port: u16,
    channel: String,
    role: &'static str,
    identity: Option<(u64, String)>,
    run: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        use futures_util::{SinkExt, StreamExt};
        use serde_json::{Value, json};
        use std::sync::atomic::Ordering;
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let url = format!("ws://127.0.0.1:{port}/ws/host/{channel}");
            // Poison-test markers apply to program pages only.
            let markers = (role == "program")
                .then(page_markers::root)
                .flatten();
            let nodelay = markers
                .as_deref()
                .is_some_and(|r| page_markers::beat_lag(r).is_some());
            let Ok((mut ws, _)) =
                tokio_tungstenite::connect_async_with_config(url, None, nodelay).await
            else {
                return;
            };
            let mut reg = json!({"type":"Register","channel":channel,"role":role,"hostVersion":"0.0.1"});
            let inc = identity.as_ref().map(|(i, _)| *i);
            if let Some((inc, token)) = identity {
                reg["inc"] = json!(inc);
                reg["token"] = json!(token);
            }
            if ws.send(Message::Text(reg.to_string().into())).await.is_err() {
                return;
            }
            let mut applied = 0u64;
            let mut n = 0u64;
            let mut beats = tokio::time::interval(Duration::from_millis(100));
            // Hung for good on this seq: silent, answers nothing (the socket stays open).
            let mut hung: Option<u64> = None;
            // A slow action: silent until then, then this result and its seq.
            let mut slow: Option<(tokio::time::Instant, Value, u64)> = None;
            // Beats still to skip after a slow answer (`slow-load-beat-lag`).
            let mut quiet = 0u32;
            loop {
                tokio::select! {
                    _ = beats.tick() => {
                        if !run.load(Ordering::Relaxed) { return; }
                        if hung.is_some() { continue; }
                        if let Some((due, ..)) = &slow {
                            let released = markers.as_deref().is_some_and(page_markers::load_released);
                            if tokio::time::Instant::now() < *due && !released { continue; }
                            let (_, result, seq) = slow.take().unwrap();
                            applied = applied.max(seq);
                            if ws.send(Message::Text(result.to_string().into())).await.is_err() { return; }
                            quiet = markers.as_deref().and_then(page_markers::beat_lag).unwrap_or(0);
                        }
                        if quiet > 0 {
                            quiet -= 1;
                            continue;
                        }
                        n += 1;
                        let beat = json!({"type":"Beat","n":n,"rafCount":n,"lagMs":1.0,"lastAppliedSeq":applied});
                        if ws.send(Message::Text(beat.to_string().into())).await.is_err() { return; }
                    }
                    msg = ws.next() => {
                        let Some(Ok(Message::Text(t))) = msg else { return };
                        if hung.is_some() { continue; }
                        let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                        match v["type"].as_str() {
                            Some("Snapshot") => {
                                if let Some(root) = &markers
                                    && let Some(seq) = page_markers::snapshot(root, inc, &v)
                                {
                                    page_markers::log_hang(root, inc, seq, true);
                                    hung = Some(seq);
                                    continue;
                                }
                                let last = v["lastSeq"].as_u64().unwrap_or(0);
                                if let Some(root) = &markers
                                    && let Some(ms) = page_markers::snapshot_slow(root, inc, &v)
                                {
                                    let due = tokio::time::Instant::now() + Duration::from_millis(ms);
                                    let synced = json!({"type":"Synced","seq":applied.max(last)});
                                    slow = Some((due, synced, last));
                                    continue;
                                }
                                applied = applied.max(last);
                                let synced = json!({"type":"Synced","seq":applied});
                                if ws.send(Message::Text(synced.to_string().into())).await.is_err() { return; }
                            }
                            Some("Action") => {
                                let seq = v["seq"].as_u64().unwrap_or(0);
                                let mut result = json!({"type":"Result","seq":seq,"instanceId":v["instanceId"],
                                    "generation":v["generation"],"statusCode":200});
                                if v["method"] == "playAction" { result["currentStep"] = json!(0); }
                                match markers.as_ref().map(|root| (root, page_markers::action(root, inc, &v))) {
                                    Some((root, page_markers::Act::Hang)) => {
                                        page_markers::log_hang(root, inc, seq, false);
                                        hung = Some(seq);
                                        continue;
                                    }
                                    Some((_, page_markers::Act::Slow(ms))) => {
                                        let due = tokio::time::Instant::now() + Duration::from_millis(ms);
                                        slow = Some((due, result, seq));
                                        continue;
                                    }
                                    Some((root, page_markers::Act::StallAfterApply)) => {
                                        applied = applied.max(seq);
                                        n += 1;
                                        let beat = json!({"type":"Beat","n":n,"rafCount":n,"lagMs":1.0,"lastAppliedSeq":applied});
                                        if ws.send(Message::Text(beat.to_string().into())).await.is_err() { return; }
                                        page_markers::log_stall(root, inc, seq);
                                        hung = Some(seq);
                                        continue;
                                    }
                                    _ => {}
                                }
                                applied = applied.max(seq);
                                if ws.send(Message::Text(result.to_string().into())).await.is_err() { return; }
                            }
                            _ => {}
                        }
                    }
                }
            }
        });
    })
}

/// A fake preview monitor source (ADR 0124 tests): `Hello{Preview}` on the channel's monitor
/// socket with this launch's token, then one small frame every 200 ms while `open`, each
/// paid for by a returned credit (so the engine's credit flow is exercised, not bypassed).
fn fake_preview_monitor(
    name: String,
    token: String,
    open: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        use interprocess::local_socket::{Stream, prelude::*};
        use std::sync::atomic::Ordering;
        let Ok(stream) = Stream::connect(proto::socket_name(&name).unwrap()) else {
            return;
        };
        let mut tx = &stream;
        let mut rx = &stream;
        let hello = proto::MonitorUp::Hello {
            proto: proto::PROTO_VERSION,
            token,
            source: proto::MonitorSource::Preview,
        };
        if proto::write_frame(&mut tx, &hello).is_err() {
            return;
        }
        let mut credits = proto::MONITOR_CREDITS;
        let mut k = 0u64;
        let mut send_one = |k: u64, credits: &mut u32| -> bool {
            *credits -= 1;
            let frame = proto::MonitorUp::Frame(proto::MonitorFrame {
                k,
                width: 480,
                height: 270,
                jpeg: vec![0xff, 0xd8, k as u8, 0xff, 0xd9],
            });
            if proto::write_frame(&mut tx, &frame).is_err() {
                return false;
            }
            match proto::read_frame::<_, proto::MonitorDown>(&mut rx) {
                Ok(proto::MonitorDown::Credit { n }) => {
                    *credits += n;
                    true
                }
                Err(_) => false,
            }
        };
        while open.load(Ordering::Relaxed) {
            if credits > 0 {
                k += 1;
                if !send_one(k, &mut credits) {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        // Closed (ClosePreview or Role{active}): one paint was still in flight, as a real
        // renderer's can be until CEF's on_before_close. The relay must drop it (R-D2 #2).
        if credits > 0 {
            send_one(k + 1, &mut credits);
        }
    })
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
        serde_json::json!({"pid":pid,"role":role,"args":std::env::var("C0_FAKE_ARGS").unwrap(),
            "rt":std::env::var("NOPLAYOUT_RT_POLICY").ok(),
            "pin":std::env::var("NOPLAYOUT_CEF_PIN_FRAMES").ok(),
            "rate":std::env::var(proto::Format::ENV_RATE).ok(),
            "size":std::env::var(proto::Format::ENV_SIZE).ok()}),
    );
    let mut current = None;
    // `fake-pages` marker (ADR 0124 tests): run the pages a real renderer would.
    let log_path = PathBuf::from(std::env::var("C0_FAKE_LOG").unwrap());
    let root = log_path.parent().unwrap().to_path_buf();
    let pages = root.join("fake-pages").exists();
    // Opt-in receipt evidence for the configure-timeout test, never events.jsonl.
    let mut ping_log = root.join("ping-log").exists().then(|| {
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join(format!("pings-{pid}.txt")))
            .unwrap()
    });
    let mut channel_and_port: Option<(String, u16)> = None;
    let mut preview_open: Option<std::sync::Arc<std::sync::atomic::AtomicBool>> = None;
    let page_run = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut order = 0u64;
    // A slow acknowledgement (`STRAY`'s real ack, `DELAY`) is held here, not slept on: the
    // child keeps answering Pings while it waits. A blocking 200 ms sleep used 200 ms or more
    // of the supervisor's 500 ms K6 Pong deadline, so on a loaded host K6 recycled the output
    // mid-configure and the configure was restored instead of acked (t_c0335707).
    let mut held: Option<(std::time::Instant, Up)> = None;
    while let Ok(msg) = proto::read_frame::<_, Down>(&mut stream) {
        order += 1;
        // Pings arrive every 100 ms, so a held ack goes out 200-300 ms after its configure.
        if held
            .as_ref()
            .is_some_and(|(due, _)| std::time::Instant::now() >= *due)
            && let Some((_, ack)) = held.take()
        {
            proto::write_frame(&mut stream, &ack).unwrap();
        }
        match msg {
            Down::Ping { seq } => {
                if let Some(log) = &mut ping_log {
                    log.write_all(format!("{}\n", noplayout_frames::clock::mono_ns()).as_bytes())
                        .unwrap();
                }
                proto::write_frame(
                    &mut stream,
                    &Up::Pong(proto::Pong {
                        seq,
                        last_paint_seq: 0,
                        ui_latency_us: 0,
                    }),
                )
                .unwrap();
            }
            Down::ConfigureOutput(config) => {
                record(
                    &mut log,
                    serde_json::json!({"pid":pid,"role":role,"config":config}),
                );
                // Acks stay in configure order: an earlier held ack goes out first.
                if let Some((_, ack)) = held.take() {
                    proto::write_frame(&mut stream, &ack).unwrap();
                }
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
                }
                let slow = name == "STRAY" || name == "DELAY";
                // Every "NACK…" name is refused, so a channel can start on a nacking config
                // (startup ignores the ack) and then nack on both configure and restore.
                let ok = !name.starts_with("NACK");
                let why = (!ok).then(|| "the name is in use".to_owned());
                current = Some(config.clone());
                let ack = Up::Event(Event::OutputConfigured { config, ok, why });
                if slow {
                    let due = std::time::Instant::now() + Duration::from_millis(200);
                    held = Some((due, ack));
                } else {
                    proto::write_frame(&mut stream, &ack).unwrap();
                }
            }
            // Poison tests: a K2g on demand. The test writes the active incarnation to
            // `paint-stall` and sends `NdiCheckAgain`; the output reports one `PaintStall` for
            // it (a real output re-reports a continuing stall; once is enough for the engine).
            Down::NdiCheckAgain if role == "output" && root.join("paint-stall").exists() => {
                let inc = fs::read_to_string(root.join("paint-stall"))
                    .ok()
                    .and_then(|s| s.trim().parse::<u64>().ok());
                let _ = fs::remove_file(root.join("paint-stall"));
                if let Some(inc) = inc {
                    record(
                        &mut log,
                        serde_json::json!({"pid":pid,"role":role,"paintStall":inc,"order":order}),
                    );
                    proto::write_frame(
                        &mut stream,
                        &Up::Event(Event::PaintStall { inc, probe_seq: 1 }),
                    )
                    .unwrap();
                }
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
                    serde_json::json!({"pid":pid,"role":role,"inc":config.page_inc,"format":config.format,
                        "previewUrl":config.preview_url,"active":config.active,"order":order}),
                );
                // The program URL names the rig's server: `http://127.0.0.1:<port>/host/…`.
                let port = config
                    .url
                    .split(':')
                    .nth(2)
                    .and_then(|rest| rest.split('/').next())
                    .and_then(|p| p.parse::<u16>().ok());
                let channel = config
                    .url
                    .split("channel=")
                    .nth(1)
                    .and_then(|c| c.split('&').next())
                    .map(str::to_owned);
                if pages && let (Some(port), Some(ch)) = (port, channel) {
                    channel_and_port = Some((ch.clone(), port));
                    fake_page(
                        port,
                        ch,
                        "program",
                        Some((config.page_inc, config.page_token.clone())),
                        page_run.clone(),
                    );
                }
            }
            Down::OpenPreview => {
                record(
                    &mut log,
                    serde_json::json!({"pid":pid,"role":role,"openPreview":true,"order":order}),
                );
                if pages && let Some((ch, port)) = &channel_and_port {
                    let open = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
                    fake_page(*port, ch.clone(), "preview", None, open.clone());
                    if let Ok(name) = std::env::var(proto::ENV_MONITOR_NAME) {
                        fake_preview_monitor(
                            name,
                            std::env::var(proto::ENV_IPC_TOKEN).unwrap(),
                            open.clone(),
                        );
                    }
                    preview_open = Some(open);
                    proto::write_frame(
                        &mut stream,
                        &Up::Event(Event::PreviewLoaded { http_status: 200 }),
                    )
                    .unwrap();
                }
            }
            Down::ClosePreview => {
                record(
                    &mut log,
                    serde_json::json!({"pid":pid,"role":role,"closePreview":true,"order":order}),
                );
                if let Some(open) = preview_open.take() {
                    open.store(false, std::sync::atomic::Ordering::Relaxed);
                }
                proto::write_frame(&mut stream, &Up::Event(Event::PreviewClosed)).unwrap();
            }
            Down::Role { active } => {
                record(
                    &mut log,
                    serde_json::json!({"pid":pid,"role":role,"roleActive":active,"order":order}),
                );
                if active && let Some(open) = preview_open.take() {
                    open.store(false, std::sync::atomic::Ordering::Relaxed);
                }
            }
            Down::Shutdown => break,
            _ => {}
        }
    }
    page_run.store(false, std::sync::atomic::Ordering::Relaxed);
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
    enum Attempt {
        Pass,
        Inconclusive { gap_ms: u128, receipts: usize },
    }
    async fn timeout_attempt(n: u32) -> Attempt {
        let r = Rig::start();
        fs::write(r.root.join("ping-log"), []).unwrap();
        let s = r.spec("1");
        r.manager.add(s.clone()).await.unwrap();
        let pid = r.health.snapshot().output.pid.expect("first output pid");
        let mut bad = s.clone();
        bad.output.ndi.as_mut().unwrap().name = "TIMEOUT".into();
        let manager = r.manager.clone();
        let at = std::time::Instant::now();
        let at_ns = noplayout_frames::clock::mono_ns();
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
        let result = apply.await.unwrap();
        let observed_ns = noplayout_frames::clock::mono_ns();
        let err = result.unwrap_err();
        if err
            .message
            .contains("the output stopped while applying settings")
        {
            let receipts: Vec<u64> = fs::read_to_string(r.root.join(format!("pings-{pid}.txt")))
                .unwrap_or_else(|e| panic!("attempt {n} Ping log: {e}"))
                .lines()
                .map(|line| line.parse().expect("monotonic Ping receipt"))
                .filter(|&ns| ns <= observed_ns)
                .collect();
            let mut gaps: Vec<u64> = receipts
                .windows(2)
                .filter(|pair| pair[1] >= at_ns)
                .map(|pair| pair[1] - pair[0])
                .collect();
            // A recycled child cannot supply the receipt after its stall. Include the
            // trailing silence up to observing Lost, using the FIRST output's log only.
            gaps.push(observed_ns - receipts.last().expect("no Ping receipts before Lost"));
            let gap = Duration::from_nanos(*gaps.iter().max().unwrap());
            r.stop().await;
            // 400 ms = K6's 500 ms PONG_DEADLINE less one 100 ms heartbeat.
            assert!(
                gap >= Duration::from_millis(400),
                "Lost with no proven stall: K6 without its precondition is a real bug; attempt {n}, gaps_ns={gaps:?}"
            );
            return Attempt::Inconclusive {
                gap_ms: gap.as_millis(),
                receipts: receipts.len(),
            };
        }
        assert!(err.message.contains("5 seconds"), "{err}");
        assert!(at.elapsed() >= Duration::from_secs(5));
        assert_eq!(read.await.unwrap(), vec![s]);
        r.stop().await;
        Attempt::Pass
    }
    for n in 1..=2 {
        match timeout_attempt(n).await {
            Attempt::Pass => return,
            Attempt::Inconclusive { gap_ms, receipts } => {
                let _ = writeln!(
                    std::io::stderr().lock(),
                    "attempt {n} inconclusive: max Ping gap {gap_ms} ms ({receipts} receipts); D-068 extends D-024"
                );
            }
        }
    }
    panic!("two inconclusive attempts in a row (D-024 rule, D-068)");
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
    let old_pid = r.health.snapshot().output.pid.expect("initial output pid");
    r.wait_log("ConfigureOutput for the initial output", |log| {
        log.iter().any(|v| {
            v["role"] == "output"
                && v["pid"].as_u64() == Some(u64::from(old_pid))
                && v.get("config").is_some()
        })
    })
    .await;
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
    let output_pid = r
        .health
        .snapshot()
        .output
        .pid
        .expect("restarted output pid");
    assert_ne!(output_pid, old_pid);
    assert_eq!(r.manager.specs().await.unwrap(), vec![s]);
    let outputs: Vec<_> = r
        .wait_log("ConfigureOutput for the restarted output", |log| {
            log.iter().any(|v| {
                v["role"] == "output"
                    && v["pid"].as_u64() == Some(u64::from(output_pid))
                    && v.get("config").is_some()
            })
        })
        .await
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
