//! S7a's functional cases (PLAN §2.13.6): kill → rebuild → wait → second kill, with the standby
//! indicator read before every kill, and the recovery-probe declaration cases with their
//! negative control. No timing is asserted; probe state and clock are read from pixels.
//!
//! [`ci`] (CI on every lane, through `cargo xtask conformance`; also `s7a --cases`):
//! - K2 and K2g injection (unix): one warm promotion each, the picture restored; K2g with the
//!   oracle's rAF advancing and on a static scene (rAF stopped). A K2g run with no record
//!   whose paints kept reaching the ring after the GPU process was stopped reports `pending
//!   (ADR 0077)` (the stall never reached the paint path, macos-x64 CI), never ok;
//! - probe declarations: `probe-static` declared → *Exact* after the rebuild and the live state
//!   after the second kill; `probe-timed` undeclared → *Ready, inexact*, the record flags its
//!   `self` timer and the clock is behind by ≈ the replay age; `probe-timed` with a false
//!   `time: none` sidecar (the negative control) → the engine claims *Exact* and the clock is
//!   behind: the case passes only when the harness sees that shortfall under an Exact claim;
//! - Basketball case 3 (data-fed scorebug: *Exact* throughout, both kills unflagged), case 5
//!   (ticker with 4 items: *Ready, inexact* for `dwell`), case 6 (expired timed message: never
//!   *Exact* after the rebuild, names the `message` timer, never the clock) and its control 7.
//!
//! [`receiver`] adds the receiver checks (`addPoints` ×257, `startClock`) and cases 1 and 2
//! against reference crops of the score and clock regions. Cases 6 and 7 each run two
//! second-kill variants (ADR 0070, the loop guard wins): `-immediate`, ≤ 100 ms after the
//! replacement is ready and inside the 10 s loop guard, asserts the cold path; `-after-guard`,
//! ≥ 10 s after the first promotion, asserts warm and carries case 8, a late host-bus page
//! joining after the replacement's ready, which must carry the same flags. What a second
//! *rendering* page would show is TODO(M3) (web outputs; STATUS.md, ADR 0070): M1 has no
//! capture for it.

use super::{Channel, Kind, PROBE_DATA, PROBE_LAYER, Paths, now_ns};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub mod receiver;

const SPACING: Duration = Duration::from_millis(11_000);
const SB: &str = "10";
const TICKER: &str = "20";

pub struct Case {
    pub name: &'static str,
    pub failures: Vec<String>,
    pub info: Value,
}

impl Case {
    fn json(&self) -> Value {
        json!({"name": self.name, "failures": self.failures, "info": self.info})
    }

    /// Why the case was not exercised on this lane (`pending (D-019): …`), if it was not.
    pub fn pending(&self) -> Option<&str> {
        self.info["pending"].as_str()
    }
}

/// D-025 (1): the K2g cases on CI linux (ADR 0069).
pub const LINUX_K2G_PENDING: &str = "pending (D-019): CEF software OSR answers the paint probe \
                                     from its cached frame (STATUS.md)";

/// A case not exercised here: neither ok nor FAIL; the summary and report.json list it.
fn pending(name: &'static str, why: &str) -> Case {
    Case {
        name,
        failures: vec![],
        info: json!({ "pending": why }),
    }
}

/// ADR 0077: fresh paints the output must still see from 1 s after the GPU process was
/// stopped before a K2g case with no K2g record counts as "the stall never reached the paint
/// path" (macos-x64 CI: EGL fails and Chromium composites without that process). A bitten
/// stall freezes `paintSeq` (0 new paints); ~8 paints/s even on a starved runner.
pub const K2G_UNBITTEN_PAINTS: u64 = 10;

/// `Some(pending reason)` when a K2g case's GPU stall provably did not stop paints: no K2g
/// record and paints kept reaching the ring. A stall that bites and goes undetected stays a FAIL.
fn k2g_not_exercised(run: &Value) -> Option<String> {
    let after = run["paintsAfterStop"].as_u64()?;
    (run["path"].is_null() && after >= K2G_UNBITTEN_PAINTS).then(|| {
        format!(
            "pending (ADR 0077): the GPU-process stall did not stop paints on this runner \
             ({after} fresh paints after the stop; GPU process not in the paint path, STATUS.md)"
        )
    })
}

fn wait<T>(within: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let t0 = Instant::now();
    loop {
        if let Some(x) = f() {
            return Some(x);
        }
        if t0.elapsed() > within {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn records(v: &Value) -> usize {
    v["records"].as_array().map_or(0, Vec::len)
}

fn indicator(v: &Value) -> String {
    v["standbyIndicator"].as_str().unwrap_or("").to_owned()
}

fn exact(v: &Value) -> bool {
    v["standbyEligibility"] == "exact"
}

fn flags(rec: &Value) -> Vec<String> {
    rec["flags"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The engine's loop guard (PLAN §2.13.1): a promoted renderer failing the same way within
/// 10 s of its promotion goes cold. A second kill waits this long after the previous one, so
/// it tests the flagged warm path, not the guard.
const PAST_LOOP_GUARD_NS: u64 = 11_000_000_000;

/// K1 and wait for its record (past the loop guard of any previous recovery).
fn kill(ch: &Channel) -> Result<Value, String> {
    let v = ch.sup();
    let n = records(&v);
    let last = v["records"]
        .as_array()
        .and_then(|a| a.iter().filter_map(|r| r["detectedNs"].as_u64()).max());
    if let Some(t) = last {
        while now_ns() < t + PAST_LOOP_GUARD_NS {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    ch.e.ctl(&["kill-renderer"])?;
    wait(Duration::from_secs(20), || {
        ch.sup()["records"]
            .as_array()
            .and_then(|a| a.get(n))
            .cloned()
    })
    .ok_or_else(|| format!("no record for the kill: {}", ch.e.diagnose()))
}

/// Wait for a ready standby that has caught up (eligible: exact or ready-inexact); the view
/// then and when it was seen ready. After a recovery the standby must be the *replacement*:
/// newer than every promoted or restored copy, with the last record settled. Right after a
/// promotion the view can still show the promoted copy as the ready standby, and a kill then
/// lands 0.6 s after the promotion, on the loop guard (case 6 on the Mac Studio).
fn ready(ch: &Channel, within: Duration) -> Result<(Value, u64), String> {
    wait(within, || {
        let v = ch.sup();
        let recs = v["records"].as_array().cloned().unwrap_or_default();
        let settled = recs.last().is_none_or(|r| r["newInc"].is_u64());
        let newest = recs.iter().filter_map(|r| r["newInc"].as_u64()).max();
        let sb = v["standbyInc"].as_u64();
        let replacement =
            sb.is_some_and(|s| newest.is_none_or(|n| s > n)) && sb != v["activeInc"].as_u64();
        // Eligible counts an action still inside the apply grace as in flight; a kill expects
        // a warm promotion, so wait until the standby has applied every dispatched action
        // (a loaded Windows runner's standby was one behind past the grace: K1 went cold).
        let caught_up = sb.is_some_and(|s| {
            v["pages"].as_array().is_some_and(|ps| {
                ps.iter().any(|p| {
                    p["inc"].as_u64() == Some(s)
                        && p["role"] == "program"
                        && p["syncedSeq"]
                            .as_u64()
                            .unwrap_or(0)
                            .max(p["lastAppliedSeq"].as_u64().unwrap_or(0))
                            >= v["lastSeq"].as_u64().unwrap_or(0)
                })
            })
        });
        (v["standbyReady"] == true
            && v["standbyEligibility"] != "not-ready"
            && settled
            && replacement
            && caught_up)
            .then(|| (v, now_ns()))
    })
    .ok_or_else(|| {
        let v = ch.sup();
        let pick = |k: &str| v[k].clone();
        format!(
            "standby not ready within {within:?}: view standby {} (ready {}, eligibility {}, \
             indicator {}), active {}, pages {}: {}",
            pick("standbyInc"),
            pick("standbyReady"),
            pick("standbyEligibility"),
            pick("standbyIndicator"),
            pick("activeInc"),
            pick("pages"),
            ch.e.diagnose()
        )
    })
}

/// `probe-timed`'s clock (deciseconds since its `load`) and the slot time it was shown at.
fn probe_clock(ch: &mut Channel) -> Option<(u32, u64)> {
    ch.until_slot(now_ns(), Duration::from_secs(2));
    let e = ch.epoch()?;
    let f = ch.frames.last()?;
    Some((f.b?, e.t(f.k)))
}

/// A copy of `probe-timed` packaged with a false `time: none` sidecar (the negative control).
fn false_sidecar(p: &Paths) -> Result<PathBuf, String> {
    let src = p.fixtures.join("recovery-probe/probe-timed");
    let dst = p.work.join("probe-timed-false-sidecar");
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(&src).map_err(|e| e.to_string())? {
        let e = e.map_err(|e| e.to_string())?;
        if e.file_name() != "noplayout.recovery.json" {
            std::fs::copy(e.path(), dst.join(e.file_name())).map_err(|e| e.to_string())?;
        }
    }
    std::fs::write(
        dst.join("noplayout.recovery.json"),
        r#"{"version":1,"graphics":{"noplayout-probe-timed":{"time":"none"}}}"#,
    )
    .map_err(|e| e.to_string())?;
    Ok(dst)
}

#[derive(Clone, Copy, PartialEq)]
enum Probe {
    /// `probe-static`, declared `time: none`: exact.
    Static,
    /// `probe-timed`, undeclared: ready, inexact, flagged.
    Timed,
    /// `probe-timed` with a false `time: none` sidecar: claimed exact, the clock is behind.
    FalseDeclaration,
}

fn probe_case(p: &Paths, port: u16, name: &'static str, which: Probe) -> Case {
    let mut f = Vec::new();
    let mut info = json!({});
    let r = (|| -> Result<(), String> {
        let graphic = match which {
            Probe::Static => p.fixtures.join("recovery-probe/probe-static"),
            Probe::Timed => p.fixtures.join("recovery-probe/probe-timed"),
            Probe::FalseDeclaration => false_sidecar(p)?,
        };
        let timed = which != Probe::Static;
        let mut ch = Channel::start(p, name, port, true, vec![])?;
        // The first standby is up before the load, so it is fed live (exact).
        ready(&ch, Duration::from_secs(30))?;
        let t_load = now_ns();
        ch.put(&graphic, PROBE_LAYER, Some(PROBE_DATA))?;
        for _ in 0..super::BUMPS {
            ch.ctl_ok(&["custom", PROBE_LAYER, "bump"])?;
        }
        std::thread::sleep(Duration::from_secs(2));
        let v = ch.sup();
        if !exact(&v) {
            f.push(format!(
                "before the first kill the standby must be exact (fed live), got {:?}",
                indicator(&v)
            ));
        }
        let r1 = kill(&ch)?;
        if r1["path"] != "warm" || !flags(&r1).is_empty() {
            f.push(format!(
                "first kill: expected an unflagged warm promotion, got {r1}"
            ));
        }
        std::thread::sleep(Duration::from_secs(1));
        if timed && let Some((d, at)) = probe_clock(&mut ch) {
            let want = at.saturating_sub(t_load) as f64 / 1e8;
            info["firstKillClockErrorS"] = json!((f64::from(d) - want) / 10.0);
            if (f64::from(d) - want).abs() > 10.0 {
                f.push(format!(
                    "first kill: the promoted copy was fed live, its clock must be exact: shows {d} ds, expected ≈ {want:.0}"
                ));
            }
        }
        let (v, t_rebuild) = ready(&ch, Duration::from_secs(30))?;
        info["indicatorAfterRebuild"] = json!(indicator(&v));
        let claim_exact = which != Probe::Timed;
        if exact(&v) != claim_exact {
            f.push(format!(
                "after the rebuild the standby must {} exact, got {:?}",
                if claim_exact { "claim" } else { "not claim" },
                indicator(&v)
            ));
        }
        std::thread::sleep(SPACING);
        let r2 = kill(&ch)?;
        if r2["path"] != "warm" {
            f.push(format!("second kill: expected a warm promotion, got {r2}"));
        }
        info["secondKillFlags"] = json!(flags(&r2));
        std::thread::sleep(Duration::from_secs(2));
        if timed {
            let Some((d, at)) = probe_clock(&mut ch) else {
                return Err("second kill: the probe clock patch is unreadable".into());
            };
            let behind = at.saturating_sub(t_load) as f64 / 1e9 - f64::from(d) / 10.0;
            let replay_age = t_rebuild.saturating_sub(t_load) as f64 / 1e9;
            info["secondKillBehindS"] = json!(behind);
            info["replayAgeS"] = json!(replay_age);
            // Behind by ≈ the replay age (rebuild − load; the rebuild is seen by polling and
            // the replacement loads before it is Synced, so allow 2 s).
            let shortfall = behind >= 1.0 && (behind - replay_age).abs() <= 2.0;
            match which {
                Probe::Timed => {
                    if !shortfall {
                        f.push(format!(
                            "second kill: the clock must be behind by ≈ the replay age {replay_age:.1} s, is {behind:.1} s"
                        ));
                    }
                    if flags(&r2).is_empty() {
                        f.push(format!(
                            "second kill: the record must flag the self timer: {r2}"
                        ));
                    }
                }
                Probe::FalseDeclaration => {
                    // The negative control: an Exact claim with a visible shortfall must be
                    // caught. If the harness saw no shortfall it could not catch a false one.
                    info["falseDeclarationDetected"] = json!(shortfall && claim_exact);
                    if !shortfall {
                        f.push(format!(
                            "negative control: a false time: none must show as a shortfall under an Exact claim; behind {behind:.1} s, replay age {replay_age:.1} s"
                        ));
                    }
                }
                Probe::Static => {}
            }
        } else {
            ch.until_slot(now_ns(), Duration::from_secs(2));
            let want = super::expected();
            let tail = &ch.frames[ch.frames.len().saturating_sub(30)..];
            if tail.is_empty() || tail.iter().any(|x| x.probe != Some(want)) {
                f.push(format!(
                    "second kill: the output must show the live state {want:?}, got {:?}",
                    tail.last().map(|x| x.probe)
                ));
            }
            if !flags(&r2).is_empty() {
                f.push(format!("second kill: an exact copy carries no flag: {r2}"));
            }
        }
        if !f.is_empty() {
            f.push(ch.e.diagnose());
        }
        ch.stop()
    })();
    if let Err(e) = r {
        f.push(e);
    }
    Case {
        name,
        failures: f,
        info,
    }
}

/// One injection of `kind` through the timing machinery, asserted functionally only.
fn injected(p: &Paths, kind: Kind, port: u16, name: &'static str) -> Case {
    // Its own engine dir: the kind's series dir would lose its engine log to this run.
    let s = super::series_in(
        p,
        &format!("case-{}", kind.label()),
        kind,
        1,
        port,
        false,
        kind == Kind::KillMidIntro,
    );
    let run = &s["runs"][0];
    if let Some(why) = k2g_not_exercised(run) {
        let mut c = pending(name, &why);
        c.info["run"] = run.clone();
        return c;
    }
    let mut f = Vec::new();
    if let Some(e) = s["setupError"].as_str() {
        f.push(e.to_owned());
    }
    if let Some(e) = run["error"].as_str() {
        f.push(e.to_owned());
    }
    if run["path"] != "warm" {
        f.push(format!("expected a warm promotion, got {run}"));
    }
    if kind != Kind::K2gStatic && !run["outageMs"].is_f64() {
        f.push(format!("the picture was not restored: {run}"));
    }
    let mut info = run.clone();
    if kind == Kind::KillMidIntro && run["record"] == "K2g" {
        info["acceptedRecord"] = json!(
            "K2g: the 250 ms paint probe beat the render-process-terminated event (starved runner); judged as K2 on the warm path"
        );
    }
    Case {
        name,
        failures: f,
        info,
    }
}

/// A data-fed scorebug on a fresh channel with a ready standby (cases 3, 6, 7).
fn scorebug(p: &Paths, name: &str, port: u16) -> Result<Channel, String> {
    let ch = Channel::start(p, name, port, true, vec![])?;
    ready(&ch, Duration::from_secs(30))?;
    let sb = p.fixtures.join("basketball-ograf-package/bball-scorebug");
    ch.put(
        &sb,
        SB,
        Some(r#"{"clockRunning":false,"gameClock":"8:00"}"#),
    )?;
    Ok(ch)
}

/// Case 3: data-fed scorebug, no timed message: both kills exact, *Exact* throughout.
fn case3(p: &Paths, port: u16) -> Case {
    let name = "recovery/basketball-case3-data-fed-clock";
    let mut f = Vec::new();
    let mut info = json!({});
    let r = (|| -> Result<(), String> {
        let ch = scorebug(p, name, port)?;
        // The OES simulator's role (D-013): the clock is pushed, never run by the page.
        for c in ["7:59", "7:58"] {
            ch.ctl_ok(&["update", SB, &format!(r#"{{"gameClock":"{c}"}}"#)])?;
        }
        let (v, _) = ready(&ch, Duration::from_secs(30))?;
        if !exact(&v) {
            f.push(format!("before the first kill: {:?}", indicator(&v)));
        }
        let r1 = kill(&ch)?;
        ch.ctl_ok(&["update", SB, r#"{"gameClock":"7:57"}"#])?;
        let (v, _) = ready(&ch, Duration::from_secs(30))?;
        info["indicatorAfterRebuild"] = json!(indicator(&v));
        if !exact(&v) {
            f.push(format!(
                "after the rebuild: {:?} (must be exact)",
                indicator(&v)
            ));
        }
        std::thread::sleep(SPACING);
        let v = ch.sup();
        if !exact(&v) {
            f.push(format!("before the second kill: {:?}", indicator(&v)));
        }
        let r2 = kill(&ch)?;
        for (i, r) in [r1, r2].iter().enumerate() {
            if r["path"] != "warm" || !flags(r).is_empty() {
                f.push(format!(
                    "kill {}: expected an unflagged warm promotion, got {r}",
                    i + 1
                ));
            }
        }
        if !f.is_empty() {
            f.push(ch.e.diagnose());
        }
        ch.stop()
    })();
    if let Err(e) = r {
        f.push(e);
    }
    Case {
        name,
        failures: f,
        info,
    }
}

/// Case 5: the ticker with 4 items: after the rebuild, *Ready, inexact* for `dwell`.
fn case5(p: &Paths, port: u16) -> Case {
    let name = "recovery/basketball-case5-ticker-dwell";
    let mut f = Vec::new();
    let mut info = json!({});
    let r = (|| -> Result<(), String> {
        let ch = Channel::start(p, name, port, true, vec![])?;
        ready(&ch, Duration::from_secs(30))?;
        let items: Vec<Value> = (1..=4)
            .map(|i| json!({"team1": format!("A{i}"), "score1": "1", "team2": format!("B{i}"), "score2": "2"}))
            .collect();
        let data = json!({"items": items, "dwellSeconds": 3}).to_string();
        ch.put(
            &p.fixtures.join("basketball-ograf-package/bball-ticker"),
            TICKER,
            Some(&data),
        )?;
        std::thread::sleep(Duration::from_secs(2));
        let r1 = kill(&ch)?;
        if r1["path"] != "warm" || !flags(&r1).is_empty() {
            f.push(format!(
                "first kill: expected an unflagged warm promotion, got {r1}"
            ));
        }
        let (v, _) = ready(&ch, Duration::from_secs(30))?;
        let ind = indicator(&v);
        info["indicatorAfterRebuild"] = json!(ind);
        if v["standbyEligibility"] != "ready-inexact" || !ind.contains("dwell") {
            f.push(format!("after the rebuild the indicator must read ready, inexact for the dwell timer, got {ind:?}"));
        }
        std::thread::sleep(SPACING);
        let r2 = kill(&ch)?;
        info["secondKillFlags"] = json!(flags(&r2));
        if !flags(&r2).iter().any(|x| x.contains("dwell")) {
            f.push(format!("second kill: the record must flag dwell: {r2}"));
        }
        if !f.is_empty() {
            f.push(ch.e.diagnose());
        }
        ch.stop()
    })();
    if let Err(e) = r {
        f.push(e);
    }
    Case {
        name,
        failures: f,
        info,
    }
}

/// Case 8 (PLAN §2.13.6): a page joins right after the replacement's `Synced`, as a host-bus
/// `preview` page opened by the harness. What the engine records for it is what the page
/// carries: the timer ids flagged on each of its copies. M1 has no second rendering page with
/// a capture, so what such a page would show is checked with the M3 web outputs (TODO(M3),
/// STATUS.md, ADR 0070). Also returns how long after `ready_at` (the harness first seeing the
/// standby ready) it registered.
fn late_join(ch: &Channel, ready_at: u64) -> Result<(Vec<String>, f64), String> {
    use tungstenite::Message;
    let url = format!("ws://127.0.0.1:{}/ws/host/1", ch.e.port());
    let (mut ws, _) = tungstenite::connect(url.as_str()).map_err(|e| format!("late join: {e}"))?;
    if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_ref() {
        s.set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(|e| e.to_string())?;
    }
    let reg =
        json!({"type": "Register", "channel": "1", "role": "preview", "hostVersion": "0.0.1"});
    ws.send(Message::Text(reg.to_string().into()))
        .map_err(|e| format!("late join: {e}"))?;
    let after_ms = now_ns().saturating_sub(ready_at) as f64 / 1e6;
    loop {
        match ws.read() {
            Ok(Message::Text(t)) if t.contains("\"Snapshot\"") => break,
            Ok(_) => {}
            Err(e) => return Err(format!("late join: no snapshot: {e}")),
        }
    }
    // The supervisor's view is published periodically: wait for it to show the page.
    let previews = |v: &Value| -> Option<Vec<Value>> {
        let p: Vec<Value> = v["pages"]
            .as_array()?
            .iter()
            .filter(|p| p["role"] == "preview")
            .cloned()
            .collect();
        (!p.is_empty()).then_some(p)
    };
    let pages = wait(Duration::from_secs(5), || previews(&ch.sup()))
        .ok_or_else(|| format!("late join: the page never showed in the view: {}", ch.sup()))?;
    let timers = pages
        .iter()
        .flat_map(|p| p["recovery"].as_array().into_iter().flatten())
        .flat_map(|c| c["timers"].as_array().into_iter().flatten())
        .filter_map(|t| t["timerId"].as_str().map(str::to_owned))
        .collect();
    let _ = ws.close(None);
    Ok((timers, after_ms))
}

/// Case 6 (`autoHideSeconds: 5`, wait until hidden) or its control 7 (`autoHideSeconds: 0`,
/// then `hideMessage`): K1, the replacement, then the second K1 in one of two variants (C8,
/// ADR 0070: the loop guard wins over §2.13.6's "warm" for a kill right after `Synced`):
/// `immediate`, ≤ 100 ms after the harness sees the replacement ready, inside the 10 s loop
/// guard: the cold path; otherwise ≥ 10 s after the first promotion, past the guard: warm,
/// after a late-joining page (case 8). Flags either way: case 6 the timed message, case 7 none,
/// never the clock.
fn message_case(
    p: &Paths,
    port: u16,
    auto_hide: bool,
    immediate: bool,
    name: &'static str,
) -> Case {
    let mut f = Vec::new();
    let mut info = json!({});
    let r = (|| -> Result<(), String> {
        let ch = scorebug(p, name, port)?;
        let secs = if auto_hide { 5 } else { 0 };
        ch.ctl_ok(&[
            "custom",
            SB,
            "showMessage",
            &format!(r#"{{"text":"TIMEOUT","autoHideSeconds":{secs}}}"#),
        ])?;
        if auto_hide {
            std::thread::sleep(Duration::from_secs(6));
        } else {
            ch.ctl_ok(&["custom", SB, "hideMessage"])?;
        }
        ch.ctl_ok(&["update", SB, r#"{"gameClock":"7:59"}"#])?;
        // The standby loads the scorebug and its actions too; under load it can still be
        // catching up here (seen at load 27 on the Mac Studio), and a kill then goes cold.
        let (v0, _) = ready(&ch, Duration::from_secs(30))?;
        let r1 = kill(&ch)?;
        if r1["path"] != "warm" || !flags(&r1).is_empty() {
            f.push(format!("first kill: expected an unflagged warm promotion (the promoted copy is live), got {r1}"));
            f.push(format!(
                "view just before the kill: eligibility {}, last seq {}, pages {}, bus {}",
                v0["standbyEligibility"], v0["lastSeq"], v0["pages"], v0["bus"]
            ));
        }
        let (v, ready_at) = ready(&ch, Duration::from_secs(30))?;
        let ind = indicator(&v);
        info["indicatorAfterRebuild"] = json!(ind);
        let promoted_ns = r1["detectedNs"].as_u64().unwrap_or(0);
        let n = records(&v);
        let r2 = if immediate {
            ch.e.ctl(&["kill-renderer"])?;
            let after_ms = now_ns().saturating_sub(ready_at) as f64 / 1e6;
            let since_promotion_s = ready_at.saturating_sub(promoted_ns) as f64 / 1e9;
            info["secondKillAfterReadyMs"] = json!(after_ms);
            info["secondKillAfterPromotionS"] = json!(since_promotion_s);
            if after_ms > 100.0 {
                f.push(format!(
                    "immediate: the second kill came {after_ms:.0} ms after the replacement was ready (≤ 100 ms)"
                ));
            }
            if since_promotion_s >= 10.0 {
                f.push(format!(
                    "immediate: the replacement was ready {since_promotion_s:.1} s after the promotion, past the 10 s loop guard"
                ));
            }
            wait(Duration::from_secs(20), || {
                ch.sup()["records"]
                    .as_array()
                    .and_then(|a| a.get(n))
                    .cloned()
            })
            .ok_or("no record for the second kill")?
        } else {
            // Case 8: a page joining now carries the replacement's flags (case 6: the
            // message, never the clock; case 7: none).
            match late_join(&ch, ready_at) {
                Ok((timers, after_ms)) => {
                    info["lateJoin"] = json!({"afterReadyMs": after_ms, "flaggedTimers": timers});
                    let has = |id: &str| timers.iter().any(|t| t == id);
                    if has("clock") {
                        f.push(format!("case 8: the late page flags the clock: {timers:?}"));
                    }
                    if auto_hide && !has("message") {
                        f.push(format!(
                            "case 8: the late page must carry the message flag: {timers:?}"
                        ));
                    }
                    if !auto_hide && !timers.is_empty() {
                        f.push(format!(
                            "case 8: the late page carries no flag, got {timers:?}"
                        ));
                    }
                }
                Err(e) => f.push(e),
            }
            // `kill` waits past the loop guard (≥ 10 s after the promotion).
            let r2 = kill(&ch)?;
            info["secondKillAfterPromotionS"] = json!(
                r2["detectedNs"]
                    .as_u64()
                    .unwrap_or(0)
                    .saturating_sub(promoted_ns) as f64
                    / 1e9
            );
            r2
        };
        info["secondKill"] = r2.clone();
        let want_path = if immediate { "cold" } else { "warm" };
        if r2["path"] != want_path {
            f.push(format!(
                "second kill: expected the {want_path} path ({}), got {r2}",
                if immediate {
                    "loop guard"
                } else {
                    "past the loop guard"
                }
            ));
        }
        let fl = flags(&r2);
        info["secondKillFlags"] = json!(fl);
        if fl.iter().any(|x| x.contains("clock")) || ind.contains("clock") {
            f.push(format!(
                "the clock must never be flagged (data-fed): {ind:?} / {fl:?}"
            ));
        }
        if auto_hide {
            if exact(&v) || !ind.contains("timed message") {
                f.push(format!("case 6: after the rebuild the indicator must name the timed message and never claim exact, got {ind:?}"));
            }
            if !fl.iter().any(|x| x.contains("timed message")) {
                f.push(format!(
                    "case 6: the second kill must flag the timed message: {fl:?}"
                ));
            }
        } else {
            if !exact(&v) {
                f.push(format!(
                    "case 7: after the rebuild the indicator must read exact, got {ind:?}"
                ));
            }
            if !fl.is_empty() {
                f.push(format!(
                    "case 7: the second kill carries no flag, got {fl:?}"
                ));
            }
        }
        if !f.is_empty() {
            f.push(ch.e.diagnose());
        }
        ch.stop()
    })();
    if let Err(e) = r {
        f.push(e);
    }
    Case {
        name,
        failures: f,
        info,
    }
}

/// The functional cases (CI on every lane; required on linux; informational on windows and
/// both macOS lanes, where the M2-mini S7a run is the macOS gate, D-027; PLAN §8.1).
pub fn ci(p: &Paths, port: u16, want: &dyn Fn(&str) -> bool) -> Vec<Case> {
    type Run<'a> = Box<dyn Fn(u16) -> Case + 'a>;
    let mut all: Vec<(&'static str, Run)> = Vec::new();
    if cfg!(unix) {
        all.push((
            "recovery/k2-render-process-kill",
            Box::new(move |port| injected(p, Kind::K2, port, "recovery/k2-render-process-kill")),
        ));
        // ADR 0079: a kill 800 ms into the matchup's ≈ 1.4 s intro is still a warm promotion,
        // the interrupted play commits 200 / step 0 from the promoted page, the picture is live.
        // kill-mid-intro-k2 also accepts a K2g record (review S2 of PR #9): on a starved runner
        // the 250 ms paint probe can beat the render-process-terminated event; the S7a series
        // stays strict.
        // k3a-mid-intro: the active alone stalled 800 ms into a 4 s intro (`long-intro`); D-030's
        // watch ends K3a with the standby beating and still mid-intro, promoted warm, nothing
        // quarantined. Its detection is ~1.5 s of silence by design (S7a line 2,000 ms; cases
        // assert no timing).
        for (n, k) in [
            ("recovery/kill-mid-intro-k2", Kind::KillMidIntro),
            ("recovery/kill-mid-intro-k1", Kind::KillMidIntroK1),
            ("recovery/k3a-mid-intro", Kind::K3aMidIntro),
        ] {
            all.push((n, Box::new(move |port| injected(p, k, port, n))));
        }
        for (n, k) in [
            ("recovery/k2g-gpu-stall-raf-advancing", Kind::K2g),
            ("recovery/k2g-gpu-stall-raf-stopped", Kind::K2gStatic),
        ] {
            // D-025 (1), ADR 0069: CI linux renders through CEF's software OSR, whose paint
            // probe is answered from the cached frame without the GPU process, so a GPU stall
            // cannot show. Reported pending, never counted as passed or failed.
            if cfg!(target_os = "linux") {
                all.push((n, Box::new(move |_| pending(n, LINUX_K2G_PENDING))));
            } else {
                all.push((n, Box::new(move |port| injected(p, k, port, n))));
            }
        }
    }
    for (n, w) in [
        ("recovery/probe-static-declared-exact", Probe::Static),
        ("recovery/probe-timed-undeclared-inexact", Probe::Timed),
        (
            "recovery/probe-timed-false-declaration-caught",
            Probe::FalseDeclaration,
        ),
    ] {
        all.push((n, Box::new(move |port| probe_case(p, port, n, w))));
    }
    all.push((
        "recovery/basketball-case3-data-fed-clock",
        Box::new(|port| case3(p, port)),
    ));
    all.push((
        "recovery/basketball-case5-ticker-dwell",
        Box::new(|port| case5(p, port)),
    ));
    // C8, ADR 0070: each with the second kill inside the loop guard (cold) and past it (warm).
    for (n, hide, immediate) in [
        (
            "recovery/basketball-case6-expired-message-immediate",
            true,
            true,
        ),
        (
            "recovery/basketball-case6-expired-message-after-guard",
            true,
            false,
        ),
        (
            "recovery/basketball-case7-message-control-immediate",
            false,
            true,
        ),
        (
            "recovery/basketball-case7-message-control-after-guard",
            false,
            false,
        ),
    ] {
        all.push((
            n,
            Box::new(move |port| message_case(p, port, hide, immediate, n)),
        ));
    }
    for (n, standby) in [
        ("recovery/basketball-addpoints-257-warm", true),
        ("recovery/basketball-addpoints-257-cold", false),
    ] {
        all.push((
            n,
            Box::new(move |port| receiver::add_points(p, port, standby, n)),
        ));
    }
    for (n, standby) in [
        ("recovery/basketball-startclock-warm", true),
        ("recovery/basketball-startclock-cold", false),
    ] {
        all.push((
            n,
            Box::new(move |port| receiver::start_clock(p, port, standby, n)),
        ));
    }
    for (n, out_and_back) in [
        ("recovery/basketball-case1-self-run-clock", false),
        ("recovery/basketball-case2-clock-out-and-back", true),
    ] {
        all.push((
            n,
            Box::new(move |port| receiver::n1_clock(p, port, out_and_back, n)),
        ));
    }
    all.into_iter()
        .enumerate()
        .filter(|(_, (n, _))| want(n))
        .map(|(i, (_, run))| {
            // ADR 0180: the case's own wall-clock window (UTC ms); the harness's report row
            // takes it, so CI can read this case's renderer stats out of the engine logs.
            let t0 = noplayout_core::outputs::utc_ms();
            let mut c = run(port + i as u16);
            if let Some(info) = c.info.as_object_mut() {
                info.insert(
                    "windowUtcMs".into(),
                    json!([t0, noplayout_core::outputs::utc_ms()]),
                );
            }
            c
        })
        .collect()
}

/// Everything `s7a --cases` runs.
pub fn all(p: &Paths, port: u16) -> Vec<Value> {
    ci(p, port, &|_| true).iter().map(Case::json).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_false_sidecar_names_the_probe_graphic() {
        let m: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../fixtures/recovery-probe/probe-timed/probe-timed.ograf.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(m["id"], "noplayout-probe-timed");
    }

    #[test]
    fn a_pending_case_is_neither_ok_nor_failed_and_says_why() {
        let c = super::pending(
            "recovery/k2g-gpu-stall-raf-stopped",
            super::LINUX_K2G_PENDING,
        );
        assert!(c.failures.is_empty());
        assert!(
            c.pending()
                .is_some_and(|w| w.starts_with("pending (D-019): "))
        );
        let ran = super::Case {
            name: "x",
            failures: vec![],
            info: serde_json::json!({}),
        };
        assert_eq!(ran.pending(), None);
    }

    #[test]
    fn a_k2g_stall_that_never_stopped_paints_is_pending_one_that_bit_still_fails() {
        use serde_json::json;
        // macos-x64 CI shape: no record, the output saw 170 fresh paints after the stop.
        let unbitten = json!({"path": null, "error": "no K2g record within 20 s",
                              "paintsAfterStop": 170});
        let why = super::k2g_not_exercised(&unbitten).expect("pending");
        assert!(why.starts_with("pending (ADR 0077): "), "{why}");
        // The stall bit (paints froze) and nothing detected it: a real miss, not pending.
        let missed = json!({"path": null, "error": "no K2g record within 20 s",
                            "paintsAfterStop": 0});
        assert_eq!(super::k2g_not_exercised(&missed), None);
        let few = json!({"path": null, "paintsAfterStop": super::K2G_UNBITTEN_PAINTS - 1});
        assert_eq!(super::k2g_not_exercised(&few), None);
        // Detected: never pending, whatever the paints did.
        let detected = json!({"path": "warm", "paintsAfterStop": null});
        assert_eq!(super::k2g_not_exercised(&detected), None);
    }
}
