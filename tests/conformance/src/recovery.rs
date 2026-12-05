//! M1 task 8, functional half: the supervisor's recovery paths against the real renderer.
//! Timing (S7a's fail lines at paint level) is not asserted here; CI runners are not reference
//! hardware (D-019/D-020).
//!
//! One engine with a warm standby runs the Basketball scorebug: kill the active renderer (K1),
//! hang its page (K3a), then block its CEF UI thread (K4); each must warm-promote a ready
//! standby and keep the graphic loaded with its state; two kills within 10 s trip the loop
//! guard into a cold restore; the graphic still answers `play` afterwards. A second engine
//! without a standby (`NOPLAYOUT_STANDBY=0`) must cold-restore a K1. A poison action (K3b)
//! hangs both replicas: it is quarantined and the channel cold-restores without it. The output
//! process is killed (K6) and, from a `fault-inject` build, stuck in `submit` for 3 s (K5
//! stuck): either way it is recycled while the renderers keep running.
//!
//! K5 against `NdiSink` and the receiver's reconnect time are S7b's (`noplayout-conformance
//! s7b`, `docs/spikes/S7b-recovery-at-receiver.md`).

use crate::engine::{Engine, Opts};
use serde_json::Value;
use std::path::Path;
use std::time::{Duration, Instant};

const LAYER: &str = "10";
/// Set by `cargo xtask conformance`: a `noplayout-output` built with `fault-inject`.
pub const ENV_FAULT_OUTPUT: &str = "NOPLAYOUT_CONFORMANCE_FAULT_OUTPUT";

/// Poll the supervisor until `ok` holds (or `within` passes); the last view either way.
fn until(e: &Engine, within: Duration, ok: impl Fn(&Value) -> bool) -> (bool, Value) {
    let t0 = Instant::now();
    loop {
        let v = e.supervisor().unwrap_or(Value::Null);
        if ok(&v) {
            return (true, v);
        }
        if t0.elapsed() > within {
            return (false, v);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn records(v: &Value) -> Vec<(String, String)> {
    v["records"]
        .as_array()
        .map(|r| {
            r.iter()
                .map(|x| {
                    (
                        x["kind"].as_str().unwrap_or("?").to_owned(),
                        x["path"].as_str().unwrap_or("?").to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn loaded(e: &Engine) -> bool {
    e.ctl(&["inspect"]).is_ok_and(|v| {
        v["instances"]
            .as_array()
            .is_some_and(|i| i.iter().any(|i| i["layer"] == 10 && i["phase"] == "loaded"))
    })
}

fn ready(v: &Value) -> bool {
    v["standbyReady"] == true
}

pub struct Outcome {
    pub name: &'static str,
    pub failures: Vec<String>,
}

fn start(
    bin: &Path,
    host: &Path,
    work: &Path,
    sub: &str,
    port: u16,
    standby: bool,
    graphic: &Path,
) -> Result<Engine, String> {
    start_with(bin, host, work, sub, port, standby, graphic, vec![])
}

#[allow(clippy::too_many_arguments)]
fn start_with(
    bin: &Path,
    host: &Path,
    work: &Path,
    sub: &str,
    port: u16,
    standby: bool,
    graphic: &Path,
    mut env: Vec<(String, String)>,
) -> Result<Engine, String> {
    env.push((
        "NOPLAYOUT_STANDBY".into(),
        if standby { "1" } else { "0" }.into(),
    ));
    let e = Engine::start(Opts {
        bin,
        host,
        port,
        dir: work.join(sub),
        env,
    })?;
    let m = e.import(graphic)?;
    for args in [vec!["load", LAYER, &m], vec!["play", LAYER]] {
        let v = e.ctl(&args)?;
        if v["result"]["statusCode"] != 200 {
            return Err(format!("{}: {v}", args.join(" ")));
        }
    }
    Ok(e)
}

pub fn warm(bin: &Path, host: &Path, work: &Path, graphic: &Path) -> Outcome {
    let mut f = Vec::new();
    let r = (|| -> Result<(), String> {
        let e = start(bin, host, work, "recovery-warm", 18740, true, graphic)?;
        let check = |f: &mut Vec<String>, what: &str, want: (&str, &str), n: usize| {
            let (ok, v) = until(&e, Duration::from_secs(5), |v| records(v).len() >= n);
            let recs = records(&v);
            if !ok || recs.get(n - 1).map(|(k, p)| (k.as_str(), p.as_str())) != Some(want) {
                f.push(format!("{what}: expected record {want:?}, got {recs:?}"));
            }
            if !loaded(&e) {
                f.push(format!(
                    "{what}: the graphic is no longer loaded after recovery"
                ));
            }
        };
        for (fault, want) in [
            (vec!["kill-renderer"], ("K1", "warm")),
            (vec!["hang", "3000"], ("K3a", "warm")),
            // K4 by UI-thread latency: the process still answers every Ping.
            (vec!["hang-ui", "1500"], ("K4", "warm")),
        ] {
            let (ok, v) = until(&e, Duration::from_secs(20), ready);
            if !ok {
                f.push(format!("standby not ready before {}: {v}", fault[0]));
            }
            let n = records(&v).len() + 1;
            e.ctl(&fault)?;
            check(&mut f, fault[0], want, n);
        }
        // Loop guard: a second kill within 10 s of a promotion is not promoted again.
        let (_, v) = until(&e, Duration::from_secs(20), ready);
        let n = records(&v).len();
        e.ctl(&["kill-renderer"])?;
        until(&e, Duration::from_secs(5), |v| records(v).len() > n);
        e.ctl(&["kill-renderer"])?;
        let (ok, v) = until(&e, Duration::from_secs(15), |v| {
            records(v).get(n + 1).is_some_and(|r| r.1 == "cold")
                && v["activeInc"].is_u64()
                && v["coldRestores"] == 1
        });
        if !ok {
            f.push(format!(
                "loop guard: expected warm then cold, got {:?} ({v})",
                records(&v)
            ));
        }
        std::thread::sleep(Duration::from_millis(1500));
        if !loaded(&e) {
            f.push("loop guard: the graphic is not loaded after the cold restore".into());
        }
        let p = e.ctl(&["play", LAYER])?;
        if p["result"]["statusCode"] != 200 {
            f.push(format!("play after recovery: {p}"));
        }
        if !f.is_empty() {
            f.push(e.diagnose());
        }
        e.stop()
    })();
    if let Err(e) = r {
        f.push(e);
    }
    Outcome {
        name: "recovery/warm-and-loop-guard",
        failures: f,
    }
}

pub fn cold(bin: &Path, host: &Path, work: &Path, graphic: &Path) -> Outcome {
    let mut f = Vec::new();
    let r = (|| -> Result<(), String> {
        let e = start(bin, host, work, "recovery-cold", 18741, false, graphic)?;
        e.ctl(&["kill-renderer"])?;
        let (ok, v) = until(&e, Duration::from_secs(15), |v| {
            records(v).first().is_some_and(|r| r.1 == "cold") && v["records"][0]["newInc"].is_u64()
        });
        if !ok {
            f.push(format!("expected a cold restore, got {v}"));
        }
        std::thread::sleep(Duration::from_millis(1500));
        if !loaded(&e) {
            f.push("the graphic is not loaded after the cold restore".into());
        }
        if !f.is_empty() {
            f.push(e.diagnose());
        }
        e.stop()
    })();
    if let Err(e) = r {
        f.push(e);
    }
    Outcome {
        name: "recovery/cold-no-standby",
        failures: f,
    }
}

/// K3b: `showMessage` hangs the active and the standby; it is quarantined, the channel
/// cold-restores without it, the On-air strip names it, and the graphic answers afterwards.
pub fn poison(bin: &Path, host: &Path, work: &Path, graphic: &Path) -> Outcome {
    let mut f = Vec::new();
    let r = (|| -> Result<(), String> {
        let e = start(bin, host, work, "recovery-poison", 18742, true, graphic)?;
        let (ok, v) = until(&e, Duration::from_secs(20), ready);
        if !ok {
            f.push(format!("standby not ready before the poison action: {v}"));
        }
        let c = e.ctl(&["custom", LAYER, "count"])?;
        if c["result"]["statusCode"] != 200 {
            f.push(format!("custom count: {c}"));
        }
        let hung = e.ctl_in_background(&["custom", LAYER, "showMessage"]);
        let (ok, v) = until(&e, Duration::from_secs(15), |v| {
            poison_sequence(v).is_ok_and(|i| v["records"][i]["newInc"].is_u64())
        });
        let k3b = match poison_sequence(&v) {
            Ok(i) if ok => i,
            Ok(i) => {
                f.push(format!("the K3b cold restore did not finish: {v}"));
                i
            }
            Err(why) => {
                f.push(format!("{why} ({v})"));
                0
            }
        };
        let q = &v["quarantined"][0];
        if q["action"] != "showMessage" || q["layer"] != 10 {
            f.push(format!(
                "quarantine: expected showMessage on layer 10, got {q}"
            ));
        }
        let msg = "‘showMessage’ froze this graphic and was skipped";
        if !v["records"][k3b]["flags"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == msg))
        {
            f.push(format!("K3b record does not carry \"{msg}\": {v}"));
        }
        let _ = hung.join();
        std::thread::sleep(Duration::from_millis(1500));
        if !loaded(&e) {
            f.push("the graphic is not loaded after the K3b cold restore".into());
        }
        let c = e.ctl(&["custom", LAYER, "count"])?;
        if c["result"]["statusCode"] != 200 {
            f.push(format!("custom count after K3b: {c}"));
        }
        if records(&e.supervisor()?).len() != k3b + 1 {
            f.push("the quarantined action was replayed: a record followed the K3b one".into());
        }
        if !f.is_empty() {
            f.push(e.diagnose());
        }
        e.stop()
    })();
    if let Err(e) = r {
        f.push(e);
    }
    Outcome {
        name: "recovery/poison-action",
        failures: f,
    }
}

/// The two valid record lists for a poison action (ADR 0069 §2): `[K3b/cold]`, or a warm
/// promotion first (`K2g` or `K3a`: on Linux the poison action stops paints before beats) and
/// then `K3b/cold` failing the promoted copy, whose live copy of the action froze too. Returns
/// the index of the K3b record.
pub fn poison_sequence(v: &Value) -> Result<usize, String> {
    let r = v["records"].as_array().cloned().unwrap_or_default();
    let is = |x: &Value, kind: &str, path: &str| x["kind"] == kind && x["path"] == path;
    match r.as_slice() {
        [k3b] if is(k3b, "K3b", "cold") => Ok(0),
        [first, k3b]
            if (is(first, "K2g", "warm") || is(first, "K3a", "warm")) && is(k3b, "K3b", "cold") =>
        {
            if first["newInc"].is_u64() && k3b["failedInc"] == first["newInc"] {
                Ok(1)
            } else {
                Err(format!(
                    "K3b failed inc {} after a warm promotion to {}: not the promoted copy",
                    k3b["failedInc"], first["newInc"]
                ))
            }
        }
        _ => Err(format!(
            "expected [K3b/cold] or [K2g|K3a/warm, K3b/cold], got {:?}",
            records(v)
        )),
    }
}

/// One output recycle: record `(kind, "output")`, a new output pid and generation, the same
/// active renderer, the graphic still loaded and answering.
fn recycled(f: &mut Vec<String>, e: &Engine, kind: &str, before: &Value, within: Duration) {
    let (ok, v) = until(e, within, |v| {
        v["records"]
            .as_array()
            .and_then(|r| r.last())
            .is_some_and(|r| r["kind"] == kind && r["path"] == "output" && r["switchedMs"].is_f64())
    });
    if !ok {
        f.push(format!(
            "{kind}: expected an output recycle, got {:?} ({v})",
            records(&v)
        ));
        return;
    }
    if v["outputGeneration"] != before["outputGeneration"].as_u64().unwrap_or(0) + 1
        || v["outputPid"] == before["outputPid"]
        || !v["outputPid"].is_u64()
    {
        f.push(format!(
            "{kind}: no new output process (before {before}, after {v})"
        ));
    }
    if v["activeInc"] != before["activeInc"] {
        f.push(format!(
            "{kind}: an output recycle must not touch the renderers ({} → {})",
            before["activeInc"], v["activeInc"]
        ));
    }
    if !loaded(e) {
        f.push(format!("{kind}: the graphic is no longer loaded"));
    }
    match e.ctl(&["play", LAYER]) {
        Ok(p) if p["result"]["statusCode"] == 200 => {}
        other => f.push(format!("{kind}: play after the recycle: {other:?}")),
    }
}

/// K6 (output killed) and K5 stuck (`submit` blocked 3 s, from a `fault-inject` output build):
/// the engine recycles the output process; the renderers keep running.
pub fn output(bin: &Path, host: &Path, work: &Path, graphic: &Path) -> Outcome {
    let mut f = Vec::new();
    let r = (|| -> Result<(), String> {
        let e = start(bin, host, work, "recovery-k6", 18743, false, graphic)?;
        let before = e.supervisor()?;
        e.ctl(&["kill-output"])?;
        recycled(&mut f, &e, "K6", &before, Duration::from_secs(5));
        if !f.is_empty() {
            f.push(e.diagnose());
        }
        e.stop()?;
        let Some(exe) = std::env::var_os(ENV_FAULT_OUTPUT) else {
            f.push(format!(
                "{ENV_FAULT_OUTPUT} is not set: run through `cargo xtask conformance`"
            ));
            return Ok(());
        };
        let env = vec![
            (
                "NOPLAYOUT_OUTPUT".into(),
                exe.to_string_lossy().into_owned(),
            ),
            (
                "NOPLAYOUT_FAULT_INJECT".into(),
                // Task 6's 3 s stuck-sink case: the KEY sender's submit blocks for 3 s.
                "block-key@120:3000".into(),
            ),
        ];
        let e = start_with(bin, host, work, "recovery-k5", 18744, false, graphic, env)?;
        let before = e.supervisor()?;
        // Slot 120 after the first paint, then 2 s to SenderStuck, then the recycle. A coalesced
        // macOS CI runner reaches slot 120 26–33 s after the first paint (ADR 0071's numbers;
        // push run 46268182150 recycled at 33 s), so the harness waits 60 s. The detector's 2 s
        // is unchanged; this is only how long the harness waits for the injection to fire.
        recycled(&mut f, &e, "K5", &before, Duration::from_secs(60));
        // The respawned process runs without the injection: no second recycle.
        std::thread::sleep(Duration::from_secs(4));
        let n = records(&e.supervisor()?).len();
        if n != 1 {
            f.push(format!("K5: expected one recycle, got {n}"));
        }
        if !f.is_empty() {
            f.push(e.diagnose());
        }
        e.stop()
    })();
    if let Err(e) = r {
        f.push(e);
    }
    Outcome {
        name: "recovery/output-recycle",
        failures: f,
    }
}
