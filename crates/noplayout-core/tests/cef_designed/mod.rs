//! Shared harness for Package R's real-CEF integration targets (`cef_designed_protocol`,
//! `designed_recovery`): one 1-channel engine per case in harness mode with real renderer and
//! output children, the real host pages from `web/dist/host`, and a checkpoint-probe package
//! built on the exact Designed runtime bytes this binary embeds. Follows `cef_authority.rs`.
//!
//! Also the exercised-case receipt K's `scripts/m5/run.py` (recovery mode) reads:
//! `$NOPLAYOUT_DATA_DIR/m5-recovery-<target>.json` = `{"head", "cases": [{"name", "verdict",
//! "detail"}]}` with one entry per case this process actually ran. Written only when
//! `NOPLAYOUT_DATA_DIR` is set (kit runs), never in a plain `cargo test`.
#![allow(dead_code)]

use noplayout_core::health::Health;
use noplayout_core::{children, client, ctl};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, Once};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};

pub const TOKEN: &str = "cef-designed-test-only";
pub const LAYER: &str = "10";
/// A periodic interval no case can reach: "no checkpoint exists" (PLAN §2.13.6 test 1).
pub const INTERVAL_OUT_OF_REACH_MS: u64 = 3_600_000;

pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

// ---------------------------------------------------------------------------------------------
// Receipts
// ---------------------------------------------------------------------------------------------

/// The git HEAD this binary was built from: `NOPLAYOUT_BUILD_HEAD` at compile time, which the
/// kit build must set to the HEAD it stamps into `VERSION` (`run.py` compares the two); `null`
/// otherwise — never a hash read at run time, the executables run where no checkout exists.
pub fn build_head() -> Value {
    option_env!("NOPLAYOUT_BUILD_HEAD")
        .filter(|h| h.len() == 40 && h.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|h| Value::String(h.to_owned()))
        .unwrap_or(Value::Null)
}

struct Receipt {
    target: &'static str,
    cases: Vec<Value>,
}

static RECEIPT: Mutex<Option<Receipt>> = Mutex::new(None);
static RESET: Once = Once::new();

fn receipt_path(target: &str) -> Option<PathBuf> {
    std::env::var_os(noplayout_core::paths::ENV_DATA_DIR)
        .filter(|d| !d.is_empty())
        .map(|d| PathBuf::from(d).join(format!("m5-recovery-{target}.json")))
}

/// Start this process's receipt for `target` with an empty case list, replacing any file an
/// earlier run left. Zero executed cases therefore read as `"cases": []`, never as a pass.
pub fn open_receipt(target: &'static str) {
    RESET.call_once(|| {
        let mut guard = RECEIPT.lock().unwrap();
        *guard = Some(Receipt {
            target,
            cases: Vec::new(),
        });
        write_receipt(guard.as_ref().unwrap());
    });
}

#[test]
fn receipt_writer_keeps_empty_and_failed_cases_and_propagates_io_errors() {
    let root = std::env::temp_dir().join(format!("m5-receipt-{}", noplayout_core::new_token()));
    let path = root.join("receipt.json");
    let mut receipt = Receipt {
        target: "test",
        cases: Vec::new(),
    };
    write_receipt_at(&receipt, &path).unwrap();
    let empty: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(empty["cases"], json!([]));
    assert_eq!(empty["head"], build_head());
    receipt
        .cases
        .push(json!({"name":"executed", "verdict":"FAIL", "detail":"failed assertion"}));
    write_receipt_at(&receipt, &path).unwrap();
    let failed: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(failed["cases"], json!(receipt.cases));
    assert!(write_receipt_at(&receipt, &root.join("receipt.json/child.json")).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

fn write_receipt(receipt: &Receipt) {
    let Some(path) = receipt_path(receipt.target) else {
        return;
    };
    write_receipt_at(receipt, &path).expect("write the exercised-case receipt");
}

fn write_receipt_at(receipt: &Receipt, path: &Path) -> std::io::Result<()> {
    let body = json!({"head": build_head(), "cases": receipt.cases});
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&body)?)?;
    std::fs::rename(tmp, path)
}

fn record(target: &'static str, name: &str, verdict: &str, detail: &str) {
    open_receipt(target);
    let mut guard = RECEIPT.lock().unwrap();
    let receipt = guard.as_mut().unwrap();
    receipt
        .cases
        .push(json!({"name": name, "verdict": verdict, "detail": detail}));
    write_receipt(receipt);
    println!("{target}_{name}: verdict={verdict} {detail}");
}

/// Run one real-CEF case: the body's `Ok(detail)` records PASS, an `Err` or a panic records
/// FAIL (then re-panics so `cargo test` reports it too). The receipt names exactly the cases
/// that ran in this process.
pub async fn case<F>(target: &'static str, name: &str, body: F)
where
    F: std::future::Future<Output = Result<String, String>>,
{
    let outcome = futures_util::FutureExt::catch_unwind(std::panic::AssertUnwindSafe(body)).await;
    match outcome {
        Ok(Ok(detail)) => record(target, name, "PASS", &detail),
        Ok(Err(detail)) => {
            record(target, name, "FAIL", &detail);
            panic!("{name}: {detail}");
        }
        Err(payload) => {
            let detail = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_else(|| "panic".into());
            record(target, name, "FAIL", &detail);
            std::panic::resume_unwind(payload);
        }
    }
}

/// `Err` with the message unless the condition holds (a non-panicking assert for `case`).
pub fn check(ok: bool, what: impl std::fmt::Display) -> Result<(), String> {
    if ok { Ok(()) } else { Err(what.to_string()) }
}

// ---------------------------------------------------------------------------------------------
// The checkpoint-probe package on the embedded runtime bytes
// ---------------------------------------------------------------------------------------------

pub const PROBE_URL_SUFFIX: &str = "checkpoint-probe.ograf.json";

/// Write an importable OGraf package for `fixtures/designed/checkpoint-probe`: the exact
/// Designed runtime bytes this binary embeds, then the probe wrapper (`probe.mjs`, no imports),
/// then the one default export a Designed export ends with, delegating to the wrapped graphic.
/// The manifest is the editor's own (`package::manifest`) plus the two probe custom actions.
pub fn write_probe_package(dir: &Path) -> Result<(), String> {
    // Embedded inputs also work in the standalone M5 kit, without a checkout.
    write_probe_document_package(
        dir,
        include_bytes!("../../../../fixtures/designed/checkpoint-probe/document.json"),
    )
}

pub fn write_probe_document_package(dir: &Path, document_bytes: &[u8]) -> Result<(), String> {
    let runtime = noplayout_core::editor::runtime::RuntimeArtifact::embedded();
    if !runtime.is_playable() {
        return Err(format!(
            "the embedded Designed runtime is {:?}: build web/dist/designed (`cargo xtask web`) and rebuild noplayout-core",
            runtime.status()
        ));
    }
    let document = noplayout_core::designed::parse_document(document_bytes)
        .map_err(|e| format!("checkpoint-probe document: {e:?}"))?;
    let runtime_document = document.for_runtime();
    let document_json = serde_json::to_string(&runtime_document).map_err(|e| e.to_string())?;
    let document_hash = noplayout_core::editor::runtime::hex_sha256(document_json.as_bytes());
    let wrapper = include_str!("../../../../fixtures/designed/checkpoint-probe/probe.mjs");
    if wrapper.contains("\nimport ") || wrapper.starts_with("import ") {
        return Err("probe.mjs must stay import-free to be appended to the runtime bytes".into());
    }
    // Decorate only the test factory. E's generator still supplies the entire default class,
    // including construction/mounting; never maintain a second lazy-load adapter here.
    let instrumented = noplayout_core::editor::runtime::RuntimeArtifact::from_code(&format!(
        "{}\n{wrapper}\n\
         createDesignedRuntime = ((createDesignedRuntime) => (document, injection) => \
         createCheckpointProbe(createDesignedRuntime, injection, document).graphic)(createDesignedRuntime);\n",
        runtime.code()
    ));
    let module = instrumented.graphic_module(&document_json, &document_hash);
    let mut manifest =
        noplayout_core::editor::package::manifest(&runtime_document, 1, &document_hash);
    let declared_actions = manifest["customActions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    manifest["customActions"] = json!([
        {"id": "probe_bump", "name": "Bump a counter (test only)", "schema": null},
        {"id": "probe_arm_reject", "name": "Reject later restores (test only)", "schema": null},
        {"id": "probe_observe_clock", "name": "Observe a clock (test only)", "schema": null},
        {"id": "probe_observe_protocol", "name": "Observe protocol (test only)", "schema": null},
        {"id": "probe_block", "name": "Throttle page (test only)", "schema": null}
    ]);
    manifest["customActions"]
        .as_array_mut()
        .unwrap()
        .extend(declared_actions);
    // No thumbnail is rendered for the test package.
    manifest.as_object_mut().unwrap().remove("thumbnails");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(
        dir.join(PROBE_URL_SUFFIX),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(dir.join(noplayout_core::editor::package::MAIN_FILE), module)
        .map_err(|e| e.to_string())?;
    std::fs::write(dir.join("document.json"), document_json).map_err(|e| e.to_string())?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Engine
// ---------------------------------------------------------------------------------------------

/// Same rule as `cef_authority.rs`: refuse a missing or stale `web/dist/host`.
pub fn check_host_dist(dist: &Path, src: &Path) -> Result<(), String> {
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

#[derive(Clone, Debug)]
pub struct EngineOptions {
    pub standby: bool,
    /// `NOPLAYOUT_CHECKPOINT_INTERVAL_MS` (harness-mode only setting, ADR 0149 §2).
    pub checkpoint_interval_ms: u64,
    /// Reuse a data directory (K7: the supervised restart reads the same journal).
    pub root: Option<PathBuf>,
}

pub struct Engine {
    child: tokio::process::Child,
    pub port: u16,
    pub root: PathBuf,
}

impl Engine {
    pub async fn start(tag: &str, options: EngineOptions) -> Result<Engine, String> {
        Self::start_with_host(tag, options, None).await
    }

    pub async fn start_with_host(
        tag: &str,
        options: EngineOptions,
        host_override: Option<PathBuf>,
    ) -> Result<Engine, String> {
        let repo = repo();
        let root = options.root.clone().unwrap_or_else(|| {
            std::env::temp_dir().join(format!(
                "cef-designed-{tag}-{}",
                noplayout_core::new_token()
            ))
        });
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let bin = std::env::var_os("NOPLAYOUT_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| repo.join("target/debug"));
        let renderer = std::env::var_os(children::ENV_RENDERER)
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if cfg!(target_os = "macos") {
                    bin.join("noplayout-renderer.app/Contents/MacOS/noplayout-renderer")
                } else {
                    bin.join(format!(
                        "noplayout-renderer{}",
                        std::env::consts::EXE_SUFFIX
                    ))
                }
            });
        let output = std::env::var_os(children::ENV_OUTPUT)
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                bin.join(format!("noplayout-output{}", std::env::consts::EXE_SUFFIX))
            });
        check(renderer.is_file(), "build the renderer bundle first")?;
        check(output.is_file(), "build the output process first")?;
        let host = host_override
            .or_else(|| std::env::var_os(noplayout_core::paths::ENV_HOST_DIR).map(PathBuf::from))
            .unwrap_or_else(|| repo.join("web/dist/host"));
        check_host_dist(&host, &repo.join("web/host"))?;
        let engine = if std::env::var_os("NOPLAYOUT_BIN").is_some() {
            bin.join(format!("noplayout-engine{}", std::env::consts::EXE_SUFFIX))
        } else {
            PathBuf::from(env!("CARGO_BIN_EXE_noplayout-engine"))
        };
        let mut command = tokio::process::Command::new(engine);
        if options.checkpoint_interval_ms == 0 {
            command.env_remove(noplayout_core::hostbus::state::ENV_CHECKPOINT_INTERVAL_MS);
        } else {
            command.env(
                noplayout_core::hostbus::state::ENV_CHECKPOINT_INTERVAL_MS,
                options.checkpoint_interval_ms.to_string(),
            );
        }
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
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("engine.log"))
            .map_err(|e| e.to_string())?;
        let mut child = command
            .args(["--port", "0"])
            .env(noplayout_core::paths::ENV_DATA_DIR, &root)
            .env(noplayout_core::paths::ENV_HOST_DIR, host)
            .env(children::ENV_OUTPUT, output)
            .env(children::ENV_RENDERER, renderer)
            .env("NOPLAYOUT_NDI", "0")
            .env("NOPLAYOUT_STANDBY", if options.standby { "1" } else { "0" })
            .env(noplayout_core::ENV_UI_TOKEN, TOKEN)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(log))
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let port = tokio::time::timeout(Duration::from_secs(20), async {
            while let Some(line) = lines.next_line().await.unwrap_or(None) {
                if let Some(url) = line.strip_prefix("noplayout-engine: listening on http://") {
                    return url.parse::<std::net::SocketAddr>().ok().map(|a| a.port());
                }
            }
            None
        })
        .await
        .ok()
        .flatten()
        .ok_or_else(|| {
            format!(
                "engine printed no listening line; log at {}",
                root.display()
            )
        })?;
        let e = Engine { child, port, root };
        check(
            e.until(40, |e| {
                e.supervisor()
                    .is_some_and(|s| !s["pages"].as_array().is_none_or(Vec::is_empty))
            })
            .await,
            format!(
                "no program page registered within 40 s; log at {}",
                e.root.display()
            ),
        )?;
        Ok(e)
    }

    pub fn health(&self) -> Option<Health> {
        client::get_health(self.port, Duration::from_secs(5)).ok()
    }

    pub fn supervisor(&self) -> Option<Value> {
        self.health()?
            .channels
            .into_iter()
            .find(|c| c.id == "1")?
            .supervisor
    }

    pub fn recovery(&self) -> Option<noplayout_core::health::RecoveryHealth> {
        self.health()?
            .channels
            .into_iter()
            .find(|c| c.id == "1")?
            .recovery
    }

    /// Bus counters (`hostbus::state::Counters`, camelCase) from the supervisor health.
    pub fn counters(&self) -> Value {
        self.supervisor()
            .map(|s| s["bus"].clone())
            .unwrap_or(Value::Null)
    }

    pub fn counter(&self, name: &str) -> u64 {
        self.counters()[name].as_u64().unwrap_or(0)
    }

    fn ctl_sync(port: u16, args: &[&str]) -> Result<Value, String> {
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let (_, req) = ctl::parse(&args).map_err(|e| format!("ctl {args:?}: {e}"))?;
        let body = client::post_ctl(port, TOKEN, &req, Duration::from_secs(20))
            .map_err(|e| format!("ctl {args:?}: {e}"))?;
        serde_json::from_str(&body).map_err(|e| format!("ctl {args:?}: {body}: {e}"))
    }

    pub async fn ctl(&self, args: &[&str]) -> Result<Value, String> {
        let port = self.port;
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        tokio::task::spawn_blocking(move || {
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            Self::ctl_sync(port, &a)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    /// A `ctl` fired without waiting: the result arrives on the returned task.
    pub fn ctl_background(&self, args: &[&str]) -> tokio::task::JoinHandle<Result<Value, String>> {
        let port = self.port;
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        tokio::task::spawn_blocking(move || {
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            Self::ctl_sync(port, &a)
        })
    }

    pub async fn import(&self, dir: &Path) -> Result<String, String> {
        let v = self.ctl(&["import", &dir.to_string_lossy()]).await?;
        v["manifestUrl"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("import: {v}"))
    }

    /// Import the probe package into this engine's library and load it on [`LAYER`].
    pub async fn load_probe(&self) -> Result<String, String> {
        let dir = self.root.join("probe-package");
        write_probe_package(&dir)?;
        let url = self.import(&dir).await?;
        let r = self.ctl(&["load", LAYER, &url]).await?;
        check(r["result"]["statusCode"] == 200, format!("load: {r}"))?;
        Ok(url)
    }

    /// `probe_bump key` (optionally held by the page for `hold_ms`) through the real action path.
    pub async fn bump(&self, key: &str, hold_ms: Option<u64>) -> Result<Value, String> {
        let payload = match hold_ms {
            Some(ms) => json!({"key": key, "holdMs": ms}),
            None => json!({"key": key}),
        }
        .to_string();
        self.ctl(&["custom", LAYER, "probe_bump", &payload]).await
    }

    pub fn bump_background(
        &self,
        key: &str,
        hold_ms: u64,
    ) -> tokio::task::JoinHandle<Result<Value, String>> {
        let payload = json!({"key": key, "holdMs": hold_ms}).to_string();
        self.ctl_background(&["custom", LAYER, "probe_bump", &payload])
    }

    pub async fn until(&self, secs: u64, ok: impl Fn(&Engine) -> bool) -> bool {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
        while tokio::time::Instant::now() < deadline {
            if ok(self) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        ok(self)
    }

    pub async fn wait_standby_ready(&self) -> Result<(), String> {
        check(
            self.until(40, |e| {
                e.supervisor().is_some_and(|s| s["standbyReady"] == true)
            })
            .await,
            format!("standby never ready: {:?}", self.supervisor()),
        )
    }

    /// Wait until `counter` reaches at least `at_least`.
    pub async fn wait_counter(&self, name: &str, at_least: u64, secs: u64) -> Result<u64, String> {
        check(
            self.until(secs, |e| e.counter(name) >= at_least).await,
            format!(
                "{name} never reached {at_least} within {secs} s: {}",
                self.counters()
            ),
        )?;
        Ok(self.counter(name))
    }

    /// Kill the active renderer (K1) and wait for the failover count to grow.
    pub async fn kill_renderer(&self) -> Result<(), String> {
        let before = self.recovery().map_or(0, |r| r.failovers + r.restarts);
        self.ctl(&["kill-renderer"]).await?;
        check(
            self.until(40, |e| {
                e.recovery()
                    .is_some_and(|r| r.failovers + r.restarts > before)
            })
            .await,
            format!(
                "no failover/restart after kill-renderer: {:?}",
                self.recovery()
            ),
        )?;
        // The new program page is registered and the rebuilt instance is on air again.
        check(
            self.until(40, |e| {
                e.recovery()
                    .is_some_and(|r| r.instances.iter().any(|i| i.copy_on_air.is_some()))
            })
            .await,
            format!("no copy on air after the rebuild: {:?}", self.recovery()),
        )
    }

    /// K7: the engine dies without notice; the caller restarts on the same data directory.
    /// Waits for the orphaned children to leave (the renderer's orphan grace is 3 s, PLAN §4.2):
    /// a renderer started while the orphan still holds the CEF cache loses the Chromium
    /// singleton to it and exits — the supervised restart has to clear that window as well.
    pub async fn die(mut self) -> PathBuf {
        let root = self.root.clone();
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
        #[cfg(unix)]
        {
            let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
            while tokio::time::Instant::now() < deadline {
                let orphans = std::process::Command::new("pgrep")
                    .args(["-f", &root.to_string_lossy()])
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false);
                if !orphans {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        // Only the Unix host lane has been exercised. Leave the existing orphan grace clear
        // on Windows rather than invoking a Unix process-discovery command there.
        #[cfg(not(unix))]
        tokio::time::sleep(Duration::from_secs(4)).await;
        root
    }

    /// All lines of the open show's on-air journal in file order (ADR 0122).
    pub fn journal(&self) -> Vec<Value> {
        let shows = self.root.join("shows");
        let mut journals: Vec<PathBuf> = std::fs::read_dir(&shows)
            .map(|d| {
                d.filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.to_string_lossy().ends_with(".onair.jsonl"))
                    .collect()
            })
            .unwrap_or_default();
        journals.sort();
        let text = journals
            .first()
            .map(|p| std::fs::read_to_string(p).unwrap_or_default())
            .unwrap_or_default();
        text.lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .collect()
    }

    /// Recorded cuts in order: `(frontierSeq, state, cutTs)`.
    pub fn journal_checkpoints(&self) -> Vec<(u64, Value, Value)> {
        self.journal()
            .into_iter()
            .filter(|v| v["kind"] == "checkpoint")
            .map(|v| {
                (
                    v["checkpoint"]["frontierSeq"].as_u64().unwrap_or(0),
                    v["checkpoint"]["state"].clone(),
                    v["checkpoint"]["cutTs"].clone(),
                )
            })
            .collect()
    }

    /// Committed `Result` records per seq.
    pub fn journal_results(&self) -> BTreeMap<u64, Vec<Value>> {
        let mut per_seq: BTreeMap<u64, Vec<Value>> = BTreeMap::new();
        for v in self.journal() {
            if v["kind"] == "result"
                && let Some(seq) = v["result"]["seq"].as_u64()
            {
                per_seq.entry(seq).or_default().push(v["result"].clone());
            }
        }
        per_seq
    }

    /// The cold-start restore offer (ADR 0122 §5) answered the way the app's supervisor answers
    /// it after a supervised restart: `accept` restores the show on air from the journal.
    pub async fn restore(&self, accept: bool) -> Result<Value, String> {
        check(
            self.until(20, |e| {
                client::get_text(e.port, "/api/v1/restore", Duration::from_secs(5))
                    .ok()
                    .and_then(|b| serde_json::from_str::<Value>(&b).ok())
                    .is_some_and(|v| !v["offer"].is_null())
            })
            .await,
            "no restore offer after the restart",
        )?;
        let port = self.port;
        let body = tokio::task::spawn_blocking(move || {
            client::post_json(
                port,
                TOKEN,
                "/api/v1/restore",
                &json!({"accept": accept}),
                Duration::from_secs(30),
            )
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("restore: {e}"))?;
        serde_json::from_str(&body).map_err(|e| format!("restore: {body}: {e}"))
    }

    pub async fn last_seq(&self) -> Result<u64, String> {
        self.ctl(&["inspect"]).await?["lastSeq"]
            .as_u64()
            .ok_or_else(|| "inspect: no lastSeq".into())
    }

    pub async fn stop(mut self) -> Result<(), String> {
        let port = self.port;
        let _ = tokio::task::spawn_blocking(move || {
            client::post_shutdown(port, TOKEN, Duration::from_secs(5))
        })
        .await;
        match tokio::time::timeout(Duration::from_secs(35), self.child.wait()).await {
            Ok(Ok(status)) if status.success() => {
                let _ = std::fs::remove_dir_all(&self.root);
                Ok(())
            }
            other => {
                let _ = self.child.kill().await;
                tokio::time::sleep(Duration::from_secs(4)).await;
                Err(format!(
                    "engine did not stop cleanly ({other:?}); evidence at {}",
                    self.root.display()
                ))
            }
        }
    }
}

/// The probe counters a cut's state carries.
pub fn counters_of(state: &Value) -> (u64, u64, u64, u64) {
    let n = |k: &str| state["data"][k].as_f64().unwrap_or(0.0) as u64;
    (
        n("a"),
        n("b"),
        n("c"),
        u64::from(state["probeReject"] == true),
    )
}

/// Every seq in `1..=last` has exactly one committed result.
pub fn one_result_each(results: &BTreeMap<u64, Vec<Value>>, last: u64) -> Result<(), String> {
    for seq in 1..=last {
        let n = results.get(&seq).map_or(0, Vec::len);
        check(n == 1, format!("seq {seq} has {n} committed results"))?;
    }
    Ok(())
}
