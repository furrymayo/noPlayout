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
//! ADR 0110: a stale, wrong or missing KEY does not restore a keyed picture); held frames and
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
use crate::s7a::dump::{self, Frame, Outage};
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

    /// FILL frames as [`dump::Frame`]s (`k` = index, `t_ns` = arrival) for [`dump::outage_timed`].
    pub fn fill_frames(&self) -> Vec<Frame> {
        self.fill
            .iter()
            .enumerate()
            .map(|(i, f)| Frame {
                k: i as u64,
                b: f.b,
                probe: f.probe,
                paint_seq: 0,
                t_ns: f.arrival_ns,
            })
            .collect()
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
}

impl RunResult {
    fn json(&self, run: usize) -> Value {
        json!({
            "run": run,
            "detectedMs": self.detected_ms,
            "path": self.path,
            "outageMs": self.outage_ms,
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

/// One run's judgement at the receiver (ADR 0110 §2): the outage judged on the **matched pair**
/// (a FILL frame showing the expected state *and* its KEY of the same timecode with the same
/// paint's alpha patch, both staying so for `stay`), the FILL plane's gaps from
/// [`dump::outage_timed`], and the KEY plane's gaps over the same window `[t0, t1 + stay]`,
/// including the open interval from KEY's last arrival to the window end.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunJudgement {
    pub outage: Outage,
    pub key_max_gap_ms: f64,
    pub key_gaps_over_100ms: u32,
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

/// Judge one injection from the receiver's FILL and KEY streams: `t0` the injection, `period_ns`
/// the channel period, `stay_ns` how long the restored picture must stay, `want` the probe state.
///
/// **t1** is the arrival of the first FILL frame after which the picture is a restored *keyed*
/// picture: the FILL shows `want`, a KEY frame with the **same timecode** has arrived and its
/// alpha patch is the **same paint** as the FILL's (`alphaN == b`: the oracle's patch B, because
/// the probe covers patch A in this scene), and the pair stays matched
/// and correct for `stay_ns` (the existing FILL stability interval, [`STAY`]). A stale KEY (the
/// previous paint's content under this timecode), a wrong KEY or a missing KEY does not
/// establish t1; the FILL frame counts as `wrong` in the outage, as a wrong FILL does.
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
    // The FILL's paint counter is the frame oracle's patch **B** (bottom-right) here: in the
    // S7b scene the probe (layer 50) draws its patch P over the oracle's A at the top-left, so
    // `f.a` decodes the probe's `counter | hash << 16`, never a paint. Pairing on `f.a` made t1
    // unreachable on the wire (kit m1-206 S7b, every restore-judged run "not restored").
    let key_matches = |f: &RxFrame| {
        key_by_tc
            .get(&f.tc)
            .is_some_and(|k| k.alpha_n.is_some() && k.alpha_n == f.b)
    };
    // `probe` carries the pair judgement into `outage_timed`: `None` when the KEY is missing,
    // stale or wrong, so the frame is "wrong" there exactly as a FILL with the wrong state.
    let frames: Vec<Frame> = fill
        .iter()
        .enumerate()
        .map(|(i, f)| Frame {
            k: i as u64,
            b: f.b,
            probe: f.probe.filter(|_| key_matches(f)),
            paint_seq: 0,
            t_ns: f.arrival_ns,
        })
        .collect();
    let good = |f: &Frame| f.probe.as_ref() == Some(want);
    let outage = dump::outage_timed(&frames, |f| f.t_ns, period_ns, t0, good, stay_ns);
    let (key_max_gap_ms, key_gaps_over_100ms) = match outage.t1_ns {
        Some(t1) => {
            let arrivals: Vec<u64> = key.iter().map(|k| k.arrival_ns).collect();
            plane_gaps(&arrivals, t0, t1 + stay_ns)
        }
        None => (0.0, 0),
    };
    RunJudgement {
        outage,
        key_max_gap_ms,
        key_gaps_over_100ms,
    }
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
    let want = expected();
    let t_end = Instant::now() + Duration::from_secs(15);
    let period = period_ns();
    while Instant::now() < t_end {
        ch.until_arrival(now_ns(), Duration::from_millis(500));
        let j = judge_run(
            &ch.rx.fill,
            &ch.rx.key,
            t0,
            period,
            STAY.as_nanos() as u64,
            &want,
        );
        if let Some(t1) = j.outage.t1_ns {
            r.outage_ms = Some((t1 as f64 - t0 as f64) / 1e6);
            r.key_max_gap_ms = j.key_max_gap_ms;
            r.key_gaps_over_100ms = j.key_gaps_over_100ms;
            r.outage = j.outage;
            return r;
        }
        r.outage = j.outage;
        std::thread::sleep(Duration::from_millis(200));
    }
    r.error
        .get_or_insert("the picture was not restored at the receiver within 15 s".into());
    r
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
    let gap_rule = matches!(kind, Kind::K1 | Kind::K2 | Kind::K2g | Kind::K3a | Kind::K4);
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
        let want = expected();
        let good = |f: &Frame| f.probe == Some(want);
        let period = period_ns();
        let t_end = Instant::now() + Duration::from_secs(25);
        let mut outage = Outage::default();
        while Instant::now() < t_end {
            ch.until_arrival(now_ns(), Duration::from_millis(500));
            let frames = ch.rx.fill_frames();
            outage = dump::outage_timed(
                &frames,
                |f| f.t_ns,
                period,
                t0,
                good,
                STAY.as_nanos() as u64,
            );
            if outage.t1_ns.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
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
        let want = expected();
        let good = |f: &Frame| f.probe == Some(want);
        let period = period_ns();
        let t_end = Instant::now() + Duration::from_secs(25);
        let mut outage = Outage::default();
        while Instant::now() < t_end {
            ch.until_arrival(now_ns(), Duration::from_millis(500));
            let frames = ch.rx.fill_frames();
            outage = dump::outage_timed(
                &frames,
                |f| f.t_ns,
                period,
                t0,
                good,
                STAY.as_nanos() as u64,
            );
            if outage.t1_ns.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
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
            "receiver": "noplayout-oracle receive --stream: a separate NDI receiver process on the same machine; t1 is the arrival (shared monotonic clock) of the first FILL frame whose pixels decode to the expected state with its KEY (same timecode, same paint) present, both staying so for 2 s (ADR 0110)",
            "t0": "harness monotonic reading immediately before the injection (K5: the last KEY/FILL arrival before the block)",
            "ndiRuntime": runtime,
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
}
