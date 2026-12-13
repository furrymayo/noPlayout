//! PLAN §2.14 authority and handoff against real CEF pages (M4 task 9, ADR 0124 §6): real
//! renderer processes with the real host runtime, one 1-channel engine per test in harness mode,
//! the fixture packages. Build with `cargo xtask web`, `cargo xtask bundle` and
//! `cargo build -p noplayout-core -p noplayout-output`; run with `--ignored` (the kit calls
//! them). Each test prints one machine-readable summary line `cef_authority_<name>: k=v …`.
//! Functional evidence on whatever Mac runs it; not the D-027 reference-mini gate.

use futures_util::{SinkExt, StreamExt};
use noplayout_core::health::{Health, PageKind, StandbyState};
use noplayout_core::monitor::{NEXT, PreviewState};
use noplayout_core::{children, client, ctl};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_tungstenite::tungstenite::Message;

const TOKEN: &str = "cef-authority-test-only";
const LAYER: &str = "10";

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// One parsed `noplayout-renderer: preview stats: paints P skipped S sent N last L ms ago
/// [paused X] @T` line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PreviewStats {
    at: u64,
    paints: u64,
    sent: u64,
    paused: Option<bool>,
}

/// The next binary (JPEG) preview frame within `within`, answering `next` for it; text
/// (state) frames are skipped and returned alongside.
async fn next_jpeg(ws: &mut Ws, within: Duration) -> (Option<Vec<u8>>, Vec<String>) {
    let deadline = tokio::time::Instant::now() + within;
    let mut states = Vec::new();
    while tokio::time::Instant::now() < deadline {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(left, ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                states.push(v["state"].as_str().unwrap_or("?").to_owned());
            }
            Ok(Some(Ok(Message::Binary(b)))) => {
                assert!(b.starts_with(&[0xff, 0xd8]) && b.ends_with(&[0xff, 0xd9]));
                ws.send(Message::Text(NEXT.into())).await.unwrap();
                return (Some(b.to_vec()), states);
            }
            Ok(other) => panic!("preview monitor: {other:?}"),
            Err(_) => break,
        }
    }
    (None, states)
}

/// A stat-card update that animates for about a second (count-up 700 ms, highlight 1 s).
fn stat_card_update(n: u64) -> String {
    format!(
        r#"{{"stats":[{{"label":"PTS","value":"{}"}},{{"label":"REB","value":"{}"}},{{"label":"AST","value":"{}"}}]}}"#,
        10 + n,
        20 + n,
        30 + n
    )
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> PathBuf {
    repo().join("fixtures").join(name)
}

/// The engine serves the pages from `dist` (`web/dist/host`), built from `src` (`web/host`) by
/// `cargo xtask web`; `cargo xtask bundle` does not rebuild it. A dist older than a host source
/// runs the previous page logic silently (the page `Register` carries no protocol number), which
/// read as a bus fault once: the preview page built before ADR 0124 §2 never played its cued copy
/// and the monitor sent no second frame. Refuse to start on a missing or stale dist instead.
fn check_host_dist(dist: &Path, src: &Path) -> Result<(), String> {
    fn modified(dir: &Path) -> Vec<(PathBuf, std::time::SystemTime)> {
        std::fs::read_dir(dir)
            .map(|d| {
                d.filter_map(Result::ok)
                    .filter(|e| e.path().is_file())
                    .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
                    .collect()
            })
            .unwrap_or_default()
    }
    let built = modified(dist);
    let Some(oldest) = built.iter().min_by_key(|(_, t)| *t) else {
        return Err(format!(
            "no host pages at {}; run `cargo xtask web` first",
            dist.display()
        ));
    };
    if let Some(newest) = modified(src).into_iter().max_by_key(|(_, t)| *t)
        && newest.1 > oldest.1
    {
        return Err(format!(
            "{} is older than {}; run `cargo xtask web` first",
            oldest.0.display(),
            newest.0.display()
        ));
    }
    Ok(())
}

#[test]
fn check_host_dist_refuses_a_missing_or_stale_dist() {
    let root = std::env::temp_dir().join(format!(
        "cef-authority-dist-{}",
        noplayout_core::new_token()
    ));
    let (dist, src) = (root.join("dist"), root.join("src"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("ograf-host.ts"), "src").unwrap();
    let missing = check_host_dist(&dist, &src).unwrap_err();
    assert!(missing.contains("no host pages"), "{missing}");
    std::fs::create_dir_all(&dist).unwrap();
    std::fs::write(dist.join("ograf-host.js"), "built").unwrap();
    let base = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let set = |p: PathBuf, t: std::time::SystemTime| {
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(t)
            .unwrap();
    };
    // Built before the source changed (a merge touched `web/host` after the last `xtask web`).
    set(dist.join("ograf-host.js"), base);
    set(src.join("ograf-host.ts"), base + Duration::from_secs(60));
    let stale = check_host_dist(&dist, &src).unwrap_err();
    assert!(stale.contains("is older than"), "{stale}");
    // Rebuilt after it.
    set(dist.join("ograf-host.js"), base + Duration::from_secs(120));
    check_host_dist(&dist, &src).unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

struct Engine {
    child: tokio::process::Child,
    port: u16,
    root: PathBuf,
}

impl Engine {
    /// One channel, harness mode (`NOPLAYOUT_NDI=0`: no NDI runtime needed), real children.
    async fn start(standby: bool, tag: &str) -> Engine {
        Self::start_with(standby, tag, &[]).await
    }

    /// [`Engine::start`] with extra environment for the engine and its children.
    async fn start_with(standby: bool, tag: &str, extra_env: &[(&str, &str)]) -> Engine {
        let repo = repo();
        let root = std::env::temp_dir().join(format!(
            "cef-authority-{tag}-{}",
            noplayout_core::new_token()
        ));
        std::fs::create_dir_all(&root).unwrap();
        // Preview monitors are off by default on every computer (D-058); these tests are about
        // the preview, so the data dir's settings turn them on as the General switch would.
        let mut doc = serde_json::to_value(noplayout_core::settings::Settings::default()).unwrap();
        doc["ui"]["previewMonitors"] = Value::Bool(true);
        std::fs::write(
            root.join("settings.json"),
            serde_json::to_vec_pretty(&doc).unwrap(),
        )
        .unwrap();
        let renderer = std::env::var_os(children::ENV_RENDERER)
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let dir = repo.join("target/debug");
                if cfg!(target_os = "macos") {
                    dir.join("noplayout-renderer.app/Contents/MacOS/noplayout-renderer")
                } else {
                    dir.join(format!(
                        "noplayout-renderer{}",
                        std::env::consts::EXE_SUFFIX
                    ))
                }
            });
        let output = std::env::var_os(children::ENV_OUTPUT)
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                repo.join(format!(
                    "target/debug/noplayout-output{}",
                    std::env::consts::EXE_SUFFIX
                ))
            });
        assert!(renderer.is_file(), "build the renderer bundle first");
        assert!(output.is_file(), "build the output process first");
        let host = repo.join("web/dist/host");
        if let Err(e) = check_host_dist(&host, &repo.join("web/host")) {
            panic!("{e}");
        }
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_noplayout-engine"));
        for key in [
            "NOPLAYOUT_RATE",
            "NOPLAYOUT_SIZE",
            "NOPLAYOUT_NDI_LAYOUT",
            "NOPLAYOUT_NDI_FILL",
            "NOPLAYOUT_NDI_NAME",
            "NOPLAYOUT_CHANNELS",
            "NOPLAYOUT_FAULT_INJECT",
            "NOPLAYOUT_DUMP_PAINTS",
            "NOPLAYOUT_DUMP_AFTER",
        ] {
            command.env_remove(key);
        }
        for (k, v) in extra_env {
            command.env(k, v);
        }
        let mut child = command
            .args(["--port", "0"])
            .env(noplayout_core::paths::ENV_DATA_DIR, &root)
            .env(
                noplayout_core::paths::ENV_HOST_DIR,
                repo.join("web/dist/host"),
            )
            .env(children::ENV_OUTPUT, output)
            .env(children::ENV_RENDERER, renderer)
            .env("NOPLAYOUT_NDI", "0")
            .env("NOPLAYOUT_STANDBY", if standby { "1" } else { "0" })
            .env(noplayout_core::ENV_UI_TOKEN, TOKEN)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(
                std::fs::File::create(root.join("engine.log")).unwrap(),
            ))
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let port = tokio::time::timeout(Duration::from_secs(20), async {
            while let Some(line) = lines.next_line().await.unwrap() {
                if let Some(url) = line.strip_prefix("noplayout-engine: listening on http://") {
                    return url.parse::<std::net::SocketAddr>().unwrap().port();
                }
            }
            panic!("engine exited before its listening line");
        })
        .await
        .expect("engine listening line");
        let e = Engine { child, port, root };
        assert!(
            e.until(40, |e| e.supervisor().is_some_and(|s| !s["pages"]
                .as_array()
                .is_none_or(Vec::is_empty)))
                .await,
            "no program page registered within 40 s; log at {}",
            e.root.display()
        );
        e
    }

    fn health(&self) -> Option<Health> {
        client::get_health(self.port, Duration::from_secs(5)).ok()
    }

    fn supervisor(&self) -> Option<Value> {
        self.health()?
            .channels
            .into_iter()
            .find(|c| c.id == "1")?
            .supervisor
    }

    fn recovery(&self) -> Option<noplayout_core::health::RecoveryHealth> {
        self.health()?
            .channels
            .into_iter()
            .find(|c| c.id == "1")?
            .recovery
    }

    fn ctl_sync(port: u16, args: &[&str]) -> Value {
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let (_, req) = ctl::parse(&args).unwrap();
        let body = client::post_ctl(port, TOKEN, &req, Duration::from_secs(20))
            .unwrap_or_else(|e| panic!("ctl {args:?}: {e}"));
        serde_json::from_str(&body).unwrap_or_else(|e| panic!("{body}: {e}"))
    }

    async fn ctl(&self, args: &[&str]) -> Value {
        let port = self.port;
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        tokio::task::spawn_blocking(move || {
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            Self::ctl_sync(port, &a)
        })
        .await
        .unwrap()
    }

    /// A `ctl` fired without waiting: the result arrives on the returned task.
    fn ctl_background(&self, args: &[&str]) -> tokio::task::JoinHandle<Value> {
        let port = self.port;
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        tokio::task::spawn_blocking(move || {
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            Self::ctl_sync(port, &a)
        })
    }

    async fn import(&self, dir: PathBuf) -> String {
        let v = self.ctl(&["import", &dir.to_string_lossy()]).await;
        v["manifestUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("import: {v}"))
            .to_owned()
    }

    async fn until(&self, secs: u64, ok: impl Fn(&Engine) -> bool) -> bool {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
        while tokio::time::Instant::now() < deadline {
            if ok(self) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        ok(self)
    }

    async fn wait_standby_ready(&self) {
        assert!(
            self.until(40, |e| e
                .supervisor()
                .is_some_and(|s| s["standbyReady"] == true))
                .await,
            "standby never ready: {:?}",
            self.supervisor()
        );
    }

    /// Committed `Result` records per seq in the open show's on-air journal
    /// (`shows/<show-uuid>.onair.jsonl`, ADR 0122; the engine opens exactly one show here).
    fn journal_results(&self) -> BTreeMap<u64, Vec<Value>> {
        let shows = self.root.join("shows");
        let mut journals: Vec<PathBuf> = std::fs::read_dir(&shows)
            .map(|d| {
                d.filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.to_string_lossy().ends_with(".onair.jsonl"))
                    .collect()
            })
            .unwrap_or_default();
        journals.sort();
        assert!(
            journals.len() <= 1,
            "one open show, one journal: {journals:?}"
        );
        let text = journals
            .first()
            .map(|p| std::fs::read_to_string(p).unwrap_or_default())
            .unwrap_or_default();
        let mut per_seq: BTreeMap<u64, Vec<Value>> = BTreeMap::new();
        for line in text.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if v["kind"] == "result"
                && let Some(seq) = v["result"]["seq"].as_u64()
            {
                per_seq.entry(seq).or_default().push(v["result"].clone());
            }
        }
        per_seq
    }

    fn counters(&self) -> Value {
        self.supervisor()
            .map(|s| s["bus"].clone())
            .unwrap_or(Value::Null)
    }

    /// A `/ws/monitor/1/preview` client.
    async fn preview_ws(&self) -> Ws {
        let (ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://127.0.0.1:{}/ws/monitor/1/preview?token={TOKEN}",
            self.port
        ))
        .await
        .unwrap();
        ws
    }

    /// The preview page (role `preview`, no `inc`) is registered on the host bus.
    fn preview_page_on_bus(&self) -> bool {
        self.supervisor().is_some_and(|s| {
            s["pages"].as_array().is_some_and(|p| {
                p.iter()
                    .any(|p| p["role"] == "preview" && p["inc"].is_null())
            })
        })
    }

    /// The standby renderer's last 1 Hz `preview stats` line (`NOPLAYOUT_RENDERER_STATS=1`;
    /// the children inherit the engine's stderr, `engine.log`): `(paints, sent, paused)`,
    /// `paused` `None` when the line has no such field (a renderer from before D-056 option A).
    fn preview_stats(&self) -> Option<PreviewStats> {
        let log = std::fs::read_to_string(self.root.join("engine.log")).ok()?;
        let line = log
            .lines()
            .rev()
            .find(|l| l.contains("noplayout-renderer: preview stats:"))?;
        let field = |name: &str| -> Option<u64> {
            let mut words = line.split_whitespace();
            words.find(|w| *w == name)?;
            words.next()?.parse().ok()
        };
        Some(PreviewStats {
            at: line
                .split_whitespace()
                .last()?
                .strip_prefix('@')?
                .parse()
                .ok()?,
            paints: field("paints")?,
            sent: field("sent")?,
            paused: field("paused").map(|p| p == 1),
        })
    }

    /// The first `preview stats` line printed after `after` (the renderer prints one a second).
    async fn next_preview_stats(&self, after: &PreviewStats) -> PreviewStats {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            if let Some(s) = self.preview_stats()
                && s.at > after.at
            {
                return s;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("no preview stats line after @{} within 5 s", after.at);
    }

    async fn stop(mut self) {
        let port = self.port;
        let _ = tokio::task::spawn_blocking(move || {
            client::post_shutdown(port, TOKEN, Duration::from_secs(5))
        })
        .await;
        match tokio::time::timeout(Duration::from_secs(35), self.child.wait()).await {
            Ok(Ok(status)) if status.success() => {
                let _ = std::fs::remove_dir_all(&self.root);
            }
            other => {
                let _ = self.child.kill().await;
                tokio::time::sleep(Duration::from_secs(4)).await;
                panic!(
                    "engine did not stop cleanly ({other:?}); evidence at {}",
                    self.root.display()
                );
            }
        }
    }
}

/// Every seq in `1..=last` has exactly one committed result, none twice.
fn assert_one_result_each(results: &BTreeMap<u64, Vec<Value>>, last: u64) -> (usize, usize) {
    let mut synthetic = 0;
    for seq in 1..=last {
        let r = results
            .get(&seq)
            .unwrap_or_else(|| panic!("seq {seq} has no committed result"));
        assert_eq!(r.len(), 1, "seq {seq} committed {} times: {r:?}", r.len());
        if r[0]["statusMessage"] == "renderer lost before result" {
            synthetic += 1;
        }
    }
    (last as usize, synthetic)
}

/// (a) Only the active program page's results commit; the standby executed the same actions
/// (its applied seq reaches the bus's) and its identical results are dropped without a trace in
/// the journal: one committed result per seq, no mirror divergence, nothing counted as dropped.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF renderers; needs the renderer bundle, output and web host (cargo xtask)"]
async fn cef_authority_only_the_active_commits_and_standby_results_are_dropped() {
    let e = Engine::start(true, "a").await;
    e.wait_standby_ready().await;
    let m = e
        .import(fixture("basketball-ograf-package/bball-scorebug"))
        .await;
    assert_eq!(
        e.ctl(&["load", LAYER, &m]).await["result"]["statusCode"],
        200
    );
    assert_eq!(
        e.ctl(&["play", LAYER, "--skip"]).await["result"]["statusCode"],
        200
    );
    for _ in 0..3 {
        let v = e
            .ctl(&[
                "custom",
                LAYER,
                "addPoints",
                r#"{"team":"home","points":2}"#,
            ])
            .await;
        assert_eq!(v["result"]["statusCode"], 200, "{v}");
    }
    let v = e
        .ctl(&["update", LAYER, r#"{"homeAbbr":"HOM"}"#, "--skip"])
        .await;
    assert_eq!(v["result"]["statusCode"], 200, "{v}");
    let last = e.ctl(&["inspect"]).await["lastSeq"].as_u64().unwrap();
    assert_eq!(last, 6);
    // The standby applied every seq too (it ran the same actions live).
    let standby_inc = e.supervisor().unwrap()["standbyInc"].as_u64();
    assert!(
        e.until(10, |e| e.supervisor().is_some_and(|s| s["pages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["inc"].as_u64() == standby_inc
                && p["role"] == "program"
                && p["lastAppliedSeq"].as_u64() == Some(last)
                && p["held"] == 0)))
            .await,
        "standby page: {:?}",
        e.supervisor().map(|s| s["pages"].clone())
    );
    let results = e.journal_results();
    let (n, synthetic) = assert_one_result_each(&results, last);
    let c = e.counters();
    assert_eq!(c["mirrorDivergence"], 0, "{c}");
    assert_eq!(c["droppedResults"], 0, "{c}");
    assert_eq!(synthetic, 0);
    println!(
        "cef_authority_only_the_active_commits: seqs={n} committed_once=true synthetic={synthetic} \
         mirrorDivergence={} droppedResults={} standbyApplied={last}",
        c["mirrorDivergence"], c["droppedResults"]
    );
    e.stop().await;
}

/// (b) A result for an older generation is dropped after a re-take: the matchup's `play`
/// resolves at the end of its ≈1.4 s intro; a `load` onto the same layer meanwhile replaces the
/// instance, so the late result finds its generation gone and is counted, never committed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF renderers; needs the renderer bundle, output and web host (cargo xtask)"]
async fn cef_authority_old_generation_result_is_dropped_after_a_retake() {
    let e = Engine::start(true, "b").await;
    e.wait_standby_ready().await;
    let m = e
        .import(fixture("basketball-ograf-package/bball-matchup"))
        .await;
    assert_eq!(
        e.ctl(&["load", LAYER, &m]).await["result"]["statusCode"],
        200
    );
    let before = e.counters();
    let play = e.ctl_background(&["play", LAYER]);
    tokio::time::sleep(Duration::from_millis(150)).await;
    // The re-take: a new generation on the same layer while the old play is still animating.
    let reload = e.ctl(&["load", LAYER, &m]).await;
    assert_eq!(reload["result"]["statusCode"], 200, "{reload}");
    let play = play.await.unwrap();
    // The caller of the replaced generation's play gets no graphic result: the real host
    // runtime never reports for a retired generation (runtime.ts, "disposed-generation late
    // results"), and the engine forgot the seq's deadline with the instance.
    assert!(
        play["result"].is_null() || play["result"]["statusCode"] != 200,
        "a replaced generation's play must not answer 200: {play}"
    );
    // The engine's own drop rule needs the authoritative page's result to arrive *after* the
    // engine replaced the generation: an instant action (`update --skip`) fired together with
    // the re-taking `load`. The page answers seq n at once; when the load's dispatch gets to
    // the actor first, that answer finds its generation gone and is counted as dropped. The
    // window is a few hundred microseconds wide, so the pair is raced until it is seen.
    let mut reload = reload;
    let mut races = 0;
    let dropped = |e: &Engine| e.counters()["droppedResults"].as_u64().unwrap_or(0);
    while races < 25 && dropped(&e) <= before["droppedResults"].as_u64().unwrap_or(0) {
        races += 1;
        let update = e.ctl_background(&["update", LAYER, r#"{"homeName":"Race"}"#, "--skip"]);
        let load = e.ctl_background(&["load", LAYER, &m]);
        let (u, l) = (update.await.unwrap(), load.await.unwrap());
        assert_eq!(l["result"]["statusCode"], 200, "{l}");
        assert!(
            u["result"].is_null() || u["result"]["statusCode"] == 200,
            "an update never answers anything but its graphic's 200 or nothing: {u}"
        );
        reload = l;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        dropped(&e) > before["droppedResults"].as_u64().unwrap_or(0),
        "no late result for a replaced generation was seen in {races} races: counters={}",
        e.counters()
    );
    let view = e.ctl(&["inspect"]).await;
    let instances = view["instances"].as_array().unwrap();
    assert_eq!(instances.len(), 1, "{view}");
    assert_eq!(
        instances[0]["generation"], reload["dispatched"]["generation"],
        "only the last re-taken generation lives"
    );
    assert_eq!(instances[0]["pending"], 0, "nothing stays pending: {view}");
    let results = e.journal_results();
    // The old play's seq (2) has at most a synthetic result and never the graphic's 200.
    let old_play = results.get(&2).cloned().unwrap_or_default();
    assert!(
        old_play.iter().all(|r| r["statusCode"] != 200),
        "the old generation's play must not commit: {old_play:?}"
    );
    assert!(old_play.len() <= 1, "{old_play:?}");
    println!(
        "cef_authority_old_generation_result_is_dropped: droppedResults={} races={races} \
         oldPlayCommitted={} oldPlayAnswer={} liveGeneration={}",
        e.counters()["droppedResults"],
        old_play.len(),
        play["result"],
        instances[0]["generation"]
    );
    e.stop().await;
}

/// (c) Warm promotion at a seq barrier: a step sequence runs while the active renderer is
/// killed; after the promotion every seq has exactly one committed result (the new active's,
/// or the engine's 504 for what the old active never answered), none twice, and the channel's
/// state is consistent.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF renderers; needs the renderer bundle, output and web host (cargo xtask)"]
async fn cef_authority_warm_promotion_at_a_seq_barrier_loses_nothing() {
    let e = Engine::start(true, "c").await;
    e.wait_standby_ready().await;
    let m = e
        .import(fixture("basketball-ograf-package/bball-matchup"))
        .await;
    assert_eq!(
        e.ctl(&["load", LAYER, &m]).await["result"]["statusCode"],
        200
    );
    assert_eq!(e.ctl(&["play", LAYER]).await["result"]["statusCode"], 200);
    e.wait_standby_ready().await;
    let standby_at_start = e.supervisor().unwrap()["standbyInc"].as_u64().unwrap();
    let mut tasks = Vec::new();
    let mut pending_at_kill = 0;
    for i in 0..6 {
        let goto = if i % 2 == 0 { "1" } else { "0" };
        tasks.push(e.ctl_background(&["play", LAYER, "--goto", goto]));
        tokio::time::sleep(Duration::from_millis(150)).await;
        if i == 1 {
            // Loud preconditions (R-D2 #4): the standby that started with the engine is the one
            // being killed over, nothing has diverged (overlapping `--goto` steps used to flag a
            // healthy standby diverged and rebuild it), and steps are really in flight.
            let sup = e.supervisor().unwrap();
            assert_eq!(sup["bus"]["mirrorDivergence"], 0, "{sup}");
            assert_eq!(
                sup["standbyInc"].as_u64(),
                Some(standby_at_start),
                "the standby was rebuilt before the kill: {sup}"
            );
            assert_eq!(sup["standbyReady"], true, "{sup}");
            pending_at_kill = e.ctl(&["inspect"]).await["instances"][0]["pending"]
                .as_u64()
                .unwrap();
            assert!(pending_at_kill >= 1, "no step result pending at the kill");
            e.ctl(&["kill-renderer"]).await;
        }
    }
    let mut statuses = Vec::new();
    for t in tasks {
        statuses.push(
            t.await.unwrap()["result"]["statusCode"]
                .as_u64()
                .unwrap_or(0),
        );
    }
    assert!(
        e.until(20, |e| e.supervisor().is_some_and(|s| s["promotions"] == 1
            && s["records"][0]["kind"] == "K1"
            && s["records"][0]["path"] == "warm"))
            .await,
        "no warm promotion: {:?}",
        e.supervisor().map(|s| s["records"].clone())
    );
    let sup = e.supervisor().unwrap();
    let last = sup["lastSeq"].as_u64().unwrap();
    assert_eq!(last, 8, "load, play, six steps");
    // Every seq resolved exactly once, by the time the deadlines could have run (7 s).
    assert!(
        e.until(12, |e| {
            let r = e.journal_results();
            (1..=last).all(|s| r.get(&s).is_some_and(|v| v.len() == 1))
        })
        .await,
        "results: {:?}",
        e.journal_results()
    );
    let (n, synthetic) = assert_one_result_each(&e.journal_results(), last);
    assert_eq!(
        synthetic, 0,
        "the promoted standby executed every step live: no 504 (R-D2 #4)"
    );
    let view = e.ctl(&["inspect"]).await;
    assert_eq!(view["instances"].as_array().unwrap().len(), 1);
    assert_eq!(view["instances"][0]["pending"], 0, "{view}");
    let c = e.counters();
    assert_eq!(c["mirrorDivergence"], 0, "{c}");
    let diverged: Vec<(String, bool)> = sup["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["role"].as_str().unwrap_or("?").to_owned(),
                p["diverged"] == true,
            )
        })
        .collect();
    assert!(
        diverged.iter().all(|(_, d)| !d),
        "no live page diverged: {diverged:?}"
    );
    println!(
        "cef_authority_warm_promotion_barrier: seqs={n} committed_once=true synthetic504={synthetic} \
         statuses={statuses:?} pendingAtKill={pending_at_kill} barrier={} switchedMs={} \
         mirrorDivergence={} droppedResults={} pagesDiverged={diverged:?}",
        sup["records"][0]["kind"],
        sup["records"][0]["switchedMs"],
        c["mirrorDivergence"],
        c["droppedResults"]
    );
    e.stop().await;
}

/// (d) The replacement standby, rebuilt by snapshot after a promotion, reaches the active's
/// state: it is eligible again (exact for a timer-free graphic), applies a data update and a
/// step like the active, and its results agree with the committed ones (no mirror divergence,
/// no replay divergence).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF renderers; needs the renderer bundle, output and web host (cargo xtask)"]
async fn cef_authority_replacement_standby_rebuilt_by_snapshot_matches_the_active() {
    let e = Engine::start(true, "d").await;
    e.wait_standby_ready().await;
    let m = e
        .import(fixture("basketball-ograf-package/bball-matchup"))
        .await;
    assert_eq!(
        e.ctl(&["load", LAYER, &m]).await["result"]["statusCode"],
        200
    );
    assert_eq!(e.ctl(&["play", LAYER]).await["result"]["statusCode"], 200);
    assert_eq!(
        e.ctl(&["update", LAYER, r#"{"homeName":"Rebuilt"}"#, "--skip"])
            .await["result"]["statusCode"],
        200
    );
    e.wait_standby_ready().await;
    let old_standby = e.supervisor().unwrap()["standbyInc"].as_u64().unwrap();
    e.ctl(&["kill-renderer"]).await;
    assert!(
        e.until(20, |e| e.supervisor().is_some_and(
            |s| s["promotions"] == 1 && s["activeInc"].as_u64() == Some(old_standby)
        ))
        .await
    );
    // The replacement standby: a new incarnation, rebuilt from the snapshot, eligible again.
    assert!(
        e.until(40, |e| e.supervisor().is_some_and(|s| s["standbyReady"]
            == true
            && s["standbyInc"].as_u64().is_some_and(|i| i > old_standby)))
            .await,
        "replacement standby never ready: {:?}",
        e.supervisor()
    );
    let before = e.counters();
    // Live actions after the rebuild: both pages run them; only the active commits.
    assert_eq!(
        e.ctl(&["update", LAYER, r#"{"awayName":"After"}"#, "--skip"])
            .await["result"]["statusCode"],
        200
    );
    let step = e.ctl(&["play", LAYER, "--goto", "1", "--skip"]).await;
    assert_eq!(step["result"]["statusCode"], 200, "{step}");
    let last = e.ctl(&["inspect"]).await["lastSeq"].as_u64().unwrap();
    let standby_inc = e.supervisor().unwrap()["standbyInc"].as_u64();
    assert!(
        e.until(10, |e| e.supervisor().is_some_and(|s| s["pages"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |p| p["inc"].as_u64() == standby_inc && p["lastAppliedSeq"].as_u64() == Some(last)
            )))
        .await,
        "standby did not apply the live actions: {:?}",
        e.supervisor().map(|s| s["pages"].clone())
    );
    let view = e.ctl(&["inspect"]).await;
    assert_eq!(view["instances"][0]["currentStep"], 1, "{view}");
    assert_eq!(view["instances"][0]["data"]["awayName"], "After");
    assert_eq!(view["instances"][0]["data"]["homeName"], "Rebuilt");
    let sup = e.supervisor().unwrap();
    let c = e.counters();
    assert_eq!(c["mirrorDivergence"], before["mirrorDivergence"], "{c}");
    assert_eq!(c["replayDivergence"], 0, "{c}");
    assert_eq!(sup["standbyEligibility"], "exact", "{sup}");
    let rec = e.recovery().unwrap();
    assert_eq!(rec.standby.state, StandbyState::Ready);
    assert!(rec.pages.iter().any(|p| p.page == PageKind::ProgramStandby));
    println!(
        "cef_authority_replacement_standby_matches: standbyEligibility={} currentStep={} \
         mirrorDivergence={} replayDivergence={} standbyApplied={last}",
        sup["standbyEligibility"],
        view["instances"][0]["currentStep"],
        c["mirrorDivergence"],
        c["replayDivergence"]
    );
    e.stop().await;
}

/// (e) The preview page never commits: it registers token-less as a mirror on the standby,
/// applies every action (its applied seq follows the bus), shows the cued fixture graphic as it
/// will look on air (its local `playAction`, ADR 0124 §2; the monitor JPEG is no longer the
/// flat black frame) and leaves one committed result per seq.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF renderers; needs the renderer bundle, output and web host (cargo xtask)"]
async fn cef_authority_preview_page_never_commits() {
    let e = Engine::start(true, "e").await;
    e.wait_standby_ready().await;
    // The preview monitor: `restarting` first, `ok` once the standby's preview paints.
    let (mut ws, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{}/ws/monitor/1/preview?token={TOKEN}",
        e.port
    ))
    .await
    .unwrap();
    let mut states = Vec::new();
    let mut black: Vec<u8> = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while tokio::time::Instant::now() < deadline && black.is_empty() {
        match tokio::time::timeout(Duration::from_secs(5), ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                states.push(v["state"].as_str().unwrap_or("?").to_owned());
            }
            Ok(Some(Ok(Message::Binary(b)))) => {
                assert!(b.starts_with(&[0xff, 0xd8]) && b.ends_with(&[0xff, 0xd9]));
                black = b.to_vec();
                ws.send(Message::Text(NEXT.into())).await.unwrap();
            }
            other => panic!("preview monitor: {other:?}"),
        }
    }
    let black_len = black.len();
    assert!(
        black_len > 0,
        "no preview frame within 30 s; states {states:?}"
    );
    assert!(
        states
            .iter()
            .any(|s| PreviewState::Ok.frame().contains(s.as_str())),
        "the client saw `ok` before the first frame: {states:?}"
    );
    assert!(
        e.until(10, |e| e.supervisor().is_some_and(|s| s["pages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["role"] == "preview" && p["inc"].is_null())))
            .await,
        "no preview page on the bus: {:?}",
        e.supervisor().map(|s| s["pages"].clone())
    );
    // Cue a fixture graphic that, like every conformant OGraf graphic, draws nothing before
    // `playAction`: the preview page plays its cued copy locally with `skipAnimation` (ADR 0124
    // §2), so the monitor shows the item as it will look on air, not a black frame.
    let m = e
        .import(fixture("basketball-ograf-package/bball-lower-third"))
        .await;
    assert_eq!(
        e.ctl(&["load", LAYER, &m, "--cued"]).await["result"]["statusCode"],
        200
    );
    let mut cued: Vec<u8> = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while tokio::time::Instant::now() < deadline && cued.is_empty() {
        match tokio::time::timeout(Duration::from_secs(5), ws.next()).await {
            Ok(Some(Ok(Message::Binary(b)))) => {
                if b.as_ref() != black.as_slice() {
                    cued = b.to_vec();
                }
                ws.send(Message::Text(NEXT.into())).await.unwrap();
            }
            Ok(Some(Ok(Message::Text(_)))) => {}
            other => panic!("preview monitor: {other:?}"),
        }
    }
    let cued_len = cued.len();
    assert!(
        cued_len > 0 && cued_len > black_len,
        "the preview did not show the cued graphic: black {black_len} B, cued {cued_len} B"
    );
    // A cued item at rest paints once; the preview route must stay silent (no `no_signal`, no
    // other text frame) rather than report "no picture" over a correct picture (R-D2 #1).
    let quiet = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < quiet {
        let left = quiet.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(left, ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => panic!("text frame after the cued frame: {t}"),
            Ok(Some(Ok(Message::Binary(_)))) => {
                ws.send(Message::Text(NEXT.into())).await.unwrap();
            }
            Ok(other) => panic!("preview monitor: {other:?}"),
            Err(_) => break,
        }
    }
    // The preview's local play is never a sequenced action: the bus saw only the load.
    assert_eq!(e.ctl(&["inspect"]).await["lastSeq"], 1);
    assert_eq!(
        e.ctl(&[
            "update",
            "cued",
            r#"{"firstName":"Pre","lastName":"View"}"#,
            "--skip"
        ])
        .await["result"]["statusCode"],
        200
    );
    // Take it, then act on it: three pages (active, standby, preview) run every action.
    assert_eq!(
        e.ctl(&["play", "cued", "--skip"]).await["result"]["statusCode"],
        200
    );
    assert_eq!(
        e.ctl(&["update", LAYER, r#"{"detail":"On air"}"#, "--skip"])
            .await["result"]["statusCode"],
        200
    );
    let last = e.ctl(&["inspect"]).await["lastSeq"].as_u64().unwrap();
    assert!(
        e.until(10, |e| e.supervisor().is_some_and(|s| s["pages"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |p| p["role"] == "preview" && p["lastAppliedSeq"].as_u64() == Some(last)
            )))
        .await,
        "the preview page did not apply every seq: {:?}",
        e.supervisor().map(|s| s["pages"].clone())
    );
    let (n, synthetic) = assert_one_result_each(&e.journal_results(), last);
    let c = e.counters();
    assert_eq!(c["droppedResults"], 0, "{c}");
    assert_eq!(c["mirrorDivergence"], 0, "{c}");
    let rec = e.recovery().unwrap();
    assert!(rec.pages.iter().any(|p| p.page == PageKind::Preview));
    println!(
        "cef_authority_preview_never_commits: seqs={n} committed_once=true synthetic={synthetic} \
         previewApplied={last} blackJpeg={black_len} cuedJpeg={cued_len} states={states:?} \
         mirrorDivergence={} droppedResults={}",
        c["mirrorDivergence"], c["droppedResults"]
    );
    e.stop().await;
}

/// (f) D-056 option A (ADR 0124 amendment 2026-12-13): the preview pauses when nobody watches
/// and runs at about 10 fps when someone does. With no `/ws/monitor/1/preview` client the standby
/// sends the relay no preview frames while a cued graphic animates (its `sent` counter is flat
/// and its stats say `paused 1`); a viewer connecting gets a frame within 1 s and at most 11 fps
/// over 3 s of animation; after a static item is cued, the viewer leaves, the preview pauses and
/// a viewer comes back, a fresh non-black frame arrives within 1 s (the relay dropped its cached
/// frame at the pause, so the repaint on resume is what the viewer sees).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF renderers; needs the renderer bundle, output and web host (cargo xtask)"]
async fn cef_authority_preview_pauses_without_a_viewer() {
    let e = Engine::start_with(true, "f", &[("NOPLAYOUT_RENDERER_STATS", "1")]).await;
    e.wait_standby_ready().await;
    assert!(
        e.until(30, Engine::preview_page_on_bus).await,
        "no preview page on the bus: {:?}",
        e.supervisor().map(|s| s["pages"].clone())
    );
    // A first viewer: the black baseline (nothing cued), as in (e).
    let mut ws = e.preview_ws().await;
    let (black, states) = next_jpeg(&mut ws, Duration::from_secs(30)).await;
    let black = black.unwrap_or_else(|| panic!("no preview frame within 30 s; states {states:?}"));
    ws.close(None).await.unwrap();
    drop(ws);

    // 1. No viewer: cue an animating graphic and keep it animating with updates. After the
    //    2 s hysteresis the standby's preview is paused: no frame reaches the relay.
    let m = e
        .import(fixture("basketball-ograf-package/bball-stat-card"))
        .await;
    assert_eq!(
        e.ctl(&["load", LAYER, &m, "--cued"]).await["result"]["statusCode"],
        200
    );
    tokio::time::sleep(Duration::from_millis(3200)).await;
    let before = e
        .preview_stats()
        .expect("a preview stats line (NOPLAYOUT_RENDERER_STATS=1)");
    assert_eq!(
        before.paused,
        Some(true),
        "the standby's preview is not paused 3 s after the viewer left: {before:?}"
    );
    for n in 0..5 {
        let v = e.ctl(&["update", "cued", &stat_card_update(n)]).await;
        assert_eq!(v["result"]["statusCode"], 200, "{v}");
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    // Two more stats lines, so the window after the last update is counted too.
    let mid = e.next_preview_stats(&before).await;
    let after = e.next_preview_stats(&mid).await;
    assert_eq!(
        after.sent, before.sent,
        "preview frames reached the relay with no viewer (paused): {before:?} -> {after:?}"
    );
    let paused_paints = after.paints - before.paints;

    // 2. A viewer connects: a frame within 1 s, then at most 11 fps over 3 s of animation.
    let mut ws = e.preview_ws().await;
    let t0 = tokio::time::Instant::now();
    let (first, states) = next_jpeg(&mut ws, Duration::from_secs(1)).await;
    let resume_ms = t0.elapsed().as_millis();
    assert!(
        first.is_some(),
        "no preview frame within 1 s of a viewer connecting; states {states:?}"
    );
    let port = e.port;
    let driver = tokio::spawn(async move {
        for n in 10..18 {
            let update = stat_card_update(n);
            tokio::task::spawn_blocking(move || {
                Engine::ctl_sync(port, &["update", "cued", &update])
            })
            .await
            .unwrap();
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    });
    let window = Duration::from_secs(3);
    let t0 = tokio::time::Instant::now();
    let mut frames = 0u32;
    while t0.elapsed() < window {
        let left = window.saturating_sub(t0.elapsed());
        if next_jpeg(&mut ws, left).await.0.is_some() {
            frames += 1;
        }
    }
    driver.await.unwrap();
    let fps = f64::from(frames) / window.as_secs_f64();
    assert!(
        fps <= 11.0,
        "preview monitor ran at {fps:.1} fps with a viewer (cap is ~10)"
    );
    assert!(
        frames >= 3,
        "the cued graphic did not animate: {frames} frames in 3 s"
    );

    // 3. A static item is cued, the viewer leaves, the preview pauses, a viewer comes back:
    //    a non-black frame within 1 s even though the page has nothing new to paint.
    let m = e
        .import(fixture("basketball-ograf-package/bball-lower-third"))
        .await;
    assert_eq!(
        e.ctl(&["load", LAYER, &m, "--cued"]).await["result"]["statusCode"],
        200
    );
    // Its paint reaches this viewer first (the cued copy's local play, ADR 0124 §2).
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut seen_static = false;
    while tokio::time::Instant::now() < deadline && !seen_static {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        match next_jpeg(&mut ws, left).await.0 {
            Some(b) => seen_static = b != black,
            None => break,
        }
    }
    assert!(seen_static, "the cued lower third never reached the viewer");
    ws.close(None).await.unwrap();
    drop(ws);
    tokio::time::sleep(Duration::from_millis(3200)).await;
    let paused = e.preview_stats().unwrap();
    assert_eq!(paused.paused, Some(true), "{paused:?}");
    let mut ws = e.preview_ws().await;
    let t0 = tokio::time::Instant::now();
    let (back, states) = next_jpeg(&mut ws, Duration::from_secs(1)).await;
    let back_ms = t0.elapsed().as_millis();
    let back = back.unwrap_or_else(|| {
        panic!("no preview frame within 1 s of the viewer returning; states {states:?}")
    });
    assert!(
        back != black && back.len() > black.len(),
        "the frame after resume is black ({} B vs black {} B)",
        back.len(),
        black.len()
    );
    println!(
        "cef_authority_preview_pauses_without_a_viewer: pausedSentDelta={} pausedPaints={paused_paints} \
         resumeMs={resume_ms} viewerFps={fps:.1} frames3s={frames} staticResumeMs={back_ms} \
         resumeJpeg={} blackJpeg={}",
        after.sent - before.sent,
        back.len(),
        black.len()
    );
    e.stop().await;
}
