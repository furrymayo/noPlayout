//! S7a receiver checks (PLAN §2.13.6): what the output shows of the Basketball scorebug,
//! read from the slot dump's score and clock regions and compared with reference renders of
//! the same scorebug on a second engine that is never killed (same build, same GPU).
//!
//! - `addPoints` ×257, warm and cold: `homeScore: 10`, play, 257 × `addPoints(home, 1)`, K1 →
//!   the restored picture's home score matches the reference render of 267, on fresh paints
//!   for 2 s (a held last frame also shows 267, so fresh paints are required).
//! - `startClock`, warm and cold: a 1:00 game clock, `startClock`, 20 s, K1. Warm: the clock
//!   region matches a reference render within ±1 displayed unit of 40 s less the time since.
//!   Cold: the restored copy carries the clock flag with `L` ≈ 20 s (its bound, not a silent
//!   1:00).
//! - N1 case 1: a 10:00 self-run clock, K1 at 20 s → exact (the standby is `live`); the
//!   replacement reads *Ready, inexact* with the clock up to ≈ `L` behind; 60 s later K1 again →
//!   the clock is behind by `L` within ±1 displayed unit, never by more, and the record flags it.
//! - N1 case 2: the same, but the scorebug is taken out and put back after the rebuild (its
//!   clock started again, live) → *Exact*; the second K1 → an unflagged warm promotion with
//!   the clock exact.
//!
//! "±1 displayed unit": the scorebug shows M:SS (1 s, rounded up) from a minute and SS.t
//! (0.1 s, rounded down) below. A slot at time T is expected to show the clock's value at T
//! (start − (T − t_start) + shortfall), give or take one unit, plus up to [`LAG_MS`] more
//! remaining: the page ticks every 50 ms and its paint reaches the output slot later.
//!
//! Calibration, every case: the reference crops must tell 10 from 267 and 10:00 from 9:59,
//! or every match would be vacuous. `s7a --calibrate-scorebug` measures the regions from a
//! wide dump if the fixture's layout changes.

use super::{Case, SB, exact, flags, indicator, kill, ready, wait};
use crate::s7a::{Channel, Paths, now_ns};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// The home score and game clock digits, in output pixels: `s7a --calibrate-scorebug`'s
/// bounding boxes on the Mac Studio (score 10 → 267: [1049, 969, 87, 43]; clock 10:00 → 9:37:
/// [1238, 972, 109, 36]) plus 4 px, clear of the running shot clock.
pub const SCORE: [u32; 4] = [1045, 965, 95, 51];
pub const CLOCK: [u32; 4] = [1234, 968, 117, 44];
const I_SCORE: usize = 0;
const I_CLOCK: usize = 1;
/// The scorebar and its surroundings, for `--calibrate-scorebug`.
const WIDE: [u32; 4] = [400, 900, 1120, 160];
/// Displayed-value slack for the page's 50 ms tick and its paint reaching the slot.
const LAG_MS: i64 = 100;
/// A matching region differs from the reference in at most 1 byte in 500 by more than 24.
const BYTE_TOL: u8 = 24;

fn regions() -> Vec<[u32; 4]> {
    vec![SCORE, CLOCK]
}

fn sb_dir(p: &Paths) -> std::path::PathBuf {
    p.fixtures.join("basketball-ograf-package/bball-scorebug")
}

fn same(a: &[u8], b: &[u8]) -> bool {
    !a.is_empty()
        && a.len() == b.len()
        && a.iter()
            .zip(b)
            .filter(|(x, y)| x.abs_diff(**y) > BYTE_TOL)
            .count()
            * 500
            <= a.len()
}

/// What the scorebug shows for `ms` of game clock (`formatGameClock` in its `lib/`).
pub fn game_clock(ms: i64) -> String {
    let ms = ms.max(0);
    if ms >= 60_000 {
        let t = (ms + 999) / 1000;
        format!("{}:{:02}", t / 60, t % 60)
    } else {
        let d = ms / 100;
        format!("{}.{}", d / 10, d % 10)
    }
}

/// The displayed values allowed at a slot whose clock should read `e_ms`, each with a clock
/// value (ms) that renders it.
pub fn clock_window(e_ms: i64) -> Vec<(String, i64)> {
    let unit = if e_ms >= 60_000 { 1000 } else { 100 };
    let mut out: Vec<(String, i64)> = Vec::new();
    let mut ms = e_ms - unit;
    while ms <= e_ms + unit + LAG_MS {
        let s = game_clock(ms);
        if !out.iter().any(|(x, _)| *x == s) {
            // A value that renders exactly `s`: whole seconds for M:SS, tenths below.
            let exact = if ms.max(0) >= 60_000 {
                (ms.max(0) + 999) / 1000 * 1000
            } else {
                ms.max(0) / 100 * 100
            };
            out.push((s, exact));
        }
        ms += 10;
    }
    out
}

/// The regions once a change has settled: 10 identical slots, the first at least 400 ms
/// after `since_ns`.
fn settled(ch: &mut Channel, since_ns: u64) -> Result<Vec<Vec<u8>>, String> {
    let t0 = Instant::now();
    loop {
        ch.pump();
        if let Some(e) = ch.epoch() {
            let r = &ch.tail.regions;
            let n = r.len();
            if n >= 10
                && e.t(r[n - 10].0) >= since_ns + 400_000_000
                && r.iter().skip(n - 10).all(|(_, x)| *x == r[n - 1].1)
            {
                return Ok(r[n - 1].1.clone());
            }
        }
        if t0.elapsed() > Duration::from_secs(15) {
            return Err(format!(
                "reference: no settled picture within 15 s: {}",
                ch.e.diagnose()
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A scorebug on an engine that is never killed: the source of the reference crops. It never
/// runs beside the case's engine (C6, ADR 0070): it renders the crops a case needs before the
/// case ([`Oracle`]), and the clock values a case sampled after it.
struct Reference {
    ch: Channel,
    scores: Vec<(u32, Vec<u8>)>,
    clocks: Vec<(String, Vec<u8>)>,
}

impl Reference {
    fn open(p: &Paths, name: &str, port: u16) -> Result<Reference, String> {
        let ch = Channel::start_with(
            p,
            &format!("{name}-reference"),
            port,
            false,
            vec![],
            regions(),
        )?;
        let data = json!({"homeScore": 0, "clockRunning": false, "gameClock": "10:00", "scoreFlash": false});
        ch.put(&sb_dir(p), SB, Some(&data.to_string()))?;
        Ok(Reference {
            ch,
            scores: vec![],
            clocks: vec![],
        })
    }

    /// The crops must see the digits.
    fn calibrate(&mut self) -> Result<(), String> {
        let r = self;
        let (a, b) = (r.score(10)?, r.score(267)?);
        if same(&a, &b) {
            return Err(format!(
                "calibration: the score crop {SCORE:?} does not tell 10 from 267"
            ));
        }
        let (a, b) = (r.clock(600_000)?, r.clock(599_000)?);
        if same(&a, &b) {
            return Err(format!(
                "calibration: the clock crop {CLOCK:?} does not tell 10:00 from 9:59"
            ));
        }
        Ok(())
    }

    /// The supervisor records of a reference that recovered (it is never killed, so any
    /// recovery is the host's, e.g. K6 on a frozen Windows runner).
    fn recoveries(&self) -> Option<Value> {
        let r = self.ch.sup()["records"].clone();
        r.as_array().is_some_and(|a| !a.is_empty()).then_some(r)
    }

    fn score(&mut self, n: u32) -> Result<Vec<u8>, String> {
        if let Some((_, r)) = self.scores.iter().find(|(x, _)| *x == n) {
            return Ok(r.clone());
        }
        let t = now_ns();
        self.ch
            .ctl_ok(&["update", SB, &json!({"homeScore": n}).to_string()])?;
        let r = settled(&mut self.ch, t)?.swap_remove(I_SCORE);
        self.scores.push((n, r.clone()));
        Ok(r)
    }

    /// The clock region showing `ms` of game clock (`setClock`; the reference never runs it).
    fn clock(&mut self, ms: i64) -> Result<Vec<u8>, String> {
        let s = game_clock(ms);
        if let Some((_, r)) = self.clocks.iter().find(|(x, _)| *x == s) {
            return Ok(r.clone());
        }
        let t = now_ns();
        let payload = json!({"gameClock": ms as f64 / 1000.0}).to_string();
        self.ch.ctl_ok(&["custom", SB, "setClock", &payload])?;
        let r = settled(&mut self.ch, t)?.swap_remove(I_CLOCK);
        self.clocks.push((s, r.clone()));
        Ok(r)
    }

    fn stop(self) -> Result<(), String> {
        self.ch.stop()
    }
}

/// Wait for record `n` to carry its switch (`switchedMs`): the new picture is being fed.
fn switched(ch: &Channel, n: usize) -> Result<(Value, u64), String> {
    wait(Duration::from_secs(30), || {
        let r = ch.sup()["records"].as_array()?.get(n)?.clone();
        (!r["switchedMs"].is_null()).then(|| (r, now_ns()))
    })
    .ok_or_else(|| format!("record {n} never switched: {}", ch.e.diagnose()))
}

/// Region `i` matches `want` on every slot for 2 s, over at least 5 fresh paints, at slots
/// after `after_ns` (PLAN §2.13.1's t1, read from the receiver's pixels).
fn shows(ch: &mut Channel, i: usize, want: &[u8], after_ns: u64) -> Result<f64, String> {
    let t0 = Instant::now();
    let mut seen = 0u64; // last k looked at
    let mut first: Option<u64> = None;
    loop {
        ch.pump();
        let Some(e) = ch.epoch() else {
            if t0.elapsed() > Duration::from_secs(20) {
                return Err(format!("no dump epoch: {}", ch.e.diagnose()));
            }
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let from = seen;
        for (k, r) in ch.tail.regions.iter().filter(|(k, _)| *k > from) {
            seen = *k;
            if e.t(*k) < after_ns {
                continue;
            }
            if r.get(i).is_some_and(|x| same(x, want)) {
                first.get_or_insert(*k);
            } else {
                first = None;
            }
        }
        if let Some(f) = first
            && e.t(seen).saturating_sub(e.t(f)) >= 2_000_000_000
        {
            let mut paints: Vec<u64> = ch
                .frames
                .iter()
                .filter(|x| (f..=seen).contains(&x.k))
                .map(|x| x.paint_seq)
                .collect();
            paints.dedup();
            if paints.len() >= 5 {
                return Ok(e.t(f).saturating_sub(after_ns) as f64 / 1e6);
            }
        }
        if t0.elapsed() > Duration::from_secs(20) {
            return Err(format!(
                "region {i} never matched the reference for 2 s on fresh paints (since {:?})",
                first.map(|f| e.t(f))
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The clock region of the first slot at or after `at_ns`, with that slot's time and its
/// paint's `paintedAt` (0 when the dump has none).
fn clock_at(ch: &mut Channel, at_ns: u64) -> Result<(u64, u64, Vec<u8>), String> {
    if !ch.until_slot(at_ns + 50_000_000, Duration::from_secs(5)) {
        return Err(format!(
            "no slot after the sample time: {}",
            ch.e.diagnose()
        ));
    }
    let e = ch.epoch().ok_or("no dump epoch")?;
    let (k, r) = ch
        .tail
        .regions
        .iter()
        .find(|(k, _)| e.t(*k) >= at_ns)
        .and_then(|(k, r)| Some((*k, r.get(I_CLOCK)?.clone())))
        .ok_or("no clock region at the sample time")?;
    let painted = ch
        .tail
        .painted
        .iter()
        .find(|(pk, _)| *pk == k)
        .map_or(0, |(_, p)| *p);
    Ok((e.t(k), painted, r))
}

/// What a case needs from the reference: the score crop it waits for (rendered before the
/// case), and the clock samples it took (judged after the case, against crops rendered then).
pub(super) struct Oracle {
    score267: Vec<u8>,
    checks: Vec<ClockCheck>,
}

/// Three clock samples of one moment in a case: written to `info[key]`, failures as `label: …`.
struct ClockCheck {
    key: &'static str,
    label: &'static str,
    samples: Vec<ClockSample>,
    /// Recorded and printed with a failure of the case, never a failure itself (C5: the
    /// active's clock before the kill, to tell a standby skew from a channel-wide offset).
    diagnostic: bool,
}

struct ClockSample {
    at_s: f64,
    expected_ms: i64,
    /// How old the paint in the sampled slot was at the slot's time (ms).
    paint_age_ms: f64,
    got: Vec<u8>,
}

/// A sampled slot whose paint is older than this fails: the clock check judges a paint by
/// its own time (ADR 0074), so it must not let a frozen page through.
const PAINT_AGE_MAX_MS: f64 = 1000.0;

/// Three samples of the receiver's clock, 0.7 s apart from `from_ns`, of a clock started at
/// `t_start_ns` from `start_ms` and running `short_ms` behind. Judged after the case
/// ([`judge`]); only a missing slot fails here.
#[allow(clippy::too_many_arguments)]
fn clock_shows(
    ch: &mut Channel,
    o: &mut Oracle,
    key: &'static str,
    label: &'static str,
    from_ns: u64,
    t_start_ns: u64,
    start_ms: i64,
    short_ms: i64,
) -> Result<(), String> {
    let mut samples = Vec::new();
    for s in 0..3u64 {
        let at = from_ns + s * 700_000_000;
        while now_ns() < at + 100_000_000 {
            std::thread::sleep(Duration::from_millis(20));
        }
        let (t, painted, got) = clock_at(ch, at)?;
        // The clock a paint shows is the one at its paint, not at the slot that carries it: a
        // starved renderer's paint can be a few hundred ms old in the slot, on the active and
        // the standby alike (C5, ADR 0074). Without a paint time, the slot time.
        let c = if painted > 0 && painted <= t {
            painted
        } else {
            t
        };
        samples.push(ClockSample {
            at_s: t.saturating_sub(t_start_ns) as f64 / 1e9,
            expected_ms: start_ms - (c.saturating_sub(t_start_ns) / 1_000_000) as i64 + short_ms,
            paint_age_ms: (t - c) as f64 / 1e6,
            got,
        });
    }
    o.checks.push(ClockCheck {
        key,
        label,
        samples,
        diagnostic: false,
    });
    Ok(())
}

/// The clock value (ms) that renders exactly what `ms` renders: whole seconds for M:SS,
/// tenths below.
fn exact_ms(ms: i64) -> i64 {
    let ms = ms.max(0);
    if ms >= 60_000 {
        (ms + 999) / 1000 * 1000
    } else {
        ms / 100 * 100
    }
}

/// Displayed values within ±1 s of `e_ms`, nearest first, with their distance from `e_ms`'s
/// displayed value in displayed units (+ = the clock reads high, i.e. behind real time).
pub fn nearby(e_ms: i64) -> Vec<(String, i64, i64)> {
    let unit = if e_ms >= 60_000 { 1000 } else { 100 };
    let at = exact_ms(e_ms);
    let mut out: Vec<(String, i64, i64)> = Vec::new();
    let mut ms = e_ms - 1000;
    while ms <= e_ms + 1000 {
        let s = game_clock(ms);
        if !out.iter().any(|(x, _, _)| *x == s) {
            let x = exact_ms(ms);
            out.push((s, x, (x - at) / unit));
        }
        ms += 10;
    }
    out.sort_by_key(|(_, _, d)| d.abs());
    out
}

/// One clock check against the reference: what each sample showed, or what the slot actually
/// showed (the nearest reference within ±1 s and its distance in displayed units).
fn judge(r: &mut Reference, c: &ClockCheck) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for s in &c.samples {
        if s.paint_age_ms > PAINT_AGE_MAX_MS {
            return Err(format!(
                "the clock at +{:.1} s is a paint {:.0} ms old (more than {PAINT_AGE_MAX_MS} ms: a held page)",
                s.at_s, s.paint_age_ms
            ));
        }
        let window = clock_window(s.expected_ms);
        let mut shown = None;
        for (v, ms) in &window {
            if same(&s.got, &r.clock(*ms)?) {
                shown = Some(v.clone());
                break;
            }
        }
        let Some(v) = shown else {
            let names: Vec<&str> = window.iter().map(|(v, _)| v.as_str()).collect();
            let mut actual = "matches no reference within ±1 s".to_owned();
            for (v, ms, d) in nearby(s.expected_ms) {
                if same(&s.got, &r.clock(ms)?) {
                    actual = format!("shows {v}, {d:+} displayed units from the expected value");
                    break;
                }
            }
            return Err(format!(
                "the clock at +{:.1} s (paint {:.0} ms old) matches no reference in {names:?} (expected ≈ {}); the slot {actual}",
                s.at_s,
                s.paint_age_ms,
                game_clock(s.expected_ms)
            ));
        };
        out.push(json!({"atS": s.at_s, "paintAgeMs": s.paint_age_ms.round(), "expected": game_clock(s.expected_ms), "shown": v}));
    }
    Ok(out)
}

/// The clock timer's bound `L` (µs) on the page holding incarnation `v[inc_key]`.
fn clock_bound_us(v: &Value, inc_key: &str) -> Option<u64> {
    let inc = v[inc_key].as_u64()?;
    v["pages"]
        .as_array()?
        .iter()
        .filter(|p| p["inc"].as_u64() == Some(inc))
        .flat_map(|p| p["recovery"].as_array().into_iter().flatten())
        .flat_map(|c| c["timers"].as_array().into_iter().flatten())
        .find(|t| t["timerId"] == "clock")?["behindUs"]
        .as_u64()
}

fn onair_flags(v: &Value) -> Vec<String> {
    v["onairFlags"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn records(v: &Value) -> usize {
    v["records"].as_array().map_or(0, Vec::len)
}

/// `work` on a calibrated reference engine, which is then stopped. A reference that recovered
/// is no oracle: its work is discarded and done once more on a fresh reference (D-024; the
/// first one's records go to `info["referenceReruns"]`, which the summary counts).
fn with_reference<T>(
    p: &Paths,
    name: &str,
    ports: [u16; 2],
    info: &mut Value,
    mut work: impl FnMut(&mut Reference) -> Result<T, String>,
) -> Result<T, String> {
    let mut out = Err(String::new());
    for (attempt, port) in ports.into_iter().enumerate() {
        let mut r = Reference::open(p, name, port)?;
        out = r.calibrate().and_then(|()| work(&mut r));
        let recovered = r.recoveries();
        let _ = r.stop();
        match recovered {
            Some(records) if attempt == 0 => {
                if !info["referenceReruns"].is_array() {
                    info["referenceReruns"] = json!([]);
                }
                if let Some(a) = info["referenceReruns"].as_array_mut() {
                    a.push(
                        json!({"records": records, "result": format!("{:?}", out.as_ref().err())}),
                    );
                }
            }
            Some(records) => {
                return out.and(Err(format!(
                    "the reference recovered twice (it is never killed): {records}"
                )));
            }
            None => return out,
        }
    }
    out
}

/// A case body: the channel is stopped whatever happens. One engine at a time (C6, ADR 0070):
/// the reference renders the score crop first and stops; the case runs; if it sampled the
/// clock, a reference starts again to judge those samples.
fn run(
    name: &'static str,
    p: &Paths,
    port: u16,
    standby: bool,
    body: impl FnOnce(&mut Channel, &mut Oracle, &mut Vec<String>, &mut Value) -> Result<(), String>,
) -> Case {
    let mut f = Vec::new();
    let mut info = json!({});
    let r = (|| -> Result<(), String> {
        let mut o = Oracle {
            score267: with_reference(p, name, [port + 40, port + 80], &mut info, |r| r.score(267))?,
            checks: vec![],
        };
        let mut ch = Channel::start_with(p, name, port, standby, vec![], regions())?;
        let r = body(&mut ch, &mut o, &mut f, &mut info);
        let diagnosis = ch.e.diagnose();
        if r.is_err() || !f.is_empty() {
            f.push(diagnosis.clone());
        }
        ch.stop()?;
        if !o.checks.is_empty() {
            // Its own ports: the first reference's listener may still be closing.
            let before = f.len();
            let checks = std::mem::take(&mut o.checks);
            let mut judged = json!({});
            let verdicts = with_reference(p, name, [port + 60, port + 100], &mut info, |r| {
                Ok(checks.iter().map(|c| judge(r, c)).collect::<Vec<_>>())
            })?;
            let mut notes = Vec::new();
            for (c, v) in checks.iter().zip(verdicts) {
                match v {
                    Ok(s) => judged[c.key] = json!(s),
                    Err(e) if c.diagnostic => {
                        judged[c.key] = json!({ "mismatch": e });
                        notes.push(format!("(diagnostic) {}: {e}", c.label));
                    }
                    Err(e) => f.push(format!("{}: {e}", c.label)),
                }
            }
            if f.len() > before {
                if let Some(l) = info.get("startClockIssuedMs") {
                    notes.push(format!(
                        "(diagnostic) startClock issued {l} ms after the harness sent it"
                    ));
                }
                if let Some(l) = info.get("startClockLag") {
                    notes.push(format!("(diagnostic) startClock lag per page: {l}"));
                }
                for c in checks.iter().filter(|c| c.diagnostic) {
                    if !judged[c.key].is_object() {
                        notes.push(format!("(diagnostic) {}: {}", c.label, judged[c.key]));
                    }
                }
                f.extend(notes);
            }
            if let (Some(dst), Some(src)) = (info.as_object_mut(), judged.as_object()) {
                dst.extend(src.clone());
            }
            if f.len() > before && before == 0 {
                f.push(diagnosis);
            }
        }
        r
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

/// `addPoints` ×257 then K1 (`standby`: warm; otherwise the cold path): the receiver shows 267.
pub fn add_points(p: &Paths, port: u16, standby: bool, name: &'static str) -> Case {
    run(name, p, port, standby, |ch, o, f, info| {
        if standby {
            ready(ch, Duration::from_secs(30))?;
        }
        let data = json!({"homeScore": 10, "clockRunning": false, "gameClock": "10:00"});
        ch.put(&sb_dir(p), SB, Some(&data.to_string()))?;
        let one = json!({"team": "home", "points": 1}).to_string();
        for _ in 0..257 {
            ch.ctl_ok(&["custom", SB, "addPoints", &one])?;
        }
        std::thread::sleep(Duration::from_secs(2));
        let want = o.score267.clone();
        shows(ch, I_SCORE, &want, now_ns()).map_err(|e| format!("before the kill: {e}"))?;
        if standby {
            let (v, _) = ready(ch, Duration::from_secs(30))?;
            if !exact(&v) {
                f.push(format!(
                    "before the kill: {:?} (must be exact)",
                    indicator(&v)
                ));
            }
        }
        let n = records(&ch.sup());
        let rec = kill(ch)?;
        let want_path = if standby { "warm" } else { "cold" };
        if rec["path"] != want_path {
            f.push(format!("expected the {want_path} path, got {rec}"));
        }
        let (rec, t) = switched(ch, n)?;
        info["record"] = rec;
        match shows(ch, I_SCORE, &want, t) {
            Ok(ms) => info["shows267AfterSwitchMs"] = json!(ms),
            Err(e) => f.push(format!("after the kill: {e}")),
        }
        Ok(())
    })
}

/// `startClock` on a 1:00 clock, K1 at 20 s: warm → the clock is exact; cold → flagged with
/// `L` ≈ 20 s.
/// When the engine issued an action, from its `dispatched.slot` (ADR 0074): the middle of the
/// frame before that slot, since the engine stamps the first slot after issue. `None` without
/// an output clock or when the slot is from another output epoch than the dump's.
fn issued_ns(ch: &mut Channel, d: &Value) -> Option<u64> {
    if ch.epoch().is_none() {
        ch.pump();
    }
    let e = ch.epoch()?;
    let k = d["slot"]["k"].as_u64()?;
    if d["slot"]["epoch"].as_str()? != e.mono_ns.to_string() || k == 0 {
        return None;
    }
    Some(e.t(k) - (e.period_ns() / 2.0) as u64)
}

pub fn start_clock(p: &Paths, port: u16, standby: bool, name: &'static str) -> Case {
    run(name, p, port, standby, |ch, o, f, info| {
        if standby {
            ready(ch, Duration::from_secs(30))?;
        }
        let data = json!({"clockRunning": false, "gameClock": "1:00"});
        ch.put(&sb_dir(p), SB, Some(&data.to_string()))?;
        if standby {
            ready(ch, Duration::from_secs(30))?;
        }
        let sent = now_ns();
        let v = ch.ctl_ok(&["custom", SB, "startClock"])?;
        // The clock's origin is when the engine issued startClock (its `ts.slot`, ADR 0074),
        // not when the harness sent it: a host stall between the two shifted every reading of
        // the active and the standby alike by the stall (C5, arm64 push run 46273109866: +3
        // displayed units before and after the kill, host stall 301 ms).
        let t0 = issued_ns(ch, &v["dispatched"]).unwrap_or(sent);
        info["startClockIssuedMs"] = json!((t0 as f64 - sent as f64) / 1e6);
        let n = records(&ch.sup());
        if standby {
            // C5 diagnosis: how late each page applied startClock (its lag behind the action's
            // server time), and the active's own clock before the kill, against the same origin.
            std::thread::sleep(Duration::from_millis(1500));
            let v = ch.sup();
            let lags: Vec<Value> = v["pages"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| json!({"inc": p["inc"], "lagMs": p["lagMs"], "lastApplied": p["lastAppliedSeq"]}))
                .collect();
            info["startClockLag"] =
                json!({"activeInc": v["activeInc"], "standbyInc": v["standbyInc"], "pages": lags});
            clock_shows(
                ch,
                o,
                "clockBefore",
                "before the kill",
                t0 + 10_000_000_000,
                t0,
                60_000,
                0,
            )?;
            if let Some(c) = o.checks.last_mut() {
                c.diagnostic = true;
            }
        }
        while now_ns() < t0 + 20_000_000_000 {
            std::thread::sleep(Duration::from_millis(50));
        }
        let rec = kill(ch)?;
        let (rec2, t) = switched(ch, n)?;
        info["record"] = rec2.clone();
        if standby {
            if rec["path"] != "warm" || !flags(&rec).is_empty() {
                f.push(format!("expected an unflagged warm promotion, got {rec}"));
            }
            if let Err(e) = clock_shows(ch, o, "clock", "warm", t + 1_000_000_000, t0, 60_000, 0) {
                f.push(format!("warm: {e}"));
            }
        } else {
            if rec["path"] != "cold" {
                f.push(format!("expected the cold path, got {rec}"));
            }
            // The flag and its bound, not a silent 1:00 (PLAN §2.13.6).
            let v = wait(Duration::from_secs(10), || {
                let v = ch.sup();
                clock_bound_us(&v, "activeInc").map(|_| v)
            });
            let Some(v) = v else {
                f.push(format!(
                    "cold: the restored copy has no clock bound: {}",
                    ch.sup()
                ));
                return Ok(());
            };
            let l = clock_bound_us(&v, "activeInc").unwrap_or(0) as f64 / 1e6;
            info["coldBoundS"] = json!(l);
            if !(17.0..=30.0).contains(&l) {
                f.push(format!(
                    "cold: the clock bound L = {l:.1} s, expected ≈ 20 s"
                ));
            }
            let fl = onair_flags(&v);
            info["onairFlags"] = json!(fl);
            if !fl.iter().any(|x| x.contains("clock")) {
                f.push(format!(
                    "cold: the On-air flags do not name the clock: {fl:?}"
                ));
            }
        }
        Ok(())
    })
}

/// N1 case 1 (`out_and_back`: false) or case 2 (true): a 10:00 self-run clock, K1 at 20 s, the
/// rebuilt replacement, a second K1 (case 1: 60 s later; case 2: after the scorebug went out
/// and back in).
pub fn n1_clock(p: &Paths, port: u16, out_and_back: bool, name: &'static str) -> Case {
    run(name, p, port, true, |ch, o, f, info| {
        ready(ch, Duration::from_secs(30))?;
        let data = json!({"clockRunning": false, "gameClock": "10:00"}).to_string();
        ch.put(&sb_dir(p), SB, Some(&data))?;
        ready(ch, Duration::from_secs(30))?;
        let t0 = now_ns();
        ch.ctl_ok(&["custom", SB, "startClock"])?;
        while now_ns() < t0 + 20_000_000_000 {
            std::thread::sleep(Duration::from_millis(50));
        }
        let v = ch.sup();
        info["indicatorBeforeKill1"] = json!(indicator(&v));
        if !exact(&v) {
            f.push(format!(
                "before the first kill: {:?} (the standby is live: exact)",
                indicator(&v)
            ));
        }
        let n = records(&v);
        let r1 = kill(ch)?;
        if r1["path"] != "warm" || !flags(&r1).is_empty() {
            f.push(format!(
                "first kill: expected an unflagged warm promotion, got {r1}"
            ));
        }
        let (_, t) = switched(ch, n)?;
        if let Err(e) = clock_shows(
            ch,
            o,
            "clockAfterKill1",
            "first kill",
            t + 1_000_000_000,
            t0,
            600_000,
            0,
        ) {
            f.push(format!("first kill: {e}"));
        }
        let (v, t_ready) = ready(ch, Duration::from_secs(30))?;
        info["rebuiltAtS"] = json!(t_ready.saturating_sub(t0) as f64 / 1e9);
        info["indicatorAfterRebuild"] = json!(indicator(&v));
        let (t_start2, short_ms) = if out_and_back {
            if exact(&v) {
                f.push(format!(
                    "after the rebuild: {:?} (a replayed clock is never exact)",
                    indicator(&v)
                ));
            }
            ch.ctl_ok(&["stop", SB])?;
            std::thread::sleep(Duration::from_millis(1500));
            // `dispose` has no page result to report: the instance is gone.
            ch.e.ctl(&["dispose", SB])?;
            ch.put(&sb_dir(p), SB, Some(&data))?;
            ready(ch, Duration::from_secs(30))?;
            let t_start2 = now_ns();
            ch.ctl_ok(&["custom", SB, "startClock"])?;
            std::thread::sleep(super::SPACING);
            let v = ch.sup();
            info["indicatorBeforeKill2"] = json!(indicator(&v));
            if !exact(&v) {
                f.push(format!(
                    "after out and back in: {:?} (must return to exact)",
                    indicator(&v)
                ));
            }
            (t_start2, 0)
        } else {
            let ind = indicator(&v);
            let l = clock_bound_us(&v, "standbyInc");
            info["standbyBoundS"] = json!(l.map(|u| u as f64 / 1e6));
            if exact(&v) || !ind.contains("clock") {
                f.push(format!(
                    "after the rebuild: {ind:?} (must be inexact and name the clock)"
                ));
            }
            let Some(l) = l else {
                f.push(format!(
                    "after the rebuild: the standby has no clock bound: {v}"
                ));
                return Ok(());
            };
            // ≈ t = 22 s: the rebuild ends after the kill at 20 s.
            let rebuilt = t_ready.saturating_sub(t0) / 1000;
            if l < 15_000_000 || l > rebuilt + 2_000_000 {
                f.push(format!(
                    "after the rebuild: L = {} µs, expected ≈ {} µs",
                    l, rebuilt
                ));
            }
            let n_wait = records(&v);
            std::thread::sleep(Duration::from_secs(60));
            let v = ch.sup();
            info["indicatorBeforeKill2"] = json!(indicator(&v));
            if exact(&v) {
                f.push(format!(
                    "before the second kill: {:?} (claims exact)",
                    indicator(&v)
                ));
            }
            // Any recovery in the wait replaced the standby again: the shortfall at the second
            // kill is the bound of the standby then.
            let extra: Vec<Value> = v["records"]
                .as_array()
                .map_or(vec![], |a| a[n_wait.min(a.len())..].to_vec());
            if !extra.is_empty() {
                info["unexpectedRecoveries"] = json!(extra);
            }
            let l2 = clock_bound_us(&v, "standbyInc").unwrap_or(l);
            info["standbyBoundBeforeKill2S"] = json!(l2 as f64 / 1e6);
            (t0, (l2 / 1000) as i64)
        };
        let n = records(&ch.sup());
        let r2 = kill(ch)?;
        info["kill2"] = r2.clone();
        let fl = flags(&r2);
        if r2["path"] != "warm" {
            f.push(format!("second kill: expected a warm promotion, got {r2}"));
        }
        if out_and_back && !fl.is_empty() {
            f.push(format!("second kill: expected no flag, got {fl:?}"));
        }
        if !out_and_back && !fl.iter().any(|x| x.contains("clock")) {
            f.push(format!(
                "second kill: the On-air flag must name the clock, got {fl:?}"
            ));
        }
        let (_, t) = switched(ch, n)?;
        if let Err(e) = clock_shows(
            ch,
            o,
            "clockAfterKill2",
            "second kill",
            t + 1_000_000_000,
            t_start2,
            600_000,
            short_ms,
        ) {
            f.push(format!("second kill: {e}"));
        }
        Ok(())
    })
}

/// `s7a --calibrate-scorebug`: where the home score and game clock change in a wide dump of
/// the scorebar (bounding boxes in output pixels, for [`SCORE`] and [`CLOCK`]).
pub fn calibrate(p: &Paths, port: u16) -> Result<Value, String> {
    let mut ch = Channel::start_with(p, "calibrate-scorebug", port, false, vec![], vec![WIDE])?;
    let data =
        json!({"homeScore": 10, "clockRunning": false, "gameClock": "10:00", "scoreFlash": false});
    ch.put(&sb_dir(p), SB, Some(&data.to_string()))?;
    std::thread::sleep(Duration::from_secs(3));
    let mut shot = |args: &[&str]| -> Result<Vec<u8>, String> {
        let t = now_ns();
        if !args.is_empty() {
            ch.ctl_ok(args)?;
        }
        Ok(settled(&mut ch, t)?.swap_remove(0))
    };
    let a = shot(&[])?;
    let b = shot(&["update", SB, r#"{"homeScore":267}"#])?;
    let c = shot(&["custom", SB, "setClock", r#"{"gameClock":577}"#])?;
    let d = shot(&["custom", SB, "setClock", r#"{"gameClock":40.5}"#])?;
    let bbox = |x: &[u8], y: &[u8]| -> Value {
        let [cx, cy, w, _] = WIDE;
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for (i, (p, q)) in x.chunks(4).zip(y.chunks(4)).enumerate() {
            if p.iter().zip(q).any(|(m, n)| m.abs_diff(*n) > BYTE_TOL) {
                let (px, py) = (i as u32 % w, i as u32 / w);
                (x0, y0, x1, y1) = (x0.min(px), y0.min(py), x1.max(px), y1.max(py));
            }
        }
        if x0 == u32::MAX {
            return Value::Null;
        }
        json!([cx + x0, cy + y0, x1 - x0 + 1, y1 - y0 + 1])
    };
    let out = json!({
        "crop": WIDE,
        "score10to267": bbox(&a, &b),
        "clock1000to937": bbox(&b, &c),
        "clock937to405": bbox(&c, &d),
        "current": {"score": SCORE, "clock": CLOCK},
    });
    ch.stop()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_clock_reads_like_the_scorebug() {
        assert_eq!(game_clock(600_000), "10:00");
        assert_eq!(game_clock(599_001), "10:00");
        assert_eq!(game_clock(599_000), "9:59");
        assert_eq!(game_clock(60_000), "1:00");
        assert_eq!(game_clock(59_999), "59.9");
        assert_eq!(game_clock(40_049), "40.0");
        assert_eq!(game_clock(-5), "0.0");
    }

    #[test]
    fn the_clock_window_is_one_unit_either_side_plus_the_lag() {
        let w: Vec<String> = clock_window(40_000).into_iter().map(|(s, _)| s).collect();
        assert_eq!(w, ["39.9", "40.0", "40.1", "40.2"]);
        let w = clock_window(580_400);
        let names: Vec<&str> = w.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(names, ["9:40", "9:41", "9:42"]);
        // Each value renders its own string.
        assert!(w.iter().all(|(s, ms)| game_clock(*ms) == *s));
    }

    #[test]
    fn a_region_matches_within_the_tolerance_only() {
        let a = vec![100u8; 1000];
        let mut b = a.clone();
        b[0] = 200;
        b[1] = 200;
        assert!(same(&a, &b));
        b[2] = 200;
        assert!(!same(&a, &b));
        assert!(!same(&[], &[]));
    }

    #[test]
    fn nearby_values_are_nearest_first_with_their_unit_distance() {
        // Under a minute the unit is a tenth: 37.4 expected, 37.1 is 3 units low.
        let n = nearby(37_450);
        assert_eq!(n[0], ("37.4".to_owned(), 37_400, 0));
        assert!(n.contains(&("37.1".to_owned(), 37_100, -3)));
        assert!(n.contains(&("38.4".to_owned(), 38_400, 10)));
        assert!(n.iter().all(|(_, _, d)| d.abs() <= 10));
        // M:SS: whole seconds, so ±1 s is one unit either side.
        let m = nearby(580_500);
        let names: Vec<&str> = m.iter().map(|(s, _, _)| s.as_str()).collect();
        assert_eq!(names, ["9:41", "9:40", "9:42"]);
        assert_eq!(m[1].2, -1);
    }
}
