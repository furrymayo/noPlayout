//! Spike S7b (M2 task 9, PLAN §2.13.1, §5.4, §7 M2): recovery measured **at an NDI receiver**.
//!
//! `noplayout-conformance s7b [--runs N] [--kinds K1,K2,…|none] [--k5 0|1] [--k6 0|1]
//! [--reference] [--fault-output EXE] [--out FILE] [--bin DIR] [--host DIR] [--fixtures DIR]
//! [--work DIR]`
//!
//! S7a's matrix (K1, K2, K2g, K2g-static, K3a, K4, cold) runs on the same scene (Basketball
//! on-air set + frame oracle + `probe-static`) with the engine sending Separate Fill & Key over
//! NDI (`NOPLAYOUT s7b …`, no dump), and the receiver is a separate process on the same
//! machine, `noplayout-oracle receive --stream` (ADR 0096): one JSON line per received FILL and
//! KEY frame with its arrival on the shared monotonic clock and the decoded patches. **t1** is
//! the arrival of the first FILL frame whose pixels decode to the expected state **and whose KEY
//! (same timecode, same paint's alpha patch) is present**, both staying so for 2 s (§2.13.1;
//! ADR 0110: a stale, wrong or missing KEY does not restore a keyed picture; dated at the later
//! plane's arrival, and the stay needs the matched picture to keep progressing, no stretch over
//! 100 ms without a fresh pair available, round-2/3 amendments); held frames and
//! arrival gaps > 100 ms are judged on **both planes**, the KEY's including its absence until the
//! window ends. Plus:
//!
//! - **K5 slow** (`block-fill@…:300`, fault-inject output build): the FILL plane's gap at the
//!   receiver, KEY untouched, `SenderStall` in the engine, Health's `slow` row if seen.
//! - **K5 stuck** (`block-key@…:3000`): `SenderStuck` → the engine recycles the output process;
//!   measured at the receiver: the gap on each plane until frames arrive again, the first
//!   correct FILL frame (t1), the receiver's disconnect/reconnect events. t0 is the arrival of
//!   the last KEY frame before the gap (the block begins right after that frame's submit).
//!   One **informational** try of a same-name second sender while the first is wedged (§5.4).
//! - **K6** (`kill-output`): the same measurements with t0 before the request.
//!
//! Numbers are labelled provisional unless `--reference` (the kit passes it only on the
//! reference M2 mini in an Aqua session, D-020). Windows/Linux: pending (D-019).

use crate::engine::{Engine, Opts};
use crate::s7a::dump::Outage;
use crate::s7a::{self, BUMPS, Kind, PROBE_DATA, PROBE_LAYER, Paths, Scene, expected, now_ns, pct};
use noplayout_oracle::decode::Probe;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const STAY: Duration = Duration::from_secs(2);
const SPACING: Duration = Duration::from_millis(11_000);
/// Output slot (from the first paint) at which the K5 injections fire: about 25 s in, well
/// after the scene is on air and the receiver is judging.
const K5_SLOT: u64 = 1500;

/// One line of the receiver stream.
#[derive(Debug, Clone, PartialEq)]
pub struct RxFrame {
    pub plane: String,
    pub arrival_ns: u64,
    pub tc: i64,
    pub a: Option<u32>,
    pub b: Option<u32>,
    pub probe: Option<Probe>,
    pub alpha_n: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RxEvent {
    pub plane: String,
    pub connected: bool,
    pub at_ns: u64,
}

fn parse_line(v: &Value) -> Option<Result<RxFrame, RxEvent>> {
    let plane = v["plane"].as_str()?.to_owned();
    if let Some(ev) = v["event"].as_str() {
        return Some(Err(RxEvent {
            plane,
            connected: ev == "connected",
            at_ns: v["atNs"].as_u64()?,
        }));
    }
    let probe = v["probe"].as_object().map(|p| Probe {
        counter: p["counter"].as_u64().unwrap_or(0) as u16,
        hash: p["hash"].as_u64().unwrap_or(0) as u32,
        step: p["step"].as_u64().map(|s| s as u8),
    });
    Some(Ok(RxFrame {
        plane,
        arrival_ns: v["arrivalNs"].as_u64()?,
        tc: v["tc"].as_i64()?,
        a: v["a"].as_u64().map(|n| n as u32),
        b: v["b"].as_u64().map(|n| n as u32),
        probe,
        alpha_n: v["alphaN"].as_u64().map(|n| n as u32),
    }))
}

/// `noplayout-oracle receive --stream` as a child process, and its stream read so far.
pub struct Rx {
    child: Child,
    file: PathBuf,
    offset: u64,
    partial: String,
    pub fill: Vec<RxFrame>,
    pub key: Vec<RxFrame>,
    pub events: Vec<RxEvent>,
    pub stderr: PathBuf,
}

impl Rx {
    pub fn start(p: &Paths, name: &str, dir: &Path, rate: &str) -> Result<Rx, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let file = dir.join("rx.jsonl");
        let stderr = dir.join("rx.log");
        let err = std::fs::File::create(&stderr).map_err(|e| e.to_string())?;
        let exe = p
            .bin
            .join(format!("noplayout-oracle{}", std::env::consts::EXE_SUFFIX));
        let child = Command::new(&exe)
            .args([
                "receive",
                "--name",
                name,
                "--layout",
                "fill-key",
                "--mode",
                "A",
                "--rate",
                rate,
                "--frames",
                "0",
                "--find-timeout",
                "30",
                "--lead-in-timeout",
                "120",
                "--frame-timeout",
                "120",
                "--stream",
            ])
            .arg(&file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(err)
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", exe.display()))?;
        Ok(Rx {
            child,
            file,
            offset: 0,
            partial: String::new(),
            fill: Vec::new(),
            key: Vec::new(),
            events: Vec::new(),
            stderr,
        })
    }

    /// Read the lines written since the last call. Keeps the last 90 s of frames.
    pub fn pump(&mut self) {
        let Ok(mut f) = std::fs::File::open(&self.file) else {
            return;
        };
        let mut text = String::new();
        if f.seek(SeekFrom::Start(self.offset)).is_err() || f.read_to_string(&mut text).is_err() {
            return;
        }
        self.offset += text.len() as u64;
        self.partial.push_str(&text);
        let Some(cut) = self.partial.rfind('\n') else {
            return;
        };
        let complete: String = self.partial.drain(..=cut).collect();
        for line in complete.lines().filter(|l| !l.trim().is_empty()) {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            match parse_line(&v) {
                Some(Ok(fr)) if fr.plane == "key" => self.key.push(fr),
                Some(Ok(fr)) => self.fill.push(fr),
                Some(Err(ev)) => self.events.push(ev),
                None => {}
            }
        }
        for v in [&mut self.fill, &mut self.key] {
            let keep = 90 * 60;
            if v.len() > keep * 2 {
                v.drain(..v.len() - keep);
            }
        }
    }

    /// The receiver process is still running.
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// The last `n` FILL frames are fresh (patch B changing) and show `want`.
    pub fn live(&self, n: usize, want: &Probe, oracle: bool) -> bool {
        let tail = &self.fill[self.fill.len().saturating_sub(n)..];
        tail.len() == n
            && tail.iter().all(|f| f.probe.as_ref() == Some(want))
            && (!oracle || tail.first().map(|f| f.b) != tail.last().map(|f| f.b))
    }
}

/// One engine sending FILL + KEY over NDI, and the receiver on it.
pub struct Channel {
    pub e: Engine,
    pub rx: Rx,
    pub name: String,
    /// The repository's (or the kit's) `fixtures/`, for the injections that load a graphic.
    fixtures: PathBuf,
}

impl Channel {
    pub fn start(
        p: &Paths,
        sub: &str,
        port: u16,
        standby: bool,
        mut env: Vec<(String, String)>,
    ) -> Result<Channel, String> {
        let dir = p.work.join(sub);
        let name = format!("NOPLAYOUT s7b {sub} {}", std::process::id());
        let rate = std::env::var("NOPLAYOUT_RATE").unwrap_or_else(|_| "60000/1001".into());
        env.extend([
            (
                "NOPLAYOUT_STANDBY".into(),
                if standby { "1" } else { "0" }.into(),
            ),
            ("NOPLAYOUT_NDI_NAME".into(), name.clone()),
            ("NOPLAYOUT_NDI_LAYOUT".into(), "fill-key".into()),
            ("NOPLAYOUT_RATE".into(), rate.clone()),
        ]);
        let e = Engine::start(Opts {
            bin: &p.bin,
            host: &p.host,
            port,
            dir: dir.clone(),
            env,
        })?;
        let rx = Rx::start(p, &name, &dir.join("rx"), &rate)?;
        Ok(Channel {
            e,
            rx,
            name,
            fixtures: p.fixtures.clone(),
        })
    }

    /// This channel as an injection target ([`s7a::inject`]).
    pub fn target(&self) -> s7a::Target<'_> {
        s7a::Target {
            e: &self.e,
            fixtures: &self.fixtures,
        }
    }

    pub fn sup(&self) -> Value {
        self.e.supervisor().unwrap_or(Value::Null)
    }

    pub fn ctl_ok(&self, args: &[&str]) -> Result<Value, String> {
        let v = self.e.ctl(args)?;
        if v["result"]["statusCode"] != 200 {
            return Err(format!("{}: {v}", args.join(" ")));
        }
        Ok(v)
    }

    pub fn put(&self, dir: &Path, layer: &str, data: Option<&str>) -> Result<(), String> {
        let m = self.e.import(dir)?;
        let mut load = vec!["load", layer, m.as_str()];
        if let Some(d) = data {
            load.extend(["--data", d]);
        }
        self.ctl_ok(&load)?;
        self.ctl_ok(&["play", layer])?;
        Ok(())
    }

    /// Pump the receiver until a FILL frame has arrived at or after `t_ns` (or `limit`).
    pub fn until_arrival(&mut self, t_ns: u64, limit: Duration) -> bool {
        let t0 = Instant::now();
        loop {
            self.rx.pump();
            if self.rx.fill.last().is_some_and(|f| f.arrival_ns >= t_ns) {
                return true;
            }
            if t0.elapsed() > limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn stop(mut self) -> Result<(), String> {
        self.rx.pump();
        let r = self.e.stop();
        self.rx.stop();
        r
    }
}

/// Put the scene on air and bump the probe (as S7a's `on_air`).
pub fn on_air(ch: &Channel, p: &Paths, scene: Scene) -> Result<(), String> {
    let bb = p.fixtures.join("basketball-ograf-package");
    if scene == Scene::OnAir {
        ch.put(&bb.join("bball-scorebug"), "10", None)?;
        ch.put(&bb.join("bball-ticker"), "20", None)?;
        ch.put(&bb.join("bball-sponsor-bug"), "30", None)?;
        ch.put(&p.fixtures.join("frame-oracle"), s7a::ORACLE_LAYER, None)?;
    }
    ch.put(
        &p.fixtures.join("recovery-probe/probe-static"),
        PROBE_LAYER,
        Some(PROBE_DATA),
    )?;
    for _ in 0..BUMPS {
        ch.ctl_ok(&["custom", PROBE_LAYER, "bump"])?;
    }
    Ok(())
}

fn period_ns() -> f64 {
    let rate = std::env::var("NOPLAYOUT_RATE").unwrap_or_else(|_| "60000/1001".into());
    let (n, d) = rate.split_once('/').unwrap_or((&rate, "1"));
    let (n, d): (f64, f64) = (n.parse().unwrap_or(60000.0), d.parse().unwrap_or(1001.0));
    d * 1e9 / n
}

/// Wait until the channel can take the next injection: picture live and right at the
/// receiver, standby ready (warm kinds), and [`SPACING`] since the last recovery.
pub fn ready_for(ch: &mut Channel, kind: Kind, last: Option<Instant>) -> Result<(), String> {
    let t0 = Instant::now();
    let oracle = kind.scene() == Scene::OnAir;
    loop {
        ch.rx.pump();
        let v = ch.sup();
        let spaced = last.is_none_or(|t| t.elapsed() >= SPACING);
        let standby = !kind.standby() || v["standbyReady"] == true;
        if spaced && standby && ch.rx.live(30, &expected(), oracle) {
            return Ok(());
        }
        if !ch.rx.alive() {
            return Err(format!(
                "the receiver process ended; see {}",
                ch.rx.stderr.display()
            ));
        }
        if t0.elapsed() > Duration::from_secs(90) {
            return Err(format!(
                "not ready for {} after 90 s (standbyReady {}, picture live at the receiver {}, {} FILL frames): {}",
                kind.label(),
                v["standbyReady"],
                ch.rx.live(30, &expected(), oracle),
                ch.rx.fill.len(),
                ch.e.diagnose()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[derive(Debug, Clone, Default)]
pub struct RunResult {
    pub detected_ms: Option<f64>,
    pub path: Option<String>,
    pub outage: Outage,
    pub outage_ms: Option<f64>,
    pub indicator: String,
    pub eligibility: Value,
    pub error: Option<String>,
    /// KEY arrival gap over the same window, ms (the other plane of the pair).
    pub key_max_gap_ms: f64,
    /// KEY gaps over 100 ms in the same window (judged like the FILL plane's).
    pub key_gaps_over_100ms: u32,
    /// The restoring pair's FILL and KEY arrivals, ms after t0 (`outage_ms` is the later).
    pub t1_fill_ms: Option<f64>,
    pub t1_key_ms: Option<f64>,
    /// The receiver frames around the injection ([`rx_excerpt`]), for the offline re-judge.
    pub rx: Value,
}

impl RunResult {
    fn json(&self, run: usize) -> Value {
        json!({
            "run": run,
            "detectedMs": self.detected_ms,
            "path": self.path,
            "outageMs": self.outage_ms,
            "t1FillMs": self.t1_fill_ms,
            "t1KeyMs": self.t1_key_ms,
            "heldFrames": self.outage.held,
            "wrongFrames": self.outage.wrong,
            "maxGapMs": self.outage.max_gap_ms,
            "keyMaxGapMs": self.key_max_gap_ms,
            "keyGapsOver100ms": self.key_gaps_over_100ms,
            "gapsOver100ms": self.outage.gaps_over_100ms,
            "seamless": self.outage.seamless,
            "standbyIndicator": self.indicator,
            "standbyEligibility": self.eligibility,
            "error": self.error,
            "rx": self.rx,
        })
    }
}

/// Largest gap between consecutive arrivals of `frames` inside `[from, to]`, ms.
fn max_gap(frames: &[RxFrame], from: u64, to: u64) -> f64 {
    let mut max = 0.0f64;
    let mut prev: Option<u64> = None;
    for f in frames
        .iter()
        .filter(|f| f.arrival_ns >= from.saturating_sub(100_000_000) && f.arrival_ns <= to)
    {
        if let Some(p) = prev {
            max = max.max(f.arrival_ns.saturating_sub(p) as f64 / 1e6);
        }
        prev = Some(f.arrival_ns);
    }
    max
}

/// One run's judgement at the receiver (ADR 0110 §2 and its round-2 amendment): the outage judged
/// on the **matched pair** (a FILL frame showing the expected state *and* its KEY of the same
/// timecode with the same paint's alpha patch), dated at the pair's **availability** (the later of
/// the two arrivals), staying matched for `stay` from then on; and each plane's arrival gaps over
/// the same window `[t0, t1 + stay]`, including the open interval from the plane's last arrival to
/// the window end.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunJudgement {
    /// `t1_ns` is the restored pair's availability: `max(FILL arrival, matching KEY arrival)`.
    /// `max_gap_ms`/`gaps_over_100ms` are the FILL plane's over `[t0, t1 + stay]`.
    pub outage: Outage,
    pub key_max_gap_ms: f64,
    pub key_gaps_over_100ms: u32,
    /// The restoring FILL frame's own arrival (≤ `outage.t1_ns`).
    pub t1_fill_ns: Option<u64>,
    /// Its matching KEY frame's arrival (may lead the FILL; never later than `outage.t1_ns`).
    pub t1_key_ns: Option<u64>,
}

/// Arrival gaps of one plane over `[from, to]`: consecutive arrivals (starting from the last
/// arrival at or before `from`, else from `from` itself) **and the open interval from the last
/// arrival to `to`** — a plane that stops and never returns before the window ends is a gap of
/// the rest of the window, not nothing. Returns `(largest gap ms, gaps over 100 ms)`.
pub fn plane_gaps(arrivals: &[u64], from: u64, to: u64) -> (f64, u32) {
    let mut prev = arrivals
        .iter()
        .copied()
        .filter(|t| *t <= from)
        .max()
        .unwrap_or(from);
    let mut max = 0.0f64;
    let mut over = 0u32;
    let mut note = |gap_ns: u64| {
        let ms = gap_ns as f64 / 1e6;
        max = max.max(ms);
        if ms > 100.0 {
            over += 1;
        }
    };
    for &t in arrivals.iter().filter(|t| **t > from && **t <= to) {
        note(t.saturating_sub(prev));
        prev = t;
    }
    note(to.saturating_sub(prev));
    (max, over)
}

/// The longest the restored matched pair may go without progressing inside its stay window: the
/// done-when's existing 100 ms source-gap bound (PLAN §7 M2), applied to the pair as it is to
/// each plane's arrivals (ADR 0110 round-3 amendment). Not a new threshold.
pub const PAIR_PROGRESS_MAX_NS: u64 = 100_000_000;

/// The pair state of one FILL frame (see [`judge_run`]).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pair {
    /// FILL shows `want` and its KEY (same timecode, same paint) has arrived; the keyed picture
    /// exists at the receiver from `ready_ns` = the later of the two arrivals, `key_ns` the KEY's.
    Good { ready_ns: u64, key_ns: u64 },
    /// Wrong state, wrong or stale KEY content, or the KEY is known to be missing (a KEY of a
    /// later timecode has already arrived).
    Bad,
    /// The KEY of this timecode has not arrived yet and no later one has either: not decidable
    /// from the data so far (never a pass).
    Pending,
}

/// Judge one injection from the receiver's FILL and KEY streams: `t0` the injection, `period_ns`
/// the channel period, `stay_ns` how long the restored picture must stay, `want` the probe state.
///
/// A FILL frame's **pair** is good when the FILL shows `want`, a KEY frame with the **same
/// timecode** has arrived and its alpha patch is the **same paint** as the FILL's (`alphaN == b`:
/// the oracle's patch B, because the probe covers patch A in this scene). A stale KEY (the
/// previous paint's content under this timecode), a wrong KEY or a missing KEY is a bad pair; the
/// FILL frame counts as `wrong` in the outage, as a wrong FILL does.
///
/// **t1** is the **availability** of the first fresh good pair after the picture broke: the
/// later of its FILL's and its KEY's arrival. A KEY that arrives after its FILL delays t1 to the
/// KEY's arrival — a future KEY never backdates restoration to the FILL's arrival (re-review
/// round 2, R3). The candidate counts only if **every** FILL frame that arrives from it until
/// `t1 + stay_ns` has a good pair (the stay window is measured from the pair's availability, so
/// a late KEY lengthens, never shortens, what must stay good) and **both** planes have data
/// through the window end; a pair whose KEY has not been seen yet is undecided, not good.
/// Each plane's gaps (> 100 ms rule, unchanged) are measured over `[t0, t1 + stay_ns]`, with the
/// open interval to the window end; not restored: over `[t0, last arrival on either plane]`.
pub fn judge_run(
    fill: &[RxFrame],
    key: &[RxFrame],
    t0: u64,
    period_ns: f64,
    stay_ns: u64,
    want: &Probe,
) -> RunJudgement {
    // The KEY of each timecode (the first one received), as a switcher pairs them (ADR 0094 §3).
    let mut key_by_tc: HashMap<i64, &RxFrame> = HashMap::new();
    for k in key {
        key_by_tc.entry(k.tc).or_insert(k);
    }
    let max_key_tc = key.iter().map(|k| k.tc).max();
    let last_fill = fill.last().map(|f| f.arrival_ns);
    let last_key = key.last().map(|k| k.arrival_ns);
    // The FILL's paint counter is the frame oracle's patch **B** (bottom-right) here: in the
    // S7b scene the probe (layer 50) draws its patch P over the oracle's A at the top-left, so
    // `f.a` decodes the probe's `counter | hash << 16`, never a paint. Pairing on `f.a` made t1
    // unreachable on the wire (kit m1-206 S7b, every restore-judged run "not restored").
    let pair = |f: &RxFrame| -> Pair {
        match key_by_tc.get(&f.tc) {
            Some(k)
                if f.probe.as_ref() == Some(want) && k.alpha_n.is_some() && k.alpha_n == f.b =>
            {
                Pair::Good {
                    ready_ns: f.arrival_ns.max(k.arrival_ns),
                    key_ns: k.arrival_ns,
                }
            }
            Some(_) => Pair::Bad,
            None if max_key_tc.is_some_and(|m| m > f.tc) => Pair::Bad,
            None => Pair::Pending,
        }
    };
    let fill_arrivals: Vec<u64> = fill.iter().map(|f| f.arrival_ns).collect();
    let key_arrivals: Vec<u64> = key.iter().map(|k| k.arrival_ns).collect();
    let gaps_to = |end: u64| {
        let (fmax, fover) = plane_gaps(&fill_arrivals, t0, end);
        let (kmax, kover) = plane_gaps(&key_arrivals, t0, end);
        (fmax, fover, kmax, kover)
    };
    let mut j = RunJudgement::default();
    let Some(i0) = fill.iter().position(|f| f.arrival_ns >= t0) else {
        return j;
    };
    // The candidate at `i` (available at `t1`) stays (ADR 0110 round-3 amendment): both planes
    // have data through the window end; every FILL frame arriving from `i` until the window end
    // has a good pair whose paint repeats the previous FILL's (a held frame) or continues it
    // (`p < n <= p + 4`, the continuity the break is detected with), never backwards; and the
    // matched picture **progresses chronologically**: from `t1` to the window end there is no
    // stretch over the done-when's 100 ms without a fresh, continuing pair becoming *available*
    // (its later plane arriving) inside the window. A pair that only becomes available after the
    // window end never counts towards it, so later KEY arrivals cannot certify a stay during which
    // only stale or absent KEY was present; frozen and backwards pictures never progress.
    let stays = |i: usize, t1: u64| -> bool {
        let until = t1 + stay_ns;
        let enough = |last: Option<u64>| last.is_some_and(|l| l as f64 >= until as f64 - period_ns);
        if !enough(last_fill) || !enough(last_key) {
            return false; // not enough data (yet) on one of the planes
        }
        let mut paint = fill[i].b;
        let mut progress = vec![t1];
        for f in fill[i + 1..].iter().take_while(|f| f.arrival_ns <= until) {
            let Pair::Good { ready_ns, .. } = pair(f) else {
                return false; // a bad or undecided pair inside the stay
            };
            match (paint, f.b) {
                (Some(p), Some(n)) if n == p => {} // held: tolerated, bounded below
                (Some(p), Some(n)) if n > p && n <= p + 4 => {
                    paint = Some(n);
                    if ready_ns <= until {
                        progress.push(ready_ns);
                    }
                }
                _ => return false, // backwards, a jump, or no paint
            }
        }
        progress.sort_unstable();
        let mut last = t1;
        for t in progress {
            if t.saturating_sub(last) > PAIR_PROGRESS_MAX_NS {
                return false;
            }
            last = last.max(t);
        }
        until.saturating_sub(last) <= PAIR_PROGRESS_MAX_NS
    };
    let mut prev = fill[..i0].iter().rev().find_map(|f| f.b);
    let mut broken = false;
    let o = &mut j.outage;
    let mut restored = None;
    for (i, f) in fill.iter().enumerate().skip(i0) {
        let fresh = f.b.is_some() && f.b != prev;
        let cont = matches!((prev, f.b), (Some(p), Some(n)) if n > p && n <= p + 4);
        let p = pair(f);
        let ok = matches!(p, Pair::Good { .. });
        if !broken && !(fresh && cont && ok) {
            broken = true;
        }
        if let Pair::Good { ready_ns, key_ns } = p
            && broken
            && fresh
            && stays(i, ready_ns)
        {
            restored = Some((ready_ns, f.arrival_ns, key_ns));
            break;
        }
        if !fresh {
            o.held += 1;
        } else if !ok {
            o.wrong += 1;
        }
        if f.b.is_some() {
            prev = f.b;
        }
    }
    j.outage.seamless = !broken;
    let end = match restored {
        Some((t1, fill_ns, key_ns)) => {
            j.outage.t1_ns = Some(t1);
            j.t1_fill_ns = Some(fill_ns);
            j.t1_key_ns = Some(key_ns);
            t1 + stay_ns
        }
        None => last_fill.max(last_key).unwrap_or(t0).max(t0),
    };
    let (fmax, fover, kmax, kover) = gaps_to(end);
    j.outage.max_gap_ms = fmax;
    j.outage.gaps_over_100ms = fover;
    j.key_max_gap_ms = kmax;
    j.key_gaps_over_100ms = kover;
    j
}

/// What the series verdict reads per run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunRecord {
    pub error: bool,
    pub outage_ms: Option<f64>,
    pub fill_gaps_over_100ms: u32,
    pub key_gaps_over_100ms: u32,
}

impl RunRecord {
    fn of(r: &RunResult) -> RunRecord {
        RunRecord {
            error: r.error.is_some(),
            outage_ms: r.outage_ms,
            fill_gaps_over_100ms: r.outage.gaps_over_100ms,
            key_gaps_over_100ms: r.key_gaps_over_100ms,
        }
    }
}

/// The series verdict over the runs' records (ADR 0110 §2): `pass` under `--reference` when every
/// run is clean, within the fail line, present, and — for the kinds with the done-when's source-gap
/// rule — no run saw a gap over 100 ms on **either required plane** (FILL or KEY). Returns the
/// verdict and how many runs had such a gap. The fail lines and their texts are unchanged.
pub fn series_verdict(
    line: Option<f64>,
    gap_rule: bool,
    reference: bool,
    runs: usize,
    records: &[RunRecord],
) -> (String, usize) {
    let outages: Vec<f64> = records.iter().filter_map(|r| r.outage_ms).collect();
    let within = line.map(|l| outages.iter().filter(|o| **o <= l).count());
    let clean = records.iter().all(|r| !r.error);
    let gaps = records
        .iter()
        .filter(|r| r.fill_gaps_over_100ms > 0 || r.key_gaps_over_100ms > 0)
        .count();
    let verdict = match (line.is_some() || gap_rule, reference) {
        (false, _) => "recorded (no fail line)".to_owned(),
        (true, false) => "provisional (not reference hardware; not a pass)".to_owned(),
        (true, true) => {
            let within_ok = line.is_none() || within == Some(runs);
            if clean && within_ok && records.len() == runs && (!gap_rule || gaps == 0) {
                "pass".to_owned()
            } else {
                "FAIL".to_owned()
            }
        }
    };
    (verdict, gaps)
}

/// One injection of an S7a kind, measured at the receiver.
pub fn run_once(ch: &mut Channel, kind: Kind) -> RunResult {
    let mut r = RunResult::default();
    let before = ch.sup();
    let n = before["records"].as_array().map_or(0, Vec::len);
    r.indicator = before["standbyIndicator"].as_str().unwrap_or("").to_owned();
    r.eligibility = before["standbyEligibility"].clone();
    let s7a::Injected {
        t0,
        stopped,
        interrupted,
    } = match s7a::inject(&ch.target(), kind) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    // A mid-intro kind's `play` is judged by S7a (ADR 0079); here the request only has to end.
    let play = interrupted.map(|i| i.play);
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut rec = Value::Null;
    while Instant::now() < deadline {
        ch.rx.pump();
        let v = ch.sup();
        if let Some(x) = v["records"].as_array().and_then(|a| a.get(n)) {
            rec = x.clone();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if let Some(pid) = stopped {
        let _ = s7a::signal(pid, "-KILL");
    }
    if let Some(p) = play {
        let _ = p.join();
    }
    if rec.is_null() {
        r.error = Some(format!("no {} record within 20 s", kind.record()));
        return r;
    }
    if rec["kind"] != kind.record() {
        r.error = Some(format!("expected a {} record, got {rec}", kind.record()));
    }
    r.path = rec["path"].as_str().map(str::to_owned);
    r.detected_ms = rec["detectedNs"]
        .as_u64()
        .map(|d| (d as f64 - t0 as f64) / 1e6);
    if kind.scene() == Scene::Static {
        return r;
    }
    let j = restore_at_receiver(ch, t0, Duration::from_secs(15));
    r.rx = rx_excerpt(
        &ch.rx.fill,
        &ch.rx.key,
        t0,
        j.outage.t1_ns,
        STAY.as_nanos() as u64,
    );
    r.key_max_gap_ms = j.key_max_gap_ms;
    r.key_gaps_over_100ms = j.key_gaps_over_100ms;
    let ms = |t: u64| (t as f64 - t0 as f64) / 1e6;
    r.t1_fill_ms = j.t1_fill_ns.map(ms);
    r.t1_key_ms = j.t1_key_ns.map(ms);
    r.outage = j.outage;
    match r.outage.t1_ns {
        Some(t1) => r.outage_ms = Some((t1 as f64 - t0 as f64) / 1e6),
        None => {
            r.error.get_or_insert(NOT_RESTORED.into());
        }
    }
    r
}

/// The run error when [`judge_run`] found no restored pair (the offline re-judge reads it).
const NOT_RESTORED: &str = "the picture was not restored at the receiver within 15 s";

/// Pump the receiver and judge the injection at `t0` with [`judge_run`] until the pair is
/// restored (both planes, the 2 s stay included) or `limit` passes; the last judgement.
fn restore_at_receiver(ch: &mut Channel, t0: u64, limit: Duration) -> RunJudgement {
    let want = expected();
    let period = period_ns();
    let t_end = Instant::now() + limit;
    let mut j = RunJudgement::default();
    while Instant::now() < t_end {
        ch.until_arrival(now_ns(), Duration::from_millis(500));
        j = judge_run(
            &ch.rx.fill,
            &ch.rx.key,
            t0,
            period,
            STAY.as_nanos() as u64,
            &want,
        );
        if j.outage.t1_ns.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    j
}

/// Seconds of receiver data kept before `t0` (FILL) in a run's excerpt; KEY keeps one more on
/// each side so a leading or late KEY of a kept FILL is in it too.
const EXCERPT_BEFORE_NS: u64 = 500_000_000;
const EXCERPT_AFTER_NS: u64 = 1_000_000_000;

/// The receiver's frames around one judged injection, enough to re-run [`judge_run`] offline
/// (`noplayout-conformance s7b-rejudge`): FILL from `t0 − 0.5 s` (or the last arrival at or before
/// `t0`, if earlier) to `end`, KEY from one more second before that to `end + 1 s` plus the first
/// KEY of any kept FILL's timecode that arrived later still; `end` is
/// `t1 + stay + 1 s`, or the last arrival when not restored. Compact rows: FILL
/// `[arrivalNs, tc, a, b, [counter, hash, step] | null]`, KEY `[arrivalNs, tc, alphaN]`. The
/// stream carries no names or addresses (decoded patches, timecodes and monotonic times only).
pub fn rx_excerpt(
    fill: &[RxFrame],
    key: &[RxFrame],
    t0: u64,
    t1: Option<u64>,
    stay_ns: u64,
) -> Value {
    let last_before = |v: &[RxFrame]| {
        v.iter()
            .rev()
            .find(|f| f.arrival_ns <= t0)
            .map_or(t0, |f| f.arrival_ns)
    };
    let from_f = last_before(fill).min(t0.saturating_sub(EXCERPT_BEFORE_NS));
    let from_k = last_before(key)
        .min(from_f)
        .saturating_sub(EXCERPT_AFTER_NS);
    let last = fill
        .last()
        .map(|f| f.arrival_ns)
        .max(key.last().map(|k| k.arrival_ns))
        .unwrap_or(t0);
    let end = t1.map_or(last, |t| t + stay_ns + EXCERPT_AFTER_NS);
    let fill_rows: Vec<Value> = fill
        .iter()
        .filter(|f| f.arrival_ns >= from_f && f.arrival_ns <= end)
        .map(|f| {
            json!([
                f.arrival_ns,
                f.tc,
                f.a,
                f.b,
                f.probe.map(|p| json!([p.counter, p.hash, p.step]))
            ])
        })
        .collect();
    // KEY in the time window, plus the first KEY of every kept FILL's timecode wherever it
    // arrived: a KEY lagging its FILL by more than the margin still re-judges as it was judged.
    let fill_tcs: std::collections::HashSet<i64> = fill
        .iter()
        .filter(|f| f.arrival_ns >= from_f && f.arrival_ns <= end)
        .map(|f| f.tc)
        .collect();
    let in_window = |k: &RxFrame| k.arrival_ns >= from_k && k.arrival_ns <= end + EXCERPT_AFTER_NS;
    let mut first_of_tc = std::collections::HashSet::new();
    let key_rows: Vec<Value> = key
        .iter()
        .filter(|k| {
            let first = fill_tcs.contains(&k.tc) && first_of_tc.insert(k.tc);
            in_window(k) || (first && k.arrival_ns > end + EXCERPT_AFTER_NS)
        })
        .map(|k| json!([k.arrival_ns, k.tc, k.alpha_n]))
        .collect();
    json!({"t0Ns": t0, "fill": fill_rows, "key": key_rows})
}

/// The FILL and KEY frames and `t0` of a run's [`rx_excerpt`]; `None` when absent or malformed.
pub fn rx_from_excerpt(v: &Value) -> Option<(Vec<RxFrame>, Vec<RxFrame>, u64)> {
    let t0 = v["t0Ns"].as_u64()?;
    let u32_at = |r: &Value, i: usize| r[i].as_u64().map(|n| n as u32);
    let fill = v["fill"]
        .as_array()?
        .iter()
        .map(|r| {
            let probe = match &r[4] {
                Value::Array(p) => Some(Probe {
                    counter: p.first()?.as_u64()? as u16,
                    hash: p.get(1)?.as_u64()? as u32,
                    step: p.get(2).and_then(Value::as_u64).map(|s| s as u8),
                }),
                _ => None,
            };
            Some(RxFrame {
                plane: "fill".into(),
                arrival_ns: r[0].as_u64()?,
                tc: r[1].as_i64()?,
                a: u32_at(r, 2),
                b: u32_at(r, 3),
                probe,
                alpha_n: None,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let key = v["key"]
        .as_array()?
        .iter()
        .map(|r| {
            Some(RxFrame {
                plane: "key".into(),
                arrival_ns: r[0].as_u64()?,
                tc: r[1].as_i64()?,
                a: None,
                b: None,
                probe: None,
                alpha_n: u32_at(r, 2),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some((fill, key, t0))
}

/// `runs` injections of one kind on a fresh engine, judged at the receiver.
pub fn series(p: &Paths, kind: Kind, runs: usize, port: u16, reference: bool) -> Value {
    let mut rows = Vec::new();
    let mut results: Vec<RunResult> = Vec::new();
    let mut setup_error = None;
    match Channel::start(
        p,
        &format!("s7b-{}", kind.label()),
        port,
        kind.standby(),
        vec![],
    ) {
        Err(e) => setup_error = Some(e),
        Ok(mut ch) => {
            if let Err(e) = on_air(&ch, p, kind.scene()) {
                setup_error = Some(e);
            } else {
                let mut last = None;
                for i in 0..runs {
                    if let Err(e) = ready_for(&mut ch, kind, last) {
                        setup_error = Some(e);
                        break;
                    }
                    let r = run_once(&mut ch, kind);
                    last = Some(Instant::now());
                    eprintln!(
                        "s7b: {} run {}/{runs}: detected {:?} ms, outage at the receiver {:?} ms, max gap {:.0} ms, path {:?}{}",
                        kind.label(),
                        i + 1,
                        r.detected_ms.map(|x| x.round()),
                        r.outage_ms.map(|x| x.round()),
                        r.outage.max_gap_ms,
                        r.path,
                        r.error
                            .as_deref()
                            .map(|e| format!(", {e}"))
                            .unwrap_or_default()
                    );
                    rows.push(r.json(i + 1));
                    results.push(r);
                }
            }
            let _ = ch.stop();
        }
    }
    let outages: Vec<f64> = results.iter().filter_map(|r| r.outage_ms).collect();
    let detections: Vec<f64> = results.iter().filter_map(|r| r.detected_ms).collect();
    let line = kind.fail_line_ms();
    let within = line.map(|l| outages.iter().filter(|o| **o <= l).count());
    // The done-when: no source gap > 100 ms at the receiver for K1–K4.
    let gap_rule = gap_rule(kind);
    let records: Vec<RunRecord> = results.iter().map(RunRecord::of).collect();
    let (verdict, gaps) = series_verdict(line, gap_rule, reference, runs, &records);
    json!({
        "kind": kind.label(),
        "standby": kind.standby(),
        "runsWanted": runs,
        "runs": rows,
        "setupError": setup_error,
        "summary": {
            "runs": results.len(),
            "errors": results.iter().filter(|r| r.error.is_some()).count(),
            "restored": outages.len(),
            "outageMs": {"p50": pct(&outages, 50.0), "p95": pct(&outages, 95.0), "max": pct(&outages, 100.0)},
            "detectionMs": {"p50": pct(&detections, 50.0), "max": pct(&detections, 100.0)},
            "heldFramesMax": results.iter().map(|r| r.outage.held).max(),
            "maxGapMs": results.iter().map(|r| r.outage.max_gap_ms).fold(0.0, f64::max),
            "keyMaxGapMs": results.iter().map(|r| r.key_max_gap_ms).fold(0.0, f64::max),
            "runsWithGapsOver100ms": gaps,
            "sourceGapRule": if gap_rule { "no arrival gap > 100 ms on FILL or KEY (PLAN §7 M2 done-when; ADR 0110)" } else { "none" },
            "paths": results.iter().filter_map(|r| r.path.clone()).collect::<Vec<_>>(),
            "failLineMs": line,
            "withinFailLine": within,
            "verdict": verdict,
        }
    })
}

/// The kinds with the done-when's source-gap rule (no gap > 100 ms at the receiver, K1–K4).
fn gap_rule(kind: Kind) -> bool {
    matches!(kind, Kind::K1 | Kind::K2 | Kind::K2g | Kind::K3a | Kind::K4)
}

/// `noplayout-conformance s7b-rejudge FILE`: re-run [`judge_run`] and [`series_verdict`] on every
/// run's receiver excerpt ([`rx_excerpt`]) in an S7b results JSON (`s7b.json`, or any document
/// with an `s7b` object), independently of the recorded summary. Results written before the
/// excerpt existed cannot be re-judged and are refused (never passed). Returns the report and
/// whether every re-judged series is not `FAIL`, every K5 stuck/K6 picture restores on the pair,
/// and every run had its excerpt.
pub fn rejudge(doc: &Value) -> Result<(Value, bool), String> {
    rejudge_with(doc, &expected())
}

/// [`rejudge`] against the probe state `want` (the tests' synthetic state).
fn rejudge_with(doc: &Value, want: &Probe) -> Result<(Value, bool), String> {
    let s = if doc["s7b"].is_object() {
        &doc["s7b"]
    } else {
        doc
    };
    let (Some(period), Some(stay)) = (
        s["judge"]["periodNs"].as_f64(),
        s["judge"]["stayNs"].as_u64(),
    ) else {
        return Err("no judge.periodNs/stayNs: these results predate the receiver excerpt (ADR 0110 round-2 amendment) and cannot be re-judged".into());
    };
    let reference = s["reference"].as_bool().unwrap_or(false);
    let ms = |t: u64, t0: u64| (t as f64 - t0 as f64) / 1e6;
    let mut ok = true;
    let mut kinds = Vec::new();
    for k in s["kinds"].as_array().into_iter().flatten() {
        let label = k["kind"].as_str().unwrap_or("");
        let kind = Kind::parse(label).ok_or(format!("unknown kind {label:?}"))?;
        let runs_wanted = k["runsWanted"].as_u64().unwrap_or(0) as usize;
        let mut records = Vec::new();
        let mut rows = Vec::new();
        let mut missing = 0usize;
        for run in k["runs"].as_array().into_iter().flatten() {
            let harness_error = run["error"].as_str().filter(|e| *e != NOT_RESTORED);
            if kind.scene() == Scene::Static {
                // No restore is judged on the static scene; the record is the run's own.
                records.push(RunRecord {
                    error: harness_error.is_some(),
                    ..RunRecord::default()
                });
                continue;
            }
            let Some((fill, key, t0)) = rx_from_excerpt(&run["rx"]) else {
                missing += 1;
                records.push(RunRecord {
                    error: true,
                    ..RunRecord::default()
                });
                rows.push(
                    json!({"run": run["run"], "error": "no receiver excerpt: cannot re-judge"}),
                );
                continue;
            };
            let j = judge_run(&fill, &key, t0, period, stay, want);
            let outage_ms = j.outage.t1_ns.map(|t| ms(t, t0));
            let recorded = run["outageMs"].as_f64();
            let agrees = match (outage_ms, recorded) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-6,
                (None, None) => true,
                _ => false,
            } && run["gapsOver100ms"].as_u64()
                == Some(u64::from(j.outage.gaps_over_100ms))
                && run["keyGapsOver100ms"].as_u64() == Some(u64::from(j.key_gaps_over_100ms));
            records.push(RunRecord {
                error: harness_error.is_some() || outage_ms.is_none(),
                outage_ms,
                fill_gaps_over_100ms: j.outage.gaps_over_100ms,
                key_gaps_over_100ms: j.key_gaps_over_100ms,
            });
            rows.push(json!({
                "run": run["run"],
                "outageMs": outage_ms,
                "recordedOutageMs": recorded,
                "t1FillMs": j.t1_fill_ns.map(|t| ms(t, t0)),
                "t1KeyMs": j.t1_key_ns.map(|t| ms(t, t0)),
                "gapsOver100ms": j.outage.gaps_over_100ms,
                "keyGapsOver100ms": j.key_gaps_over_100ms,
                "harnessError": harness_error,
                "agreesWithRecord": agrees,
            }));
        }
        let (verdict, gaps) = series_verdict(
            kind.fail_line_ms(),
            gap_rule(kind),
            reference,
            runs_wanted,
            &records,
        );
        if verdict == "FAIL" || missing > 0 || !k["setupError"].is_null() {
            ok = false;
        }
        kinds.push(json!({
            "kind": label,
            "recordedVerdict": k["summary"]["verdict"],
            "verdict": verdict,
            "runsWithGapsOver100ms": gaps,
            "runsWithoutExcerpt": missing,
            "runs": rows,
        }));
    }
    // K5 stuck and K6: the picture must restore on the pair (their only restore judgement).
    let mut cases = Vec::new();
    let k5 = s["k5"].as_array().into_iter().flatten();
    for c in k5
        .chain(std::iter::once(&s["k6"]))
        .filter(|c| c.is_object())
    {
        // The re-judge only ever adds failures: a case's recorded failures (setup, path,
        // gaps) stand whatever the restore re-judge finds.
        if c["failures"].as_array().is_some_and(|f| !f.is_empty()) {
            ok = false;
        }
        let name = c["case"].as_str().unwrap_or("");
        if !(name.starts_with("K5 stuck") || name.starts_with("K6")) {
            continue;
        }
        let restored = match rx_from_excerpt(&c["info"]["rx"]) {
            Some((fill, key, t0)) => {
                let j = judge_run(&fill, &key, t0, period, stay, want);
                json!({"case": name, "outageMs": j.outage.t1_ns.map(|t| ms(t, t0)), "recordedOutageMs": c["info"]["outageMs"], "restored": j.outage.t1_ns.is_some()})
            }
            None => {
                json!({"case": name, "error": "no receiver excerpt: cannot re-judge", "restored": false})
            }
        };
        if restored["restored"] != true {
            ok = false;
        }
        cases.push(restored);
    }
    Ok((
        json!({"s7bRejudge": {"reference": reference, "periodNs": period, "stayNs": stay, "kinds": kinds, "cases": cases, "pass": ok}}),
        ok,
    ))
}

/// Frames of `plane` after `from` with the first arrival after a gap longer than `gap_ns`:
/// `(last before the gap, first after)`.
fn gap_after(frames: &[RxFrame], from: u64, gap_ns: u64) -> Option<(u64, u64)> {
    let mut prev: Option<u64> = None;
    for f in frames.iter().filter(|f| f.arrival_ns >= from) {
        if let Some(p) = prev
            && f.arrival_ns.saturating_sub(p) > gap_ns
        {
            return Some((p, f.arrival_ns));
        }
        prev = Some(f.arrival_ns);
    }
    None
}

/// The engine log's lines naming a sender stall or recycle, for the report.
fn log_lines(e: &Engine, needles: &[&str]) -> Vec<String> {
    let text = std::fs::read(&e.log).unwrap_or_default();
    String::from_utf8_lossy(&text)
        .lines()
        .filter(|l| needles.iter().any(|n| l.contains(n)))
        .map(|l| l.chars().take(240).collect())
        .collect()
}

/// Health's NDI sender rows (`channels[0].ndi.senders`) right now.
fn sender_rows(e: &Engine) -> Value {
    noplayout_core::client::get_health(e.port(), Duration::from_secs(2))
        .ok()
        .and_then(|h| serde_json::to_value(&h.channels).ok())
        .and_then(|c| c.get(0).cloned())
        .map(|c| c["ndi"]["senders"].clone())
        .unwrap_or(Value::Null)
}

/// K5 slow: the FILL sender blocked 300 ms (injection 8 on `NdiSink`), seen at the receiver.
pub fn k5_slow(p: &Paths, fault_exe: &Path, port: u16) -> Value {
    let mut info = json!({});
    let mut failures = Vec::new();
    let r = (|| -> Result<(), String> {
        let env = vec![
            (
                "NOPLAYOUT_OUTPUT".into(),
                fault_exe.to_string_lossy().into_owned(),
            ),
            (
                "NOPLAYOUT_FAULT_INJECT".into(),
                format!("block-fill@{K5_SLOT}:300"),
            ),
        ];
        let mut ch = Channel::start(p, "s7b-k5-slow", port, true, env)?;
        on_air(&ch, p, Scene::OnAir)?;
        ready_for(&mut ch, Kind::K1, None)?;
        let from = now_ns();
        // Watch for the FILL gap (and Health's `slow` row) for up to 60 s.
        let t_end = Instant::now() + Duration::from_secs(60);
        let mut slow_seen = false;
        let mut gap = None;
        while Instant::now() < t_end {
            ch.rx.pump();
            if let Some(rows) = sender_rows(&ch.e).as_array()
                && rows.iter().any(|r| r["state"] == "slow")
            {
                slow_seen = true;
            }
            gap = gap_after(&ch.rx.fill, from, 150_000_000);
            if gap.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let Some((before, after)) = gap else {
            failures
                .push("K5 slow: no FILL gap > 150 ms within 60 s (did the injection fire?)".into());
            info = json!({"engineLog": log_lines(&ch.e, &["fault-inject", "SenderStall", "SenderStuck"])});
            return ch.stop();
        };
        // Let the picture settle, then judge the window.
        ch.until_arrival(after + 2_000_000_000, Duration::from_secs(5));
        let key_gap = max_gap(&ch.rx.key, before, after + 500_000_000);
        let fill_gap_ms = (after - before) as f64 / 1e6;
        let unpaired_keys = ch
            .rx
            .key
            .iter()
            .filter(|k| k.arrival_ns > before && k.arrival_ns < after)
            .count();
        let log = log_lines(
            &ch.e,
            &["fault-inject", "SenderStall", "SenderStuck", "recycl"],
        );
        let recycles = ch.sup()["outputRecycles"].as_u64().unwrap_or(0);
        if !log.iter().any(|l| l.contains("SenderStall")) {
            failures.push("K5 slow: no SenderStall in the engine log".into());
        }
        if log.iter().any(|l| l.contains("SenderStuck")) || recycles > 0 {
            failures.push(format!(
                "K5 slow: a 300 ms block must not recycle (recycles {recycles})"
            ));
        }
        if fill_gap_ms < 250.0 || fill_gap_ms > 1500.0 {
            failures.push(format!(
                "K5 slow: FILL gap {fill_gap_ms:.0} ms, expected about 300 ms"
            ));
        }
        if key_gap > 100.0 {
            failures.push(format!(
                "K5 slow: the KEY plane stalled too ({key_gap:.0} ms gap)"
            ));
        }
        info = json!({
            "fillGapMs": fill_gap_ms,
            "keyMaxGapMs": key_gap,
            "keyFramesDuringFillGap": unpaired_keys,
            "healthShowedSlow": slow_seen,
            "outputRecycles": recycles,
            "engineLog": log,
            "note": "t0 for this case is the last FILL arrival before the gap (the block starts right after that frame's submit); the slow state lasts 300 ms so Health's 1 Hz row may miss it",
        });
        ch.stop()
    })();
    if let Err(e) = r {
        failures.push(e);
    }
    json!({"case": "K5 slow (block-fill 300 ms)", "failures": failures, "info": info})
}

/// The informational same-name second sender (PLAN §5.4): created from this process while the
/// engine's KEY sender is wedged; what the SDK did, and whether a receiver could see it.
fn second_sender(rt: &noplayout_ndi::GraftonRuntime, name: &str) -> Value {
    use noplayout_ndi::{Frame, PixelFormat, Runtime, SenderConfig};
    let cfg = SenderConfig {
        name: name.to_owned(),
        rate_num: 60000,
        rate_den: 1001,
    };
    let t0 = Instant::now();
    let mut sender = match rt.create_sender(&cfg) {
        Ok(s) => s,
        Err(e) => {
            return json!({"created": false, "error": e.to_string(), "createMs": t0.elapsed().as_secs_f64() * 1e3});
        }
    };
    let create_ms = t0.elapsed().as_secs_f64() * 1e3;
    let mut submitted = 0u32;
    let mut submit_error = None;
    let mut spare: Vec<Frame> = Vec::new();
    for k in 0..45u64 {
        let mut f = spare
            .pop()
            .unwrap_or_else(|| Frame::new(320, 180, PixelFormat::Bgrx, &cfg));
        f.data.fill(128);
        f.timecode_100ns = k as i64; // a distinctive, tiny timecode the receiver stream shows
        match sender.submit(f) {
            Ok(back) => {
                submitted += 1;
                if let Some(b) = back {
                    spare.push(b);
                }
            }
            Err(e) => {
                submit_error = Some(e.to_string());
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(17));
    }
    let connections = sender.connection_count().ok();
    sender.reclaim();
    json!({
        "created": true,
        "createMs": create_ms,
        "submitted": submitted,
        "submitError": submit_error,
        "connectionsAfter750ms": connections,
    })
}

/// K5 stuck: the KEY sender blocked 3 s → `SenderStuck` → output recycle; outage and reconnect
/// measured at the receiver; plus the informational same-name second sender.
pub fn k5_stuck(p: &Paths, fault_exe: &Path, port: u16, try_second_sender: bool) -> Value {
    let mut info = json!({});
    let mut failures = Vec::new();
    let r = (|| -> Result<(), String> {
        let env = vec![
            (
                "NOPLAYOUT_OUTPUT".into(),
                fault_exe.to_string_lossy().into_owned(),
            ),
            (
                "NOPLAYOUT_FAULT_INJECT".into(),
                format!("block-key@{K5_SLOT}:3000"),
            ),
        ];
        let mut ch = Channel::start(p, "s7b-k5-stuck", port, true, env)?;
        on_air(&ch, p, Scene::OnAir)?;
        ready_for(&mut ch, Kind::K1, None)?;
        let before = ch.sup();
        let gen0 = before["outputGeneration"].as_u64().unwrap_or(0);
        let n_rec = before["records"].as_array().map_or(0, Vec::len);
        let from = now_ns();
        // Wait for the KEY gap to open (the block), ≤ 60 s.
        let t_end = Instant::now() + Duration::from_secs(60);
        let mut t0 = None;
        while Instant::now() < t_end {
            ch.rx.pump();
            let last_key = ch.rx.key.last().map(|k| k.arrival_ns);
            if let Some(lk) = last_key
                && lk >= from
                && now_ns().saturating_sub(lk) > 400_000_000
                && ch
                    .rx
                    .fill
                    .last()
                    .is_some_and(|f| f.arrival_ns > lk + 300_000_000)
            {
                t0 = Some(lk);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let Some(t0) = t0 else {
            failures.push(
                "K5 stuck: the KEY plane never stopped within 60 s (did the injection fire?)"
                    .into(),
            );
            info = json!({"engineLog": log_lines(&ch.e, &["fault-inject", "SenderStall", "SenderStuck", "recycl"])});
            return ch.stop();
        };
        let second = if try_second_sender {
            match noplayout_ndi::Grafton::new().detect_runtime() {
                Ok(rt) => second_sender(&rt, &format!("{} KEY", ch.name)),
                Err(m) => json!({"skipped": noplayout_ndi::skipped_line(&m)}),
            }
        } else {
            json!("not tried")
        };
        // The recycle record, then the restored picture at the receiver.
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut rec = Value::Null;
        while Instant::now() < deadline {
            ch.rx.pump();
            let v = ch.sup();
            if let Some(x) = v["records"].as_array().and_then(|a| a.get(n_rec)) {
                rec = x.clone();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if rec.is_null() {
            failures.push("K5 stuck: no recovery record within 20 s of the KEY gap".into());
        } else if rec["kind"] != "K5" || rec["path"] != "output" {
            failures.push(format!("K5 stuck: expected a K5/output record, got {rec}"));
        }
        let detected_ms = rec["detectedNs"]
            .as_u64()
            .map(|d| (d as f64 - t0 as f64) / 1e6);
        // The restored *keyed* picture, judged on the matched pair like the kinds (ADR 0110
        // round-2 amendment: the shared `judge_run`, not a FILL-only t1).
        let j = restore_at_receiver(&mut ch, t0, Duration::from_secs(25));
        let outage = j.outage.clone();
        let fill_gap = gap_after(&ch.rx.fill, t0.saturating_sub(1_000_000_000), 500_000_000);
        let key_gap = gap_after(&ch.rx.key, t0.saturating_sub(1_000_000_000), 500_000_000);
        let after = ch.sup();
        let gen1 = after["outputGeneration"].as_u64().unwrap_or(0);
        if gen1 != gen0 + 1 {
            failures.push(format!(
                "K5 stuck: expected one output recycle (generation {gen0} → {gen1})"
            ));
        }
        if outage.t1_ns.is_none() {
            failures
                .push("K5 stuck: the picture was not restored at the receiver within 25 s".into());
        }
        let events: Vec<Value> = ch
            .rx
            .events
            .iter()
            .filter(|e| e.at_ns >= t0.saturating_sub(1_000_000_000))
            .map(|e| json!({"plane": e.plane, "connected": e.connected, "msAfterT0": (e.at_ns as f64 - t0 as f64) / 1e6}))
            .collect();
        let ms = |t: u64| (t as f64 - t0 as f64) / 1e6;
        info = json!({
            "t0": "arrival of the last KEY frame before the block (the hook fires right after that frame's submit)",
            "detectedMs": detected_ms,
            "record": rec,
            "outageMs": outage.t1_ns.map(ms),
            "heldFrames": outage.held,
            "wrongFrames": outage.wrong,
            "maxGapMs": outage.max_gap_ms,
            "gapsOver100ms": outage.gaps_over_100ms,
            "keyMaxGapMs": j.key_max_gap_ms,
            "keyGapsOver100ms": j.key_gaps_over_100ms,
            "t1FillMs": j.t1_fill_ns.map(ms),
            "t1KeyMs": j.t1_key_ns.map(ms),
            "rx": rx_excerpt(&ch.rx.fill, &ch.rx.key, t0, outage.t1_ns, STAY.as_nanos() as u64),
            "fillGap": fill_gap.map(|(b, a)| json!({"lastBeforeMs": ms(b), "firstAfterMs": ms(a), "gapMs": (a - b) as f64 / 1e6})),
            "keyGap": key_gap.map(|(b, a)| json!({"lastBeforeMs": ms(b), "firstAfterMs": ms(a), "gapMs": (a - b) as f64 / 1e6})),
            "receiverEvents": events,
            "outputGeneration": [gen0, gen1],
            "secondSenderSameName": second,
            "engineLog": log_lines(&ch.e, &["fault-inject", "SenderStall", "SenderStuck", "recycl", "K5"]),
        });
        ch.stop()
    })();
    if let Err(e) = r {
        failures.push(e);
    }
    json!({"case": "K5 stuck (block-key 3 s → output recycle)", "failures": failures, "info": info})
}

/// K6: the output process killed; outage and reconnect at the receiver.
pub fn k6(p: &Paths, port: u16) -> Value {
    let mut info = json!({});
    let mut failures = Vec::new();
    let r = (|| -> Result<(), String> {
        let mut ch = Channel::start(p, "s7b-k6", port, true, vec![])?;
        on_air(&ch, p, Scene::OnAir)?;
        ready_for(&mut ch, Kind::K1, None)?;
        let before = ch.sup();
        let gen0 = before["outputGeneration"].as_u64().unwrap_or(0);
        let n_rec = before["records"].as_array().map_or(0, Vec::len);
        let t0 = now_ns();
        ch.e.ctl(&["kill-output"])?;
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut rec = Value::Null;
        while Instant::now() < deadline {
            ch.rx.pump();
            let v = ch.sup();
            if let Some(x) = v["records"].as_array().and_then(|a| a.get(n_rec)) {
                rec = x.clone();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if rec.is_null() {
            failures.push("K6: no recovery record within 20 s".into());
        } else if rec["kind"] != "K6" || rec["path"] != "output" {
            failures.push(format!("K6: expected a K6/output record, got {rec}"));
        }
        let detected_ms = rec["detectedNs"]
            .as_u64()
            .map(|d| (d as f64 - t0 as f64) / 1e6);
        let j = restore_at_receiver(&mut ch, t0, Duration::from_secs(25));
        let outage = j.outage.clone();
        let fill_gap = gap_after(&ch.rx.fill, t0.saturating_sub(1_000_000_000), 200_000_000);
        let key_gap = gap_after(&ch.rx.key, t0.saturating_sub(1_000_000_000), 200_000_000);
        let after = ch.sup();
        let gen1 = after["outputGeneration"].as_u64().unwrap_or(0);
        if gen1 != gen0 + 1 {
            failures.push(format!(
                "K6: expected one output respawn (generation {gen0} → {gen1})"
            ));
        }
        if outage.t1_ns.is_none() {
            failures.push("K6: the picture was not restored at the receiver within 25 s".into());
        }
        if after["activeInc"] != before["activeInc"] {
            failures.push("K6: the renderers must be untouched by an output respawn".into());
        }
        let ms = |t: u64| (t as f64 - t0 as f64) / 1e6;
        let events: Vec<Value> = ch
            .rx
            .events
            .iter()
            .filter(|e| e.at_ns >= t0.saturating_sub(1_000_000_000))
            .map(|e| json!({"plane": e.plane, "connected": e.connected, "msAfterT0": ms(e.at_ns)}))
            .collect();
        info = json!({
            "t0": "harness monotonic reading before the kill-output request",
            "detectedMs": detected_ms,
            "record": rec,
            "outageMs": outage.t1_ns.map(ms),
            "heldFrames": outage.held,
            "wrongFrames": outage.wrong,
            "maxGapMs": outage.max_gap_ms,
            "gapsOver100ms": outage.gaps_over_100ms,
            "keyMaxGapMs": j.key_max_gap_ms,
            "keyGapsOver100ms": j.key_gaps_over_100ms,
            "t1FillMs": j.t1_fill_ns.map(ms),
            "t1KeyMs": j.t1_key_ns.map(ms),
            "rx": rx_excerpt(&ch.rx.fill, &ch.rx.key, t0, outage.t1_ns, STAY.as_nanos() as u64),
            "fillGap": fill_gap.map(|(b, a)| json!({"lastBeforeMs": ms(b), "firstAfterMs": ms(a), "gapMs": (a - b) as f64 / 1e6})),
            "keyGap": key_gap.map(|(b, a)| json!({"lastBeforeMs": ms(b), "firstAfterMs": ms(a), "gapMs": (a - b) as f64 / 1e6})),
            "receiverEvents": events,
            "outputGeneration": [gen0, gen1],
            "engineLog": log_lines(&ch.e, &["K6", "recycl", "respawn"]),
        });
        ch.stop()
    })();
    if let Err(e) = r {
        failures.push(e);
    }
    json!({"case": "K6 (kill-output)", "failures": failures, "info": info})
}

struct Args {
    runs: usize,
    kinds: Vec<Kind>,
    k5: bool,
    k6: bool,
    second_sender: bool,
    reference: bool,
    fault_output: Option<PathBuf>,
    out: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        runs: 20,
        // S7b measures the classic kinds at the receiver; the mid-intro kinds (ADR 0079) are
        // S7a's proof and stay opt-in here (`--kinds kill-mid-intro`).
        kinds: Kind::ALL
            .into_iter()
            .filter(|k| *k != Kind::KillMidIntro)
            .collect(),
        k5: true,
        k6: true,
        second_sender: true,
        reference: false,
        fault_output: std::env::var_os(crate::recovery::ENV_FAULT_OUTPUT).map(PathBuf::from),
        out: None,
    };
    let mut it = args.iter();
    while let Some(s) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{s} needs a value"));
        match s.as_str() {
            "--runs" => a.runs = val()?.parse().map_err(|_| "--runs: not a number")?,
            "--kinds" => {
                let v = val()?;
                a.kinds = if v == "none" {
                    vec![]
                } else {
                    v.split(',')
                        .map(|k| Kind::parse(k).ok_or(format!("unknown kind {k}")))
                        .collect::<Result<_, _>>()?
                };
            }
            "--k5" => a.k5 = val()? != "0",
            "--k6" => a.k6 = val()? != "0",
            "--second-sender" => a.second_sender = val()? != "0",
            "--reference" => a.reference = true,
            "--fault-output" => a.fault_output = Some(val()?.into()),
            "--out" => a.out = Some(val()?.into()),
            other => return Err(format!("s7b: unknown argument {other}")),
        }
    }
    Ok(a)
}

/// `noplayout-conformance s7b …`: the whole S7b run; prints and writes one results JSON.
pub fn main(p: &Paths, args: &[String]) -> Result<bool, String> {
    let a = parse(args)?;
    let runtime = match noplayout_ndi::Grafton::new().detect_runtime() {
        Ok(rt) => noplayout_ndi::Runtime::version(&rt),
        Err(m) => {
            println!("{}", noplayout_ndi::skipped_line(&m));
            let out = json!({"s7b": {"skipped": noplayout_ndi::skipped_line(&m)}});
            if let Some(f) = &a.out {
                std::fs::write(f, out.to_string()).map_err(|e| format!("{}: {e}", f.display()))?;
            }
            return Ok(true);
        }
    };
    let started = now_ns();
    let mut kinds = Vec::new();
    for (i, k) in a.kinds.iter().enumerate() {
        eprintln!("s7b: {} × {}", k.label(), a.runs);
        kinds.push(series(p, *k, a.runs, 18820 + i as u16, a.reference));
    }
    let mut k5 = Vec::new();
    if a.k5 {
        match &a.fault_output {
            Some(exe) if exe.is_file() => {
                eprintln!("s7b: K5 slow");
                k5.push(k5_slow(p, exe, 18830));
                eprintln!("s7b: K5 stuck");
                k5.push(k5_stuck(p, exe, 18831, a.second_sender));
            }
            other => k5.push(json!({
                "case": "K5",
                "failures": [format!("no fault-inject output process ({other:?}); pass --fault-output or set {}", crate::recovery::ENV_FAULT_OUTPUT)],
                "info": {},
            })),
        }
    }
    let k6v = if a.k6 {
        eprintln!("s7b: K6");
        Some(k6(p, 18832))
    } else {
        None
    };
    let ok = kinds
        .iter()
        .all(|k| k["summary"]["verdict"] != "FAIL" && k["setupError"].is_null())
        && k5
            .iter()
            .chain(k6v.iter())
            .all(|c| c["failures"].as_array().is_some_and(|f| f.is_empty()));
    let out = json!({
        "s7b": {
            "reference": a.reference,
            "label": if a.reference { "reference run" } else { "provisional: not reference hardware, not a pass" },
            "receiver": "noplayout-oracle receive --stream: a separate NDI receiver process on the same machine; t1 is the availability (shared monotonic clock) of the first restored keyed pair: a FILL frame whose pixels decode to the expected state with its KEY (same timecode, same paint), dated at the later of the two arrivals, the pair staying matched and progressing for 2 s (ADR 0110 and its round-2/3 amendments)",
            "t0": "harness monotonic reading immediately before the injection (K5: the last KEY/FILL arrival before the block)",
            "ndiRuntime": runtime,
            "judge": {"periodNs": period_ns(), "stayNs": STAY.as_nanos() as u64, "t1": "availability of the first restored pair: max(FILL arrival, matching KEY arrival); every FILL arriving until t1 + 2 s pairs correctly with a held or continuing (never backwards) paint, the matched pair keeps progressing (no stretch over 100 ms without a fresh pair available inside the window) and both planes have data through then (ADR 0110 round-2 and round-3 amendments); per-run receiver excerpts in runs[].rx / info.rx for `noplayout-conformance s7b-rejudge`"},
            "layout": "fill-key (NOPLAYOUT s7b … FILL / KEY)",
            "elapsedS": (now_ns() - started) as f64 / 1e9,
            "kinds": kinds,
            "k5": k5,
            "k6": k6v,
            "pending": {"windows": "pending (D-019)", "linux": "pending (D-019)"},
        }
    });
    let text = serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?;
    match &a.out {
        Some(f) => std::fs::write(f, &text).map_err(|e| format!("{}: {e}", f.display()))?,
        None => println!("{text}"),
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_lines_parse_into_frames_and_events() {
        let v: Value = serde_json::from_str(
            r#"{"plane":"fill","arrivalNs":12345,"tc":17000000000000000,"a":null,"b":42,"probe":{"counter":3,"hash":7,"step":0},"alphaN":null}"#,
        )
        .unwrap();
        let f = parse_line(&v).unwrap().unwrap();
        assert_eq!(f.b, Some(42));
        assert_eq!(
            f.probe,
            Some(Probe {
                counter: 3,
                hash: 7,
                step: Some(0)
            })
        );
        let v: Value =
            serde_json::from_str(r#"{"plane":"key","event":"disconnected","atNs":99}"#).unwrap();
        let e = parse_line(&v).unwrap().unwrap_err();
        assert_eq!((e.plane.as_str(), e.connected, e.at_ns), ("key", false, 99));
    }

    #[test]
    fn gaps_are_found_after_a_point_in_time() {
        let fr = |t: u64| RxFrame {
            plane: "fill".into(),
            arrival_ns: t,
            tc: 0,
            a: None,
            b: None,
            probe: None,
            alpha_n: None,
        };
        let frames: Vec<RxFrame> = [0u64, 16, 33, 50, 400, 416, 433]
            .iter()
            .map(|t| fr(t * 1_000_000))
            .collect();
        assert_eq!(
            gap_after(&frames, 0, 150_000_000),
            Some((50_000_000, 400_000_000))
        );
        assert_eq!(gap_after(&frames, 401_000_000, 150_000_000), None);
        assert!((max_gap(&frames, 0, 500_000_000) - 350.0).abs() < 1e-6);
    }

    // ---- Both-plane judging (ADR 0110 §2, post-merge review R3): synthetic arrival
    // sequences on a synthetic clock; no receiver, no sleeping. ----

    const P_NS: u64 = 16_683_333;
    const T0: u64 = 1_000_000_000;
    const STAY_NS: u64 = 2_000_000_000;
    const RESTORED: u64 = T0 + 200_000_000;
    const WANT: Probe = Probe {
        counter: 3,
        hash: 7,
        step: Some(0),
    };
    const OLD: Probe = Probe {
        counter: 2,
        hash: 7,
        step: Some(0),
    };

    /// Patch A's `n` as the receiver decodes it in the S7b scene: the probe (layer 50) draws its
    /// patch P over the frame oracle's A at the top-left, so A reads `counter | (hash & 0xff) << 16`.
    fn probe_n(p: &Probe) -> u32 {
        u32::from(p.counter) | (p.hash & 0xff) << 16
    }

    /// FILL slot `k`: arrival `k·P`, timecode `k`, the oracle's paint `n = k` in patch B (patch A
    /// is the probe's, as on the wire); the probe shows the new state from [`RESTORED`] on.
    fn fill_at(k: u64) -> RxFrame {
        let t = k * P_NS;
        let probe = if t >= RESTORED { WANT } else { OLD };
        RxFrame {
            plane: "fill".into(),
            arrival_ns: t,
            tc: k as i64,
            a: Some(probe_n(&probe)),
            b: Some(k as u32),
            probe: Some(probe),
            alpha_n: None,
        }
    }

    /// KEY for slot `k`, 300 µs after its FILL: timecode `k + tc_off`, alpha patch `k + n_off`
    /// (0, 0 = the matching KEY of the same paint).
    fn key_at(k: u64, tc_off: i64, n_off: u32) -> RxFrame {
        RxFrame {
            plane: "key".into(),
            arrival_ns: k * P_NS + 300_000,
            tc: k as i64 + tc_off,
            a: None,
            b: None,
            probe: None,
            alpha_n: Some(k as u32 + n_off),
        }
    }

    /// Eight seconds of both planes, matched (room for a late return plus the 2 s stay).
    fn scene() -> (Vec<RxFrame>, Vec<RxFrame>) {
        let slots = 8_000_000_000 / P_NS;
        (
            (0..slots).map(fill_at).collect(),
            (0..slots).map(|k| key_at(k, 0, 0)).collect(),
        )
    }

    fn judged(fill: &[RxFrame], key: &[RxFrame]) -> RunJudgement {
        judge_run(fill, key, T0, P_NS as f64, STAY_NS, &WANT)
    }

    fn verdict_of(j: &RunJudgement) -> String {
        let rec = RunRecord {
            error: j.outage.t1_ns.is_none(),
            outage_ms: j.outage.t1_ns.map(|t1| (t1 as f64 - T0 as f64) / 1e6),
            fill_gaps_over_100ms: j.outage.gaps_over_100ms,
            key_gaps_over_100ms: j.key_gaps_over_100ms,
        };
        series_verdict(Some(500.0), true, true, 1, &[rec]).0
    }

    #[test]
    fn healthy_both_planes_establish_t1_and_pass() {
        let (fill, key) = scene();
        let j = judged(&fill, &key);
        let t1 = j.outage.t1_ns.expect("restored");
        assert!((RESTORED..RESTORED + 2 * P_NS).contains(&t1), "t1 {t1}");
        assert_eq!(j.outage.gaps_over_100ms, 0);
        assert_eq!(j.key_gaps_over_100ms, 0);
        assert!(j.key_max_gap_ms < 20.0, "{}", j.key_max_gap_ms);
        assert_eq!(verdict_of(&j), "pass");
    }

    #[test]
    fn key_only_loss_over_100ms_with_healthy_fill_fails_the_run() {
        let (fill, mut key) = scene();
        // KEY absent for 500 ms, FILL untouched.
        key.retain(|k| !(T0 + 500_000_000..T0 + 1_000_000_000).contains(&k.arrival_ns));
        let j = judged(&fill, &key);
        assert_eq!(j.outage.gaps_over_100ms, 0, "FILL is healthy: {j:?}");
        assert!(j.key_gaps_over_100ms >= 1, "the KEY loss must count: {j:?}");
        assert!(j.key_max_gap_ms > 400.0, "{j:?}");
        assert_eq!(verdict_of(&j), "FAIL");
    }

    #[test]
    fn key_stopping_and_returning_late_fails_the_run() {
        let (fill, mut key) = scene();
        // KEY stops 300 ms after the injection and only returns 2.5 s later.
        key.retain(|k| !(T0 + 300_000_000..T0 + 2_500_000_000).contains(&k.arrival_ns));
        let j = judged(&fill, &key);
        assert_eq!(j.outage.gaps_over_100ms, 0, "FILL is healthy: {j:?}");
        assert!(j.key_gaps_over_100ms >= 1, "{j:?}");
        assert_eq!(verdict_of(&j), "FAIL");
    }

    #[test]
    fn key_never_returning_does_not_establish_t1() {
        let (fill, mut key) = scene();
        key.retain(|k| k.arrival_ns < T0 + 300_000_000);
        let j = judged(&fill, &key);
        assert_eq!(
            j.outage.t1_ns, None,
            "a FILL-only picture is not a restored keyed picture: {j:?}"
        );
        assert_eq!(verdict_of(&j), "FAIL");
    }

    #[test]
    fn stale_or_wrong_key_with_healthy_fill_does_not_establish_t1() {
        let (fill, _) = scene();
        let slots = fill.len() as u64;
        // Stale: every KEY after the injection carries the previous paint's content under the
        // next timecode (a KEY one paint behind its FILL).
        let stale: Vec<RxFrame> = (0..slots)
            .map(|k| {
                if k * P_NS > T0 {
                    key_at(k, -1, 0)
                } else {
                    key_at(k, 0, 0)
                }
            })
            .collect();
        let j = judged(&fill, &stale);
        assert_eq!(j.outage.t1_ns, None, "stale KEY: {j:?}");
        assert_eq!(verdict_of(&j), "FAIL");
        // Wrong content: the KEY's timecode matches, its alpha patch is another paint's.
        let wrong: Vec<RxFrame> = (0..slots)
            .map(|k| {
                if k * P_NS > T0 {
                    key_at(k, 0, 1)
                } else {
                    key_at(k, 0, 0)
                }
            })
            .collect();
        let j = judged(&fill, &wrong);
        assert_eq!(j.outage.t1_ns, None, "wrong KEY content: {j:?}");
        assert_eq!(verdict_of(&j), "FAIL");
        // Control: the matched KEY of the same paints establishes t1.
        let (_, key) = scene();
        assert!(judged(&fill, &key).outage.t1_ns.is_some());
    }

    #[test]
    fn fill_gap_negative_still_fails() {
        let (mut fill, key) = scene();
        fill.retain(|f| !(T0 + 500_000_000..T0 + 900_000_000).contains(&f.arrival_ns));
        let j = judged(&fill, &key);
        assert!(j.outage.gaps_over_100ms >= 1, "{j:?}");
        assert_eq!(verdict_of(&j), "FAIL");
    }

    /// A plane's gaps include the open interval to the window end: a plane that stops and never
    /// returns is a gap of the rest of the window, and a plane absent from the start counts from
    /// the window start.
    #[test]
    fn plane_gaps_include_the_open_interval_to_the_window_end() {
        let ms = |v: u64| v * 1_000_000;
        // Arrivals every 16 ms until 1.3 s, window [1.0 s, 4.0 s]: the open 2.7 s is a gap.
        let arrivals: Vec<u64> = (0..82).map(|k| ms(16) * k).collect();
        let (max, over) = plane_gaps(&arrivals, ms(1_000), ms(4_000));
        assert_eq!(over, 1);
        assert!((max - (4_000.0 - 1_296.0)).abs() < 1e-6, "{max}");
        // Healthy through the window: no gap over 100 ms, the largest one period.
        let arrivals: Vec<u64> = (0..300).map(|k| ms(16) * k).collect();
        let (max, over) = plane_gaps(&arrivals, ms(1_000), ms(4_000));
        assert_eq!(over, 0);
        assert!((max - 16.0).abs() < 1e-6, "{max}");
        // Nothing at all in the window: one gap of the whole window.
        assert_eq!(plane_gaps(&[], ms(1_000), ms(4_000)), (3_000.0, 1));
        // The last arrival before the window start bounds the first interval.
        let arrivals = [ms(990), ms(1_050), ms(1_066)];
        let (max, over) = plane_gaps(&arrivals, ms(1_000), ms(1_100));
        assert_eq!(over, 0, "{max}");
        assert!((max - 60.0).abs() < 1e-6, "{max}");
    }

    /// The reviewer's probe shape (one clean, within-line FILL run; a KEY gap recorded): the
    /// series verdict must read the KEY plane.
    #[test]
    fn series_verdict_reads_both_planes() {
        let clean = RunRecord {
            error: false,
            outage_ms: Some(100.0),
            fill_gaps_over_100ms: 0,
            key_gaps_over_100ms: 0,
        };
        assert_eq!(
            series_verdict(Some(500.0), true, true, 1, std::slice::from_ref(&clean)),
            ("pass".to_owned(), 0)
        );
        let key_gap = RunRecord {
            key_gaps_over_100ms: 1,
            ..clean.clone()
        };
        assert_eq!(
            series_verdict(Some(500.0), true, true, 1, &[key_gap]),
            ("FAIL".to_owned(), 1)
        );
        let fill_gap = RunRecord {
            fill_gaps_over_100ms: 1,
            ..clean.clone()
        };
        assert_eq!(
            series_verdict(Some(500.0), true, true, 1, &[fill_gap]),
            ("FAIL".to_owned(), 1)
        );
        // Over the line, a missing run, an error: FAIL as before; off reference: provisional.
        let late = RunRecord {
            outage_ms: Some(600.0),
            ..clean.clone()
        };
        assert_eq!(
            series_verdict(Some(500.0), true, true, 1, &[late]).0,
            "FAIL"
        );
        assert_eq!(
            series_verdict(Some(500.0), true, true, 2, std::slice::from_ref(&clean)).0,
            "FAIL"
        );
        assert_eq!(
            series_verdict(Some(500.0), true, false, 1, &[clean]).0,
            "provisional (not reference hardware; not a pass)"
        );
        assert_eq!(
            series_verdict(None, false, true, 1, &[]).0,
            "recorded (no fail line)"
        );
    }

    // ---- Pair-arrival timing (re-review round 2, R3): t1 is the restored pair's availability,
    // max(FILL arrival, matching KEY arrival); the 2 s stay runs from there on both planes. ----

    /// [`scene`] with every KEY `delay_ns` after its FILL (negative: the KEY leads).
    fn scene_key_delay(delay_ns: i64) -> (Vec<RxFrame>, Vec<RxFrame>) {
        let (fill, mut key) = scene();
        for (k, f) in key.iter_mut().zip(&fill) {
            k.arrival_ns = f.arrival_ns.saturating_add_signed(delay_ns);
        }
        (fill, key)
    }

    /// The first FILL frame showing the restored state, and its matching KEY.
    fn first_restored(fill: &[RxFrame], key: &[RxFrame]) -> (u64, u64) {
        let f = fill.iter().find(|f| f.arrival_ns >= RESTORED).unwrap();
        let k = key.iter().find(|k| k.tc == f.tc).unwrap();
        (f.arrival_ns, k.arrival_ns)
    }

    fn verdict_line(j: &RunJudgement, line: f64) -> String {
        let rec = RunRecord {
            error: j.outage.t1_ns.is_none(),
            outage_ms: j.outage.t1_ns.map(|t1| (t1 as f64 - T0 as f64) / 1e6),
            fill_gaps_over_100ms: j.outage.gaps_over_100ms,
            key_gaps_over_100ms: j.key_gaps_over_100ms,
        };
        series_verdict(Some(line), true, true, 1, &[rec]).0
    }

    /// The reviewer's control: both planes flow continuously, the matching KEY 700 ms behind its
    /// FILL. The keyed picture exists only when the KEY arrives, ~901 ms after t0: K1 FAIL. The
    /// old rule dated t1 at the FILL (201 ms) and passed.
    #[test]
    fn a_delayed_matching_key_dates_t1_at_its_own_arrival() {
        let (fill, key) = scene_key_delay(700_000_000);
        let j = judged(&fill, &key);
        let (f_ns, k_ns) = first_restored(&fill, &key);
        assert_eq!(j.outage.t1_ns, Some(k_ns), "{j:?}");
        assert_eq!((j.t1_fill_ns, j.t1_key_ns), (Some(f_ns), Some(k_ns)));
        let outage_ms = (k_ns - T0) as f64 / 1e6;
        assert!(outage_ms > 900.0, "{outage_ms}");
        assert_eq!(j.outage.gaps_over_100ms, 0, "continuous FILL: {j:?}");
        assert_eq!(j.key_gaps_over_100ms, 0, "continuous KEY: {j:?}");
        assert_eq!(verdict_line(&j, Kind::K1.fail_line_ms().unwrap()), "FAIL");
        // The same run against the K3a/K4 line (1000 ms) passes: the fail lines are unchanged.
        assert_eq!(Kind::K4.fail_line_ms(), Some(1000.0));
        assert_eq!(verdict_line(&j, 1000.0), "pass");
        // …and a KEY 900 ms behind crosses that line too.
        let (fill, key) = scene_key_delay(900_000_000);
        assert_eq!(verdict_line(&judged(&fill, &key), 1000.0), "FAIL");
    }

    /// A small KEY lag within the line still passes, dated at the KEY (no false FAIL).
    #[test]
    fn a_small_key_lag_passes_dated_at_the_key() {
        let (fill, key) = scene_key_delay(150_000_000);
        let j = judged(&fill, &key);
        let (_, k_ns) = first_restored(&fill, &key);
        assert_eq!(j.outage.t1_ns, Some(k_ns));
        assert_eq!(verdict_of(&j), "pass");
    }

    /// A KEY leading its FILL never dates t1 before the FILL arrives.
    #[test]
    fn a_key_leading_its_fill_dates_t1_at_the_fill() {
        let (fill, key) = scene_key_delay(-50_000_000);
        let j = judged(&fill, &key);
        let (f_ns, k_ns) = first_restored(&fill, &key);
        assert!(k_ns < f_ns);
        assert_eq!(j.outage.t1_ns, Some(f_ns), "{j:?}");
        assert_eq!(j.t1_key_ns, Some(k_ns));
        assert_eq!(verdict_of(&j), "pass");
    }

    /// The 2 s stay runs from the pair's availability: a FILL regression inside
    /// `[t1_pair, t1_pair + 2 s]` but after `t1_fill + 2 s` still breaks the candidate.
    #[test]
    fn the_stay_window_is_not_shortened_by_a_late_key() {
        let (mut fill, key) = scene_key_delay(700_000_000);
        for f in &mut fill {
            if (RESTORED + 2_300_000_000..RESTORED + 2_400_000_000).contains(&f.arrival_ns) {
                f.probe = Some(OLD);
            }
        }
        let j = judged(&fill, &key);
        let t1 = j.outage.t1_ns.expect("restores after the regression");
        assert!(
            t1 > RESTORED + 2_400_000_000 + 600_000_000,
            "t1 {} ms",
            (t1 - T0) as f64 / 1e6
        );
        assert_eq!(verdict_of(&j), "FAIL");
        assert!(j.outage.wrong > 0);
    }

    /// One KEY frame missing inside the stay (KEY flowing on either side) is a broken pair.
    #[test]
    fn one_missing_key_frame_inside_the_stay_breaks_the_pair() {
        let (fill, mut key) = scene_key_delay(100_000_000);
        let hole = fill
            .iter()
            .find(|f| f.arrival_ns >= RESTORED + 1_000_000_000)
            .unwrap()
            .tc;
        key.retain(|k| k.tc != hole);
        let j = judged(&fill, &key);
        let t1 = j.outage.t1_ns.expect("restores after the hole");
        assert!(t1 > RESTORED + 1_000_000_000, "{j:?}");
        assert_eq!(verdict_of(&j), "FAIL");
    }

    /// Delayed and stale / wrong KEY: never a restore.
    #[test]
    fn a_delayed_stale_or_wrong_key_never_restores() {
        let (fill, key) = scene_key_delay(100_000_000);
        let stale: Vec<RxFrame> = key
            .iter()
            .map(|k| {
                let mut k = k.clone();
                if k.arrival_ns > T0 {
                    k.tc -= 1;
                }
                k
            })
            .collect();
        assert_eq!(judged(&fill, &stale).outage.t1_ns, None);
        let wrong: Vec<RxFrame> = key
            .iter()
            .map(|k| {
                let mut k = k.clone();
                if k.arrival_ns > T0 {
                    k.alpha_n = k.alpha_n.map(|n| n + 1);
                }
                k
            })
            .collect();
        assert_eq!(judged(&fill, &wrong).outage.t1_ns, None);
    }

    /// Short tails: either plane ending before `t1_pair + 2 s` restores nothing, whichever plane.
    #[test]
    fn a_short_tail_on_either_plane_restores_nothing() {
        // KEY stops 1 s after the restore, FILL carries on.
        let (fill, mut key) = scene();
        key.retain(|k| k.arrival_ns < RESTORED + 1_000_000_000);
        let j = judged(&fill, &key);
        assert_eq!(j.outage.t1_ns, None, "{j:?}");
        assert!(
            j.key_gaps_over_100ms >= 1,
            "the open KEY interval is reported: {j:?}"
        );
        assert_eq!(verdict_of(&j), "FAIL");
        // FILL stops 1 s after the restore, KEY carries on.
        let (mut fill, key) = scene();
        fill.retain(|f| f.arrival_ns < RESTORED + 1_000_000_000);
        assert_eq!(judged(&fill, &key).outage.t1_ns, None);
        // Both planes end after `t1_fill + 2 s` but before `t1_pair + 2 s` (KEY 700 ms late).
        let (mut fill, mut key) = scene_key_delay(700_000_000);
        let end = RESTORED + 2_300_000_000;
        fill.retain(|f| f.arrival_ns <= end);
        key.retain(|k| k.arrival_ns <= end);
        assert_eq!(judged(&fill, &key).outage.t1_ns, None);
    }

    /// The excerpt kept per run re-judges to the same result as the full streams.
    #[test]
    fn the_receiver_excerpt_rejudges_identically() {
        for delay in [300_000i64, 150_000_000, 700_000_000, -50_000_000] {
            let (fill, key) = scene_key_delay(delay);
            let full = judged(&fill, &key);
            let x = rx_excerpt(&fill, &key, T0, full.outage.t1_ns, STAY_NS);
            let x: Value = serde_json::from_str(&x.to_string()).unwrap();
            let (f2, k2, t0) = rx_from_excerpt(&x).unwrap();
            assert_eq!(t0, T0);
            assert!(f2.len() < fill.len() && k2.len() < key.len());
            assert_eq!(
                judge_run(&f2, &k2, t0, P_NS as f64, STAY_NS, &WANT),
                full,
                "delay {delay}"
            );
        }
        // Not restored (KEY never returns): the excerpt still re-judges to "not restored".
        let (fill, mut key) = scene();
        key.retain(|k| k.arrival_ns < T0 + 300_000_000);
        let full = judged(&fill, &key);
        let x = rx_excerpt(&fill, &key, T0, None, STAY_NS);
        let (f2, k2, t0) = rx_from_excerpt(&x).unwrap();
        assert_eq!(judge_run(&f2, &k2, t0, P_NS as f64, STAY_NS, &WANT), full);
    }

    /// A results document as `series` writes it, one K1 run per `(fill, key)` with its excerpt
    /// and the run fields as the live judgement recorded them.
    fn results_doc(runs: &[(Vec<RxFrame>, Vec<RxFrame>)], recorded_t1_ns: Option<u64>) -> Value {
        let rows: Vec<Value> = runs
            .iter()
            .enumerate()
            .map(|(i, (fill, key))| {
                let j = judged(fill, key);
                let t1 = recorded_t1_ns.or(j.outage.t1_ns);
                json!({
                    "run": i + 1,
                    "outageMs": t1.map(|t| (t as f64 - T0 as f64) / 1e6),
                    "gapsOver100ms": j.outage.gaps_over_100ms,
                    "keyGapsOver100ms": j.key_gaps_over_100ms,
                    "error": if t1.is_none() { json!(NOT_RESTORED) } else { Value::Null },
                    "rx": rx_excerpt(fill, key, T0, j.outage.t1_ns, STAY_NS),
                })
            })
            .collect();
        json!({"s7b": {
            "reference": true,
            "judge": {"periodNs": P_NS as f64, "stayNs": STAY_NS},
            "kinds": [{"kind": "K1", "runsWanted": runs.len(), "runs": rows, "summary": {"verdict": "pass"}}],
        }})
    }

    #[test]
    fn the_offline_rejudge_reads_the_excerpts_not_the_summary() {
        // Healthy pair: re-judged pass, agrees with the record.
        let doc = results_doc(&[scene()], None);
        let (r, ok) = rejudge_with(&doc, &WANT).unwrap();
        assert!(ok, "{r}");
        assert_eq!(r["s7bRejudge"]["kinds"][0]["verdict"], "pass");
        assert_eq!(
            r["s7bRejudge"]["kinds"][0]["runs"][0]["agreesWithRecord"],
            true
        );
        // A 700 ms KEY lag recorded with the old FILL-dated t1 (201 ms, "pass" summary): the
        // re-judge reads the excerpt, dates t1 at the KEY and FAILs, and flags the disagreement.
        let (fill, key) = scene_key_delay(700_000_000);
        let (f_ns, _) = first_restored(&fill, &key);
        let doc = results_doc(&[(fill, key)], Some(f_ns));
        let (r, ok) = rejudge_with(&doc, &WANT).unwrap();
        assert!(!ok, "{r}");
        assert_eq!(r["s7bRejudge"]["kinds"][0]["recordedVerdict"], "pass");
        assert_eq!(r["s7bRejudge"]["kinds"][0]["verdict"], "FAIL");
        assert_eq!(
            r["s7bRejudge"]["kinds"][0]["runs"][0]["agreesWithRecord"],
            false
        );
        // A run without its excerpt is never passed; results without the judge block are refused.
        let mut doc = results_doc(&[scene()], None);
        doc["s7b"]["kinds"][0]["runs"][0]
            .as_object_mut()
            .unwrap()
            .remove("rx");
        let (r, ok) = rejudge_with(&doc, &WANT).unwrap();
        assert!(!ok);
        assert_eq!(r["s7bRejudge"]["kinds"][0]["runsWithoutExcerpt"], 1);
        doc["s7b"].as_object_mut().unwrap().remove("judge");
        assert!(rejudge_with(&doc, &WANT).is_err());
        // The re-judge only adds failures: a recorded setup error or a recorded case failure
        // stands even when every excerpt re-judges clean.
        let mut doc = results_doc(&[scene()], None);
        doc["s7b"]["kinds"][0]["setupError"] = json!("engine never answered");
        let (r, ok) = rejudge_with(&doc, &WANT).unwrap();
        assert!(!ok, "{r}");
        let mut doc = results_doc(&[scene()], None);
        doc["s7b"]["k6"] = json!({"case": "K6 (kill-output)", "failures": ["no fault-inject output process"], "info": {}});
        let (r, ok) = rejudge_with(&doc, &WANT).unwrap();
        assert!(!ok, "{r}");
    }

    // ---- Chronological pair progress (re-review round 3, R3): inside the 2 s stay the matched
    // picture must keep progressing, each new pair available within the stay, never over the
    // done-when's 100 ms; held frames are tolerated within that bound. ----

    /// [`scene`] with FILL slots `hold` (by index) repeating the previous slot's paint, the
    /// matching KEY repeating it too (a frame the source held on both planes).
    fn scene_held(hold: impl Fn(u64) -> bool) -> (Vec<RxFrame>, Vec<RxFrame>) {
        let (mut fill, mut key) = scene();
        let mut paint = 0;
        for (k, (f, kf)) in fill.iter_mut().zip(key.iter_mut()).enumerate() {
            if !hold(k as u64) {
                paint = k as u32;
            }
            f.b = Some(paint);
            kf.alpha_n = Some(paint);
        }
        (fill, key)
    }

    #[test]
    fn isolated_held_frames_inside_the_stay_are_tolerated() {
        // Two consecutive holds every half second after the restore (about 50 ms without a new
        // pair, the most the retained mini runs show): still a restore at the first pair.
        let start = RESTORED / P_NS + 10;
        let (fill, key) = scene_held(|k| k > start && (k % 30 == 0 || k % 30 == 1));
        let j = judged(&fill, &key);
        let t1 = j
            .outage
            .t1_ns
            .expect("held frames within the bound restore");
        assert!((RESTORED..RESTORED + 2 * P_NS).contains(&t1), "t1 {t1}");
        assert_eq!(verdict_of(&j), "pass");
    }

    #[test]
    fn a_pair_held_over_100ms_inside_the_stay_is_not_a_restore_there() {
        // Seven consecutive held slots (about 117 ms without a new pair) one second after the
        // restore: no candidate whose stay covers the hold restores; t1 moves past it.
        let hold_from = (RESTORED + 1_000_000_000) / P_NS;
        let (fill, key) = scene_held(|k| (hold_from..hold_from + 7).contains(&k));
        let j = judged(&fill, &key);
        let t1 = j.outage.t1_ns.expect("restores after the hold");
        assert!(t1 > hold_from * P_NS, "t1 {t1} before the hold ended");
        assert_eq!(verdict_of(&j), "FAIL");
    }

    #[test]
    fn a_stale_key_inside_the_stay_breaks_it_even_with_fresh_fill() {
        // FILL progresses; for 150 ms one second after the restore the KEY keeps arriving on
        // time but repeats the last good paint under each new timecode (stale content):
        // the FILLs over that stretch have no matching KEY, so no stay covers it.
        let stale_from = (RESTORED + 1_000_000_000) / P_NS;
        let (fill, mut key) = scene();
        for (k, kf) in key.iter_mut().enumerate() {
            let k = k as u64;
            if (stale_from..stale_from + 9).contains(&k) {
                kf.alpha_n = Some(stale_from as u32 - 1);
            }
        }
        let j = judged(&fill, &key);
        let t1 = j.outage.t1_ns.expect("restores after the stale stretch");
        assert!(t1 > stale_from * P_NS, "t1 {t1}");
        assert_eq!(verdict_of(&j), "FAIL");
    }

    #[test]
    fn a_frozen_or_stale_pair_excerpt_rejudges_identically() {
        // The excerpt keeps everything the round-3 stay reads (KEY one second past the window).
        let (fill, mut key) = scene();
        let first = fill.iter().find(|f| f.arrival_ns >= RESTORED).unwrap().tc;
        for kf in &mut key {
            if kf.tc > first {
                kf.arrival_ns += 3_000_000_000;
            }
        }
        key.sort_by_key(|k| k.arrival_ns);
        let full = judged(&fill, &key);
        let x = rx_excerpt(&fill, &key, T0, full.outage.t1_ns, STAY_NS);
        let (f2, k2, t0) = rx_from_excerpt(&x).unwrap();
        assert_eq!(judge_run(&f2, &k2, t0, P_NS as f64, STAY_NS, &WANT), full);
    }
}
