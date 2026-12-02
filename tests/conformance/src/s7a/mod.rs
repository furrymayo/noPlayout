//! Spike S7a (M1 task 8, PLAN §2.13.5–§2.13.6): recovery measured at paint level.
//!
//! `noplayout-conformance s7a [--runs N] [--kinds K1,K2,…] [--static-seconds S] [--cases]
//! [--reference] [--out FILE] [--bin DIR] [--host DIR] [--fixtures DIR]`
//!
//! One engine per kind runs the Basketball on-air set (scorebug, ticker cycling, sponsor bug)
//! with the frame oracle above it (fresh-paint counter in patch B) and `probe-static` on top
//! (the state in patch P: custom-action counter, data hash, step). The output dumps the two
//! patches of every slot ([`dump`]). Per run: `t0` = the harness's monotonic reading just
//! before the injection; `t1` = the first slot of the restored picture that stays correct for
//! 2 s ([`dump::outage`]); detection = the supervisor record's `detectedNs − t0`. Held slots
//! and slot gaps > 100 ms are recorded per run.
//!
//! Kinds: K1 (`kill-renderer`), K2 (SIGKILL of the active renderer's render subprocess), K2g
//! (SIGSTOP of its GPU process, with the oracle's rAF advancing) and K2g-static (the same on a
//! static scene, rAF stopped: detection only), K3a (`hang 3000`), K4 (`hang-ui 1500`), cold (K1
//! with `NOPLAYOUT_STANDBY=0`), and kill-mid-intro (ADR 0079: K2 800 ms into the Basketball
//! matchup's ≈ 1.4 s intro, on a low layer under the oracle; the run must take the warm path
//! and the `playAction` must still commit 200 with `currentStep: 0` from the promoted page).
//! `t0` for the `ctl` kinds is taken before the request, so the outage includes the request (an
//! upper bound).
//!
//! Every number is labelled provisional unless `--reference` is given; `m1-timing.command`
//! passes it only on the reference machine (an M2 Mac mini in the GUI session, D-020/D-021).
//! Windows (`NtSuspendProcess`) and Linux timing are pending (D-019).

pub mod cases;
pub mod dump;

use crate::engine::{Engine, Opts};
use dump::{Frame, Tail};
use noplayout_oracle::decode::{Probe, fnv1a};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const PROBE_LAYER: &str = "50";
pub const ORACLE_LAYER: &str = "40";
/// The full-screen matchup of the kill-mid-intro kinds: under the on-air set and the patches.
pub const MATCHUP_LAYER: &str = "5";
/// How far into the matchup's ≈ 1,400 ms intro the kill-mid-intro kinds kill (ADR 0079).
#[cfg(unix)]
pub const MID_INTRO: Duration = Duration::from_millis(800);
/// The probe's load data; patch P carries its FNV-1a hash.
pub const PROBE_DATA: &str = r#"{"s7a":1}"#;
/// `bump`s sent to the probe before the first injection.
pub const BUMPS: u16 = 3;
const STAY: Duration = Duration::from_secs(2);
/// The loop guard's window (§2.13.1): runs are spaced past it so each one takes the path the
/// kind would take on air, not the loop guard's.
const SPACING: Duration = Duration::from_millis(11_000);

pub fn now_ns() -> u64 {
    noplayout_frames::clock::mono_ns()
}

/// What `probe-static` must show after [`on_air`].
pub fn expected() -> Probe {
    Probe {
        counter: BUMPS,
        hash: fnv1a(PROBE_DATA.as_bytes()),
        step: Some(0),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    K1,
    K2,
    K2g,
    K2gStatic,
    K3a,
    K4,
    Cold,
    /// ADR 0079: K2 [`MID_INTRO`] into the matchup's intro; the warm path is required.
    KillMidIntro,
    /// The same with K1 (`kill-renderer`); a conformance case, not a default S7a kind.
    KillMidIntroK1,
    /// ADR 0079 × D-030: `hang 3000` on the active alone, [`MID_INTRO`] into the `long-intro`
    /// fixture's 4 s intro. K3a with the play outstanding on both pages opens the 1 s watch;
    /// the standby keeps beating, so the window ends K3a (not K3b) and the warm path lands on
    /// the standby still running the intro. A conformance case, not a default S7a kind.
    K3aMidIntro,
}

impl Kind {
    /// The kinds a run measures by default (`--kinds` names any of [`Kind::KNOWN`]).
    pub const ALL: [Kind; 8] = [
        Kind::K1,
        Kind::K2,
        Kind::K2g,
        Kind::K2gStatic,
        Kind::K3a,
        Kind::K4,
        Kind::Cold,
        Kind::KillMidIntro,
    ];
    pub const KNOWN: [Kind; 10] = [
        Kind::K1,
        Kind::K2,
        Kind::K2g,
        Kind::K2gStatic,
        Kind::K3a,
        Kind::K4,
        Kind::Cold,
        Kind::KillMidIntro,
        Kind::KillMidIntroK1,
        Kind::K3aMidIntro,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::K1 => "K1",
            Kind::K2 => "K2",
            Kind::K2g => "K2g",
            Kind::K2gStatic => "K2g-static",
            Kind::K3a => "K3a",
            Kind::K4 => "K4",
            Kind::Cold => "cold",
            Kind::KillMidIntro => "kill-mid-intro",
            Kind::KillMidIntroK1 => "kill-mid-intro-k1",
            Kind::K3aMidIntro => "k3a-mid-intro",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::KNOWN
            .into_iter()
            .find(|k| k.label().eq_ignore_ascii_case(s))
    }

    /// The supervisor record this injection must produce.
    pub fn record(self) -> &'static str {
        match self {
            Kind::K1 | Kind::Cold | Kind::KillMidIntroK1 => "K1",
            Kind::K2 | Kind::KillMidIntro => "K2",
            Kind::K2g | Kind::K2gStatic => "K2g",
            Kind::K3a | Kind::K3aMidIntro => "K3a",
            Kind::K4 => "K4",
        }
    }

    /// PLAN §2.13.5's fail line, ms (warm K1 > 500, warm K3a/K4 > 1,000, warm K3a with an
    /// action outstanding > 2,000). K2/K2g have none of their own; the cold path is best effort
    /// (D-015 Q1). The kill-mid-intro kinds exist to show the warm path is taken, so they are
    /// judged on the warm K1 line (ADR 0079). `k3a-mid-intro`: with the play outstanding on
    /// both pages, D-030 rules K3a at the end of the 1 s window, ≈ 1.5 s of active silence plus
    /// up to one 100 ms tick, by design (ADR 0067); its line is the K3a line plus that window
    /// (1,000 + 1,000 ms), which is also the 2 s warm bound D-015 Q1 approved (ADR 0079).
    pub fn fail_line_ms(self) -> Option<f64> {
        match self {
            Kind::K1 | Kind::KillMidIntro | Kind::KillMidIntroK1 => Some(500.0),
            Kind::K3a | Kind::K4 => Some(1000.0),
            Kind::K3aMidIntro => Some(2000.0),
            _ => None,
        }
    }

    /// The mid-intro kinds (ADR 0079): the graphic they interrupt, under `fixtures/`'s parent
    /// for the repo-only `long-intro` fixture. The kit mirrors that path (`cargo xtask kit`):
    /// a new repo-only mid-intro fixture must be added to the kit too.
    #[cfg(unix)]
    fn mid_intro_graphic(self) -> Option<&'static str> {
        match self {
            Kind::KillMidIntro | Kind::KillMidIntroK1 => {
                Some("basketball-ograf-package/bball-matchup")
            }
            Kind::K3aMidIntro => Some("../tests/conformance/fixtures/long-intro"),
            _ => None,
        }
    }

    pub fn standby(self) -> bool {
        self != Kind::Cold
    }

    pub fn scene(self) -> Scene {
        if self == Kind::K2gStatic {
            Scene::Static
        } else {
            Scene::OnAir
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    /// Basketball scorebug + ticker (cycling) + sponsor bug, the frame oracle, `probe-static`.
    OnAir,
    /// `probe-static` alone: nothing animates, no rAF loop.
    Static,
}

pub struct Paths {
    pub bin: PathBuf,
    pub host: PathBuf,
    /// The repository's (or the kit's) `fixtures/`.
    pub fixtures: PathBuf,
    pub work: PathBuf,
}

/// One engine with its output dumping patches P and B, and the slots read so far.
pub struct Channel {
    pub e: Engine,
    tail: Tail,
    pub frames: Vec<Frame>,
    /// The repository's (or the kit's) `fixtures/`, for injections that load a graphic
    /// (unix-only injection code reads it).
    #[cfg_attr(not(unix), allow(dead_code))]
    fixtures: PathBuf,
}

/// What an injection needs from a channel: the engine, and `fixtures/` for the kinds that load
/// a graphic first (the mid-intro kinds, ADR 0079). S7a's channel and S7b's receiver-side
/// channel both provide one, so [`inject`] serves both spikes.
pub struct Target<'a> {
    pub e: &'a Engine,
    #[cfg_attr(not(unix), allow(dead_code))]
    pub fixtures: &'a Path,
}

impl Target<'_> {
    #[cfg_attr(not(unix), allow(dead_code))]
    fn sup(&self) -> Value {
        self.e.supervisor().unwrap_or(Value::Null)
    }

    #[cfg_attr(not(unix), allow(dead_code))]
    fn ctl_ok(&self, args: &[&str]) -> Result<Value, String> {
        ctl_ok(self.e, args)
    }
}

/// A control-socket command that must answer 200.
fn ctl_ok(e: &Engine, args: &[&str]) -> Result<Value, String> {
    let v = e.ctl(args)?;
    if v["result"]["statusCode"] != 200 {
        return Err(format!("{}: {v}", args.join(" ")));
    }
    Ok(v)
}

impl Channel {
    pub fn start(
        p: &Paths,
        sub: &str,
        port: u16,
        standby: bool,
        env: Vec<(String, String)>,
    ) -> Result<Channel, String> {
        Channel::start_with(p, sub, port, standby, env, vec![])
    }

    /// [`Channel::start`], also dumping the receiver regions `extra` ([`dump::Tail::regions`]).
    pub fn start_with(
        p: &Paths,
        sub: &str,
        port: u16,
        standby: bool,
        mut env: Vec<(String, String)>,
        extra: Vec<[u32; 4]>,
    ) -> Result<Channel, String> {
        let dir = p.work.join(sub);
        let dump = dir.join("dump");
        env.extend([
            (
                "NOPLAYOUT_STANDBY".into(),
                if standby { "1" } else { "0" }.into(),
            ),
            (
                "NOPLAYOUT_DUMP_PAINTS".into(),
                dump.to_string_lossy().into_owned(),
            ),
            ("NOPLAYOUT_DUMP_CROP".into(), dump::crop_env_with(&extra)),
        ]);
        let e = Engine::start(Opts {
            bin: &p.bin,
            host: &p.host,
            port,
            dir,
            env,
        })?;
        Ok(Channel {
            e,
            tail: Tail::with(&dump, extra),
            frames: Vec::new(),
            fixtures: p.fixtures.clone(),
        })
    }

    pub fn epoch(&self) -> Option<dump::Epoch> {
        self.tail.epoch
    }

    /// Read the slots written so far; keep the last 90 s.
    pub fn pump(&mut self) {
        self.frames.extend(self.tail.poll());
        let keep = 90 * 60;
        if self.frames.len() > keep * 2 {
            self.frames.drain(..self.frames.len() - keep);
        }
    }

    /// Pump until the dump has a slot at or after `t_ns` (or `limit` passes).
    pub fn until_slot(&mut self, t_ns: u64, limit: Duration) -> bool {
        let t0 = Instant::now();
        loop {
            self.pump();
            if let (Some(e), Some(f)) = (self.epoch(), self.frames.last())
                && e.t(f.k) >= t_ns
            {
                return true;
            }
            if t0.elapsed() > limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The last `n` slots are fresh-painting and show `want` (the picture is live and right).
    pub fn live(&self, n: usize, want: &Probe, oracle: bool) -> bool {
        let tail = &self.frames[self.frames.len().saturating_sub(n)..];
        tail.len() == n
            && tail.iter().all(|f| f.probe.as_ref() == Some(want))
            && (!oracle || tail.first().map(|f| f.b) != tail.last().map(|f| f.b))
    }

    pub fn sup(&self) -> Value {
        self.e.supervisor().unwrap_or(Value::Null)
    }

    pub fn ctl_ok(&self, args: &[&str]) -> Result<Value, String> {
        ctl_ok(&self.e, args)
    }

    /// This channel as an injection target ([`inject`]).
    pub fn target(&self) -> Target<'_> {
        Target {
            e: &self.e,
            fixtures: &self.fixtures,
        }
    }

    /// Import, load and play one graphic.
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

    pub fn stop(mut self) -> Result<(), String> {
        self.pump();
        self.tail.sweep();
        self.e.stop()
    }
}

/// Put the scene on air and bump the probe [`BUMPS`] times.
pub fn on_air(ch: &Channel, p: &Paths, scene: Scene) -> Result<(), String> {
    let bb = p.fixtures.join("basketball-ograf-package");
    if scene == Scene::OnAir {
        ch.put(&bb.join("bball-scorebug"), "10", None)?;
        ch.put(&bb.join("bball-ticker"), "20", None)?;
        ch.put(&bb.join("bball-sponsor-bug"), "30", None)?;
        ch.put(&p.fixtures.join("frame-oracle"), ORACLE_LAYER, None)?;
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

/// `(pid, ppid, command)` for every process (`ps -A -ww`).
#[cfg(unix)]
fn ps_rows() -> Vec<(u32, u32, String)> {
    // `-ww`: procps truncates `command` to 80 columns when piped, cutting `--type=` off the
    // long CI helper paths.
    let Ok(out) = std::process::Command::new("ps")
        .args(["-A", "-ww", "-o", "pid=,ppid=,command="])
        .output()
    else {
        return vec![];
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let a = it.next()?.parse().ok()?;
            let b = it.next()?.parse().ok()?;
            let rest = l.trim_start();
            let rest = rest[rest.find(char::is_whitespace)?..].trim_start();
            let rest = rest[rest.find(char::is_whitespace)?..].trim_start();
            Some((a, b, rest.to_owned()))
        })
        .collect()
}

/// `pid` and its descendants (CEF helpers are its children; walk the tree to be safe).
#[cfg(unix)]
fn tree(rows: &[(u32, u32, String)], pid: u32) -> Vec<u32> {
    let mut tree = vec![pid];
    loop {
        let more: Vec<u32> = rows
            .iter()
            .filter(|(c, pp, _)| tree.contains(pp) && !tree.contains(c))
            .map(|(c, _, _)| *c)
            .collect();
        if more.is_empty() {
            return tree;
        }
        tree.extend(more);
    }
}

/// Child processes of `pid` whose command line has `--type=<ty>` (CEF helpers).
#[cfg(unix)]
pub fn helpers(pid: u32, ty: &str) -> Vec<u32> {
    let rows = ps_rows();
    let tree = tree(&rows, pid);
    let flag = format!("--type={ty}");
    let direct: Vec<u32> = rows
        .iter()
        .filter(|(c, _, cmd)| *c != pid && tree.contains(c) && cmd.contains(&flag))
        .map(|(c, _, _)| *c)
        .collect();
    if !direct.is_empty() || !cfg!(target_os = "linux") {
        return direct;
    }
    if ty == "gpu-process" {
        // The zygote rule found the process but stopping it did not stop paints on CI linux
        // (2026-11-28). The display compositor that produces OSR frames runs on a thread
        // named `VizCompositorThread` (comm truncated to 15 bytes); pick the child hosting it.
        let viz: Vec<u32> = tree
            .iter()
            .copied()
            .filter(|&c| c != pid)
            .filter(|&c| {
                threads(c)
                    .iter()
                    .any(|t| t.starts_with("VizCompositorTh") || t == "GpuWatchdog")
            })
            .collect();
        if !viz.is_empty() {
            return viz;
        }
    }
    zygote_children(&rows, pid, ty)
}

/// Linux: the thread names of `pid` (`/proc/<pid>/task/*/comm`); empty elsewhere.
#[cfg(unix)]
pub fn threads(pid: u32) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = dir
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("comm")).ok())
        .map(|s| s.trim().to_string())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Linux: Chromium forks renderer and GPU processes from its zygotes, so their command line
/// stays the zygote's (`--type=zygote`; CI linux, 2026-11-28). The browser starts two
/// zygotes: the sandboxed one forks the renderers, the `--no-zygote-sandbox` one forks the
/// GPU process. A child of a zygote that is itself a zygote is therefore a renderer or the
/// GPU process by which zygote it came from. The injection checks itself: SIGSTOP of the
/// wrong process would not raise the expected K2g/K2 record and the case fails.
#[cfg(unix)]
fn zygote_children(rows: &[(u32, u32, String)], pid: u32, ty: &str) -> Vec<u32> {
    let zygote = |cmd: &str| cmd.contains("--type=zygote");
    let unsandboxed = |cmd: &str| cmd.contains("--no-zygote-sandbox");
    let want_unsandboxed = match ty {
        "renderer" => false,
        "gpu-process" => true,
        _ => return Vec::new(),
    };
    let roots: Vec<u32> = rows
        .iter()
        .filter(|(_, pp, cmd)| *pp == pid && zygote(cmd) && unsandboxed(cmd) == want_unsandboxed)
        .map(|(c, _, _)| *c)
        .collect();
    rows.iter()
        .filter(|(_, pp, cmd)| roots.contains(pp) && zygote(cmd))
        .map(|(c, _, _)| *c)
        .collect()
}

/// What `ps` shows under `pid`, for an injection that found no helper to hit.
#[cfg(unix)]
pub fn tree_text(pid: u32) -> String {
    let rows = ps_rows();
    let tree = tree(&rows, pid);
    let lines: Vec<String> = rows
        .iter()
        .filter(|(c, _, _)| tree.contains(c))
        .map(|(c, pp, cmd)| {
            let cmd: String = cmd.chars().take(160).collect();
            format!("{c} (ppid {pp}) {cmd}")
        })
        .collect();
    format!(
        "{} process(es) under pid {pid} of {} listed: [{}]",
        lines.len(),
        rows.len(),
        lines.join(" | ")
    )
}

/// The GL/ANGLE/GPU-mode switches on `pid`'s command line (K2g diagnostics on macOS CI).
#[cfg(unix)]
pub fn gl_flags(pid: u32) -> Vec<String> {
    ps_rows()
        .into_iter()
        .find(|(c, _, _)| *c == pid)
        .map(|(_, _, cmd)| {
            cmd.split_whitespace()
                .filter(|a| {
                    [
                        "--use-gl",
                        "--use-angle",
                        "--disable-gpu",
                        "--gpu-",
                        "--enable-gpu",
                    ]
                    .iter()
                    .any(|p| a.starts_with(p))
                })
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(unix)]
pub fn signal(pid: u32, sig: &str) -> Result<(), String> {
    let st = std::process::Command::new("kill")
        .args([sig, &pid.to_string()])
        .status()
        .map_err(|e| e.to_string())?;
    if st.success() {
        Ok(())
    } else {
        Err(format!("kill {sig} {pid}: {st}"))
    }
}

/// SIGKILL every pid, never stopping at one that is already gone: a CEF renderer has two
/// `--type=renderer` helpers and one can end on its own between the listing and the kill
/// (M2-mini run 20261130T204303Z). Returns (killed, gone).
#[cfg(unix)]
fn kill_all(pids: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let mut killed = Vec::new();
    let mut gone = Vec::new();
    for &p in pids {
        match signal(p, "-KILL") {
            Ok(()) => killed.push(p),
            Err(_) => gone.push(p),
        }
    }
    (killed, gone)
}

/// Each pid with the `--renderer-client-id=<n>` from its command line (empty when it has none:
/// CI linux's zygote-forked renderers keep the zygote's line), to name a vanished helper.
#[cfg(unix)]
fn client_ids(pids: &[u32]) -> Vec<(u32, String)> {
    let rows = ps_rows();
    pids.iter()
        .map(|&p| {
            let id = rows
                .iter()
                .find(|(c, _, _)| *c == p)
                .and_then(|(_, _, cmd)| {
                    cmd.split_whitespace()
                        .find_map(|a| a.strip_prefix("--renderer-client-id="))
                })
                .unwrap_or_default()
                .to_owned();
            (p, id)
        })
        .collect()
}

/// What an injection leaves behind: `t0`, a stopped process to reap after, and the action the
/// injection interrupted, whose result is checked once the picture is back.
pub struct Injected {
    pub t0: u64,
    pub stopped: Option<u32>,
    pub interrupted: Option<Interrupted>,
}

/// The action a mid-intro injection interrupted (ADR 0079), with what was true at `t0`.
pub struct Interrupted {
    pub play: std::thread::JoinHandle<Result<Value, String>>,
    /// The `play` request had not returned when the injection landed: the intro was running.
    pub pending_at_kill: bool,
    /// The standby's `lastAppliedSeq` was below the play's seq then: it was mid-intro too.
    pub standby_before_at_kill: Option<bool>,
    /// The mid-intro kinds: how many supervisor records there were before the play; a record
    /// from that index on with `detectedNs < t0` is the active failing on its own, not the
    /// injection (for `k3a-mid-intro` the injection's own K3a comes ≈ 1.5 s after `t0`).
    pub records_before: usize,
    /// `kill-mid-intro`: the render helpers listed before the play, with their
    /// `--renderer-client-id`. Empty for the other kinds.
    pub listed: Vec<(u32, String)>,
    /// `kill-mid-intro`: listed helpers whose kill failed (already gone). Empty otherwise.
    pub gone: Vec<u32>,
    /// `kill-mid-intro`: listed helpers the kill reached. Empty for the other kinds.
    pub killed: Vec<u32>,
}

impl Injected {
    #[cfg(unix)]
    fn at(t0: u64) -> Injected {
        Injected {
            t0,
            stopped: None,
            interrupted: None,
        }
    }
}

/// The render subprocesses of the active renderer, for a K2.
#[cfg(unix)]
fn render_processes(ch: &Target) -> Result<Vec<u32>, String> {
    let pid = ch.sup()["activePid"]
        .as_u64()
        .map(|p| p as u32)
        .ok_or("no active renderer pid".to_string())?;
    let pids = helpers(pid, "renderer");
    if pids.is_empty() {
        return Err(format!(
            "no render subprocess under the active renderer; {}",
            tree_text(pid)
        ));
    }
    Ok(pids)
}

/// The mid-intro kinds (ADR 0079): put the graphic on [`MATCHUP_LAYER`] (a fresh load, so every
/// run starts its intro at step 0), wait until the standby holds it too, `play` it, and
/// [`MID_INTRO`] later hit the active alone (K2: its render subprocess; K1: the whole renderer;
/// K3a: `hang 3000`, a control-socket fault on the active renderer, never a journaled action,
/// so the standby never runs it). The `play` is still unanswered then: the promoted page must
/// answer it. Whether it really was is recorded (`pending_at_kill`) and judged.
#[cfg(unix)]
fn inject_mid_intro(ch: &Target, kind: Kind) -> Result<Injected, String> {
    let dir = ch
        .fixtures
        .join(kind.mid_intro_graphic().ok_or("not a mid-intro kind")?);
    if !dir.is_dir() {
        return Err(format!(
            "{}: the {} fixture is not here (a repo-only conformance fixture)",
            dir.display(),
            kind.label()
        ));
    }
    let m = ch.e.import(&dir)?;
    ch.ctl_ok(&["load", MATCHUP_LAYER, &m])?;
    // The standby loads it too; a kill before it has is today's "behind", not this kind's case.
    let caught_up = |v: &Value| {
        let last = v["lastSeq"].as_u64().unwrap_or(0);
        let sb = v["standbyInc"].as_u64();
        v["standbyReady"] == true
            && v["pages"].as_array().is_some_and(|ps| {
                ps.iter().any(|p| {
                    p["inc"].as_u64() == sb
                        && p["role"] == "program"
                        && p["syncedSeq"]
                            .as_u64()
                            .unwrap_or(0)
                            .max(p["lastAppliedSeq"].as_u64().unwrap_or(0))
                            >= last
                })
            })
    };
    let t = Instant::now();
    while !caught_up(&ch.sup()) {
        if t.elapsed() > Duration::from_secs(15) {
            return Err(format!(
                "the standby did not catch up with the matchup load within 15 s: {}",
                ch.e.diagnose()
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // Found before the play so the kill lands on time (ps takes tens of ms). Their client ids,
    // the active's pid and the record count are read here too, for a helper gone at the kill.
    // The record count is taken for every mid-intro kind (review N3 of PR #9): a record before
    // `t0` is the active failing on its own whatever the injection.
    let v = ch.sup();
    let records_before = v["records"].as_array().map_or(0, Vec::len);
    let (active, listed) = if kind == Kind::KillMidIntro {
        let active = v["activePid"]
            .as_u64()
            .map(|p| p as u32)
            .ok_or("no active renderer pid".to_string())?;
        let pids = helpers(active, "renderer");
        if pids.is_empty() {
            return Err(format!(
                "no render subprocess under the active renderer; {}",
                tree_text(active)
            ));
        }
        (active, client_ids(&pids))
    } else {
        (0, vec![])
    };
    let pids: Vec<u32> = listed.iter().map(|(p, _)| *p).collect();
    let standby_inc = ch.sup()["standbyInc"].as_u64();
    let started = Instant::now();
    let play = ch.e.ctl_in_background(&["play", MATCHUP_LAYER]);
    std::thread::sleep(MID_INTRO.saturating_sub(started.elapsed()));
    let t0 = now_ns();
    let (killed, gone) = match kind {
        Kind::KillMidIntro => {
            // A helper listed before the play can have ended on its own by now; kill the rest
            // and judge the run as usual. Nothing killed means no injection happened.
            let (killed, gone) = kill_all(&pids);
            if killed.is_empty() {
                return Err(format!(
                    "kill-mid-intro: every listed render pid had exited before the kill \
                     (listed {listed:?}); {}",
                    tree_text(active)
                ));
            }
            if !gone.is_empty() {
                let ids: Vec<&str> = listed
                    .iter()
                    .filter(|(p, _)| gone.contains(p))
                    .map(|(_, id)| id.as_str())
                    .collect();
                eprintln!(
                    "s7a: kill-mid-intro: render pid(s) {gone:?} (client ids {ids:?}) had exited \
                     before the kill; killed {killed:?}"
                );
            }
            (killed, gone)
        }
        Kind::K3aMidIntro => {
            ch.e.ctl(&["hang", "3000"])?;
            (vec![], vec![])
        }
        _ => {
            ch.e.ctl(&["kill-renderer"])?;
            (vec![], vec![])
        }
    };
    // Read right after the injection: a `play` already answered would make this a run after
    // the intro, not inside it; a standby already past the play is not mid-intro either. The
    // bus's own view (`inspect`) is live; the supervisor's is published per 100 ms tick and
    // can trail the load by one seq.
    let pending_at_kill = !play.is_finished();
    let v = ch.e.ctl(&["inspect"]).unwrap_or(Value::Null);
    let play_seq = v["lastSeq"].as_u64().unwrap_or(0);
    let standby_before_at_kill = standby_inc.and_then(|sb| {
        v["pages"].as_array()?.iter().find_map(|p| {
            (p["inc"].as_u64() == Some(sb) && p["role"] == "program")
                .then(|| p["lastAppliedSeq"].as_u64().unwrap_or(0) < play_seq)
        })
    });
    Ok(Injected {
        t0,
        stopped: None,
        interrupted: Some(Interrupted {
            play,
            pending_at_kill,
            standby_before_at_kill,
            records_before,
            listed,
            gone,
            killed,
        }),
    })
}

/// Inject `kind` into the active renderer. S7b injects into the same engine from its
/// receiver-side channel ([`Channel::target`] / [`Target`]).
#[cfg(unix)]
pub fn inject(ch: &Target, kind: Kind) -> Result<Injected, String> {
    let active = || {
        ch.sup()["activePid"]
            .as_u64()
            .map(|p| p as u32)
            .ok_or("no active renderer pid".to_string())
    };
    match kind {
        Kind::K1 | Kind::Cold => {
            let t0 = now_ns();
            ch.e.ctl(&["kill-renderer"])?;
            Ok(Injected::at(t0))
        }
        Kind::K3a => {
            let t0 = now_ns();
            ch.e.ctl(&["hang", "3000"])?;
            Ok(Injected::at(t0))
        }
        Kind::K4 => {
            let t0 = now_ns();
            ch.e.ctl(&["hang-ui", "1500"])?;
            Ok(Injected::at(t0))
        }
        Kind::K2 => {
            let pids = render_processes(ch)?;
            let t0 = now_ns();
            for p in &pids {
                signal(*p, "-KILL")?;
            }
            Ok(Injected::at(t0))
        }
        Kind::KillMidIntro | Kind::KillMidIntroK1 | Kind::K3aMidIntro => inject_mid_intro(ch, kind),
        Kind::K2g | Kind::K2gStatic => {
            let pid = active()?;
            let pids = helpers(pid, "gpu-process");
            let Some(&gpu) = pids.first() else {
                return Err(format!(
                    "no GPU process under the active renderer; {}",
                    tree_text(pid)
                ));
            };
            let t0 = now_ns();
            signal(gpu, "-STOP")?;
            if cfg!(target_os = "linux") {
                // Which process was stopped, for a K2g that does not fire (CI linux).
                eprintln!(
                    "s7a: K2g stopped pid {gpu} of {pids:?} (browser {pid}); browser threads \
                     {:?}; stopped threads {:?}",
                    threads(pid),
                    threads(gpu)
                );
            } else {
                // macos-x64 CI: EGL fails there and the stop often does not stop paints. Which
                // GPU process was stopped and in which GL mode, from its command line.
                eprintln!(
                    "s7a: K2g stopped pid {gpu} of {pids:?} (browser {pid}); gpu flags {:?}",
                    gl_flags(gpu)
                );
            }
            Ok(Injected {
                t0,
                stopped: Some(gpu),
                interrupted: None,
            })
        }
    }
}

#[cfg(not(unix))]
pub fn inject(_ch: &Target, kind: Kind) -> Result<Injected, String> {
    // pending (D-019): Windows injection (TerminateProcess, NtSuspendProcess) comes with the
    // post-air Windows timing runs (TODO(M6), STATUS.md).
    Err(format!(
        "{}: injection on Windows is pending (D-019)",
        kind.label()
    ))
}

#[cfg(not(unix))]
pub fn signal(_pid: u32, _sig: &str) -> Result<(), String> {
    Err("pending (D-019)".into())
}

/// One run's measurements.
#[derive(Debug, Clone, Default)]
pub struct RunResult {
    pub detected_ms: Option<f64>,
    pub path: Option<String>,
    pub outage: dump::Outage,
    pub outage_ms: Option<f64>,
    pub indicator: String,
    pub eligibility: Value,
    pub error: Option<String>,
    /// On a failed run: the slots from 300 ms before `t0`, as `[k, patch B n, paintSeq,
    /// patch P correct]`, at most 400, for diagnosis.
    pub trace: Option<Value>,
    /// K2g/K2g-static with no record: fresh paints the output still received from 1 s after
    /// the GPU process was stopped. Non-zero = the stall never reached the paint path
    /// (ADR 0077), so there was nothing to detect.
    pub paints_after_stop: Option<u32>,
    /// The kill-mid-intro kinds: the interrupted `play`'s committed result (`statusCode`,
    /// `currentStep`) and the matchup instance's state afterwards, as the engine reports them.
    pub interrupted: Option<Value>,
    /// The kind of the supervisor record the run observed (`K2`, `K2g`, …), if any.
    pub record: Option<String>,
}

/// The dumped slots around an injection (see [`RunResult::trace`]).
fn trace(ch: &mut Channel, t0: u64) -> Option<Value> {
    ch.pump();
    let e = ch.epoch()?;
    let want = expected();
    let rows: Vec<Value> = ch
        .frames
        .iter()
        .filter(|f| e.t(f.k) + 300_000_000 >= t0)
        .take(400)
        .map(|f| json!([f.k, f.b, f.paint_seq, f.probe == Some(want)]))
        .collect();
    Some(json!({"t0Slot": rows.first().map(|r| r[0].clone()), "slots": rows}))
}

impl RunResult {
    fn json(&self, run: usize) -> Value {
        json!({
            "run": run,
            "detectedMs": self.detected_ms,
            "path": self.path,
            "outageMs": self.outage_ms,
            "heldSlots": self.outage.held,
            "wrongSlots": self.outage.wrong,
            "maxGapMs": self.outage.max_gap_ms,
            "gapsOver100ms": self.outage.gaps_over_100ms,
            "seamless": self.outage.seamless,
            "standbyIndicator": self.indicator,
            "standbyEligibility": self.eligibility,
            "error": self.error,
            "paintsAfterStop": self.paints_after_stop,
            "interrupted": self.interrupted,
            "record": self.record,
            "trace": self.trace,
        })
    }
}

/// The kill-mid-intro kinds' judging (ADR 0079), on top of the picture's: the run took the warm
/// path, the interrupted `play` committed 200 with `currentStep: 0` (the promoted page's own
/// answer: the engine makes no 504 for a live action it still holds pending), and the matchup
/// instance reads step 0 with nothing pending. For every mid-intro kind, a supervisor record
/// that arrived between the snapshot before the play and `t0` is the active failing on its
/// own, an engine finding: the run fails.
fn judge_mid_intro(ch: &Channel, kind: Kind, r: &mut RunResult, i: Interrupted, t0: u64) {
    let mut fail = |why: String| {
        if r.error.is_none() {
            r.error = Some(why);
        }
    };
    let records_before_injection: Vec<Value> = ch.sup()["records"].as_array().map_or(vec![], |a| {
        a.iter()
            .skip(i.records_before)
            .filter(|x| x["detectedNs"].as_u64() < Some(t0))
            .cloned()
            .collect()
    });
    if let Some(rec) = records_before_injection.first() {
        fail(format!(
            "the active page's renderer failed on its own before the injection (engine finding): {rec}"
        ));
    }
    if !i.pending_at_kill {
        fail("the kill landed after the intro had answered; not a mid-intro run".into());
    }
    if i.standby_before_at_kill == Some(false) {
        fail("the standby had already applied the play at the kill; not a mid-intro run".into());
    }
    if r.path.as_deref() != Some("warm") {
        fail(format!(
            "{} must take the warm path, got {:?}",
            kind.label(),
            r.path
        ));
    }
    let quarantined = ch.sup()["quarantined"].as_array().map_or(0, Vec::len);
    if quarantined > 0 {
        fail(format!(
            "nothing may be quarantined (a stalled active with a beating standby is K3a, not K3b): {quarantined} quarantined"
        ));
    }
    let result = match i.play.join() {
        Ok(Ok(v)) => v["result"].clone(),
        Ok(Err(e)) => json!({"error": e}),
        Err(_) => json!({"error": "the play thread panicked"}),
    };
    let instance =
        ch.e.ctl(&["inspect"])
            .ok()
            .and_then(|v| {
                v["instances"].as_array().and_then(|a| {
                    a.iter()
                        .find(|i| i["layer"].as_u64() == MATCHUP_LAYER.parse().ok())
                        .cloned()
                })
            })
            .unwrap_or(Value::Null);
    if result["statusCode"] != 200 || result["currentStep"] != 0 {
        fail(format!(
            "the interrupted play must commit 200 with currentStep 0 from the promoted page, got {result}"
        ));
    }
    if instance["phase"] != "loaded" || instance["currentStep"] != 0 || instance["pending"] != 0 {
        fail(format!(
            "after the recovery the matchup must read loaded at step 0 with nothing pending, got {instance}"
        ));
    }
    r.interrupted = Some(json!({
        "statusCode": result["statusCode"],
        "currentStep": result["currentStep"],
        "statusMessage": result["statusMessage"],
        "playPendingAtKill": i.pending_at_kill,
        "standbyBeforeAtKill": i.standby_before_at_kill,
        "quarantined": quarantined,
        "instance": {"phase": instance["phase"], "currentStep": instance["currentStep"], "pending": instance["pending"]},
        "listedPids": i.listed.iter().map(|(p, id)| json!({"pid": p, "clientId": id})).collect::<Vec<_>>(),
        "goneAtKill": i.gone,
        "killedPids": i.killed,
        "recordsBeforeInjection": records_before_injection,
    }));
}

/// Wait until the channel can take the next injection: picture live and right, standby ready
/// (warm kinds), and [`SPACING`] since the last recovery.
pub fn ready_for(ch: &mut Channel, kind: Kind, last: Option<Instant>) -> Result<(), String> {
    let t0 = Instant::now();
    let oracle = kind.scene() == Scene::OnAir;
    loop {
        ch.pump();
        let v = ch.sup();
        let spaced = last.is_none_or(|t| t.elapsed() >= SPACING);
        let standby = !kind.standby() || v["standbyReady"] == true;
        if spaced && standby && ch.live(30, &expected(), oracle) {
            return Ok(());
        }
        if t0.elapsed() > Duration::from_secs(60) {
            return Err(format!(
                "not ready for {} after 60 s (standbyReady {}, picture live {}): {}",
                kind.label(),
                v["standbyReady"],
                ch.live(30, &expected(), oracle),
                ch.e.diagnose()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// One injection and its measurement. `k2g_ok`: see [`record_matches`].
pub fn run_once(ch: &mut Channel, kind: Kind, k2g_ok: bool) -> RunResult {
    let mut r = RunResult::default();
    let before = ch.sup();
    r.indicator = before["standbyIndicator"].as_str().unwrap_or("").to_owned();
    r.eligibility = before["standbyEligibility"].clone();
    let Injected {
        t0,
        stopped,
        interrupted,
    } = match inject(&ch.target(), kind) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    measure(ch, kind, t0, stopped, k2g_ok, &mut r);
    if let Some(i) = interrupted {
        judge_mid_intro(ch, kind, &mut r, i, t0);
    }
    r
}

/// Whether a supervisor record of kind `rec` answers an injection of `kind`: the kind's own
/// record, or (`k2g_ok`, the `recovery/kill-mid-intro-k2` case only) `K2g` for
/// `kill-mid-intro`, since on a starved runner the 250 ms paint probe can beat the
/// render-process-terminated event. The S7a series passes `false` and stays strict.
fn record_matches(kind: Kind, rec: &str, k2g_ok: bool) -> bool {
    rec == kind.record() || (k2g_ok && kind == Kind::KillMidIntro && rec == "K2g")
}

/// The record, then 2 s of correct picture after the restore (≤ 15 s for a cold restore).
fn measure(
    ch: &mut Channel,
    kind: Kind,
    t0: u64,
    stopped: Option<u32>,
    k2g_ok: bool,
    r: &mut RunResult,
) {
    let n = ch.sup()["records"].as_array().map_or(0, |a| {
        a.iter()
            .filter(|x| x["detectedNs"].as_u64() < Some(t0))
            .count()
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut rec = Value::Null;
    while Instant::now() < deadline {
        ch.pump();
        let v = ch.sup();
        if let Some(x) = v["records"].as_array().and_then(|a| a.get(n)) {
            rec = x.clone();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if let Some(pid) = stopped {
        let _ = signal(pid, "-KILL");
    }
    if rec.is_null() {
        r.error = Some(format!("no {} record within 20 s", kind.record()));
        r.trace = trace(ch, t0);
        if matches!(kind, Kind::K2g | Kind::K2gStatic)
            && let Some(e) = ch.epoch()
        {
            r.paints_after_stop = Some(dump::paints_since(&ch.frames, &e, t0 + 1_000_000_000));
        }
        return;
    }
    r.record = rec["kind"].as_str().map(str::to_owned);
    if !record_matches(kind, r.record.as_deref().unwrap_or(""), k2g_ok) {
        r.error = Some(format!("expected a {} record, got {rec}", kind.record()));
    }
    r.path = rec["path"].as_str().map(str::to_owned);
    r.detected_ms = rec["detectedNs"]
        .as_u64()
        .map(|d| (d as f64 - t0 as f64) / 1e6);
    if kind.scene() == Scene::Static {
        return; // a static scene shows no fresh paint to time; detection only
    }
    let want = expected();
    let good = |f: &Frame| f.probe == Some(want);
    let t_end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < t_end {
        ch.until_slot(now_ns(), Duration::from_millis(500));
        let Some(e) = ch.epoch() else { break };
        let o = dump::outage(&ch.frames, &e, t0, good, STAY.as_nanos() as u64);
        if let Some(t1) = o.t1_ns {
            r.outage_ms = Some((t1 as f64 - t0 as f64) / 1e6);
            r.outage = o;
            return;
        }
        r.outage = o;
        std::thread::sleep(Duration::from_millis(200));
    }
    r.error
        .get_or_insert("the picture was not restored within 15 s".into());
}

pub fn pct(v: &[f64], p: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let i = ((p / 100.0) * (s.len() - 1) as f64).round() as usize;
    Some(s[i])
}

/// `runs` injections of one kind on a fresh engine; the kind's results object.
pub fn series(p: &Paths, kind: Kind, runs: usize, port: u16, reference: bool) -> Value {
    series_in(
        p,
        &format!("s7a-{}", kind.label()),
        kind,
        runs,
        port,
        reference,
        false,
    )
}

/// [`series`] with the engine in `p.work/<sub>`: a case's one-run series must not share the
/// kind's series dir, or its engine log replaces the series' (`S7A_KEEP_LOGS`). `k2g_ok`: see
/// [`record_matches`] (`true` only for the `recovery/kill-mid-intro-k2` case).
pub fn series_in(
    p: &Paths,
    sub: &str,
    kind: Kind,
    runs: usize,
    port: u16,
    reference: bool,
    k2g_ok: bool,
) -> Value {
    let mut rows = Vec::new();
    let mut results = Vec::new();
    let mut setup_error = None;
    match Channel::start(p, sub, port, kind.standby(), vec![]) {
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
                    let r = run_once(&mut ch, kind, k2g_ok);
                    last = Some(Instant::now());
                    eprintln!(
                        "s7a: {} run {}/{runs}: detected {:?} ms, outage {:?} ms, path {:?}{}",
                        kind.label(),
                        i + 1,
                        r.detected_ms.map(|x| x.round()),
                        r.outage_ms.map(|x| x.round()),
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
    let clean = results.iter().all(|r| r.error.is_none());
    let verdict = match (line, reference) {
        (None, _) => "recorded (no fail line)".to_owned(),
        (Some(_), false) => "provisional (not reference hardware; not a pass)".to_owned(),
        (Some(_), true) => {
            if clean && within == Some(runs) && results.len() == runs {
                "pass".to_owned()
            } else {
                "FAIL".to_owned()
            }
        }
    };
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
            "heldSlotsMax": results.iter().map(|r| r.outage.held).max(),
            "runsWithGapsOver100ms": results.iter().filter(|r| r.outage.gaps_over_100ms > 0).count(),
            "paths": results.iter().filter_map(|r| r.path.clone()).collect::<Vec<_>>(),
            "failLineMs": line,
            "withinFailLine": within,
            "verdict": verdict,
        }
    })
}

/// The static-scene control (§2.13.6, E-057): `probe-static` alone on air for `seconds` with a
/// warm standby. No `PaintStall` (no record at all), and the paint probe's full-view
/// `invalidate` under external begin-frame keeps producing paints (the dump's `paintSeq`
/// advances at least once a second although nothing on the page changes).
pub fn static_control(p: &Paths, seconds: u64, port: u16) -> (Vec<String>, Value) {
    let mut f = Vec::new();
    let mut info = json!({});
    let r = (|| -> Result<(), String> {
        let mut ch = Channel::start(p, "s7a-static", port, true, vec![])?;
        on_air(&ch, p, Scene::Static)?;
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(20) && ch.sup()["standbyReady"] != true {
            std::thread::sleep(Duration::from_millis(200));
        }
        ch.until_slot(now_ns() + 500_000_000, Duration::from_secs(5));
        // Counted as slots arrive: `Channel::pump` keeps only the last 90 s of a 10 min run.
        let mut tally = dump::Windows::new(
            ch.epoch()
                .map_or(60, |e| e.num.div_ceil(e.den.max(1)).max(1)),
            ch.frames.last(),
        );
        let (mut slots, mut wrong) = (0usize, 0usize);
        let mut count = |frames: &[dump::Frame], tally: &mut dump::Windows| {
            for x in tally.add(frames) {
                slots += 1;
                wrong += usize::from(x.probe != Some(expected()));
            }
        };
        let t_end = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < t_end {
            std::thread::sleep(Duration::from_secs(1));
            ch.pump();
            count(&ch.frames, &mut tally);
        }
        // Read what the output wrote up to the end (the dump trails the slot clock).
        ch.until_slot(now_ns(), Duration::from_secs(5));
        count(&ch.frames, &mut tally);
        // One-second windows of the *slot* clock, not of the harness's wall clock: on a slow
        // host the dump trails by more than a second at times, and a wall-clock window then
        // saw no new slot although the output had painted (CI macos-arm64).
        let per_window = tally.paints();
        let v = ch.sup();
        let records = crate::inconclusive::labels(&v);
        if !records.is_empty() {
            f.push(format!(
                "static scene: recoveries {records:?} (a false detection)"
            ));
        }
        if wrong > 0 || slots == 0 {
            f.push(format!(
                "static scene: {wrong} of {slots} slots did not show the probe's state"
            ));
        }
        let idle = per_window.iter().filter(|n| **n == Some(0)).count();
        let unseen = per_window.iter().filter(|n| n.is_none()).count();
        if per_window.len() == unseen || idle > 0 {
            f.push(format!(
                "paint probe: {idle} of {} one-second windows had no paint (invalidate under external begin-frame must yield one; {unseen} windows had no dumped slot)",
                per_window.len()
            ));
        }
        let seen: Vec<u64> = per_window.iter().flatten().copied().collect();
        info = json!({
            "seconds": seconds,
            "slots": slots,
            "recoveries": records,
            "paintsPerSecond": {"min": seen.iter().min(), "max": seen.iter().max()},
            "windowsWithoutADumpedSlot": unseen,
        });
        if !f.is_empty() {
            f.push(ch.e.diagnose());
        }
        ch.stop()
    })();
    if let Err(e) = r {
        f.push(e);
    }
    (f, info)
}

struct Args {
    runs: usize,
    kinds: Vec<Kind>,
    static_seconds: u64,
    cases: bool,
    calibrate: bool,
    reference: bool,
    out: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        runs: 20,
        kinds: Kind::ALL.to_vec(),
        static_seconds: 600,
        cases: false,
        calibrate: false,
        reference: false,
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
            "--static-seconds" => {
                a.static_seconds = val()?
                    .parse()
                    .map_err(|_| "--static-seconds: not a number")?;
            }
            "--cases" => a.cases = true,
            "--calibrate-scorebug" => a.calibrate = true,
            "--reference" => a.reference = true,
            "--out" => a.out = Some(val()?.into()),
            other => return Err(format!("s7a: unknown argument {other}")),
        }
    }
    Ok(a)
}

/// `noplayout-conformance s7a …`: the whole S7a run; prints and writes one results JSON.
pub fn main(p: &Paths, args: &[String]) -> Result<bool, String> {
    let a = parse(args)?;
    if a.calibrate {
        // A dev aid, not part of the results: where the scorebug's score and clock are.
        let v = cases::receiver::calibrate(p, 18779)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?
        );
        return Ok(true);
    }
    let started = now_ns();
    let mut kinds = Vec::new();
    for (i, k) in a.kinds.iter().enumerate() {
        eprintln!("s7a: {} × {}", k.label(), a.runs);
        kinds.push(series(p, *k, a.runs, 18780 + i as u16, a.reference));
    }
    let (static_fails, static_info) = if a.static_seconds > 0 {
        eprintln!("s7a: static-scene control, {} s", a.static_seconds);
        static_control(p, a.static_seconds, 18790)
    } else {
        (vec![], json!("skipped"))
    };
    let case_results = if a.cases {
        cases::all(p, 18791)
    } else {
        vec![]
    };
    let ok = static_fails.is_empty()
        && case_results
            .iter()
            .all(|c| c["failures"].as_array().is_some_and(|f| f.is_empty()));
    let out = json!({
        "s7a": {
            "reference": a.reference,
            "label": if a.reference { "reference run" } else { "provisional: not reference hardware, not a pass" },
            "receiver": "output-process slot dump (M1 has no NDI; t1 is the output slot time T_k, not an NDI receiver's arrival)",
            "t0": "harness monotonic reading immediately before the injection (before the ctl request for K1/K3a/K4/cold)",
            "elapsedS": (now_ns() - started) as f64 / 1e9,
            "kinds": kinds,
            "staticScene": {"failures": static_fails, "info": static_info},
            "cases": case_results,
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

#[cfg(all(test, unix))]
mod tests {
    use super::kill_all;
    use std::process::Command;

    /// A pid that has already exited (and is reaped, so `kill` says it does not exist).
    fn gone_pid() -> u32 {
        let mut c = Command::new("true").spawn().expect("spawn true");
        let pid = c.id();
        c.wait().expect("wait true");
        pid
    }

    /// `kill_all` kills every live pid whatever the position of a vanished one in the list.
    #[test]
    fn kill_all_kills_the_live_pids_past_a_vanished_one() {
        let mut live_a = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("spawn sleep");
        let mut live_b = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("spawn sleep");
        let gone = gone_pid();
        // The failing order for a kill loop that stops at its first error.
        assert_eq!(
            kill_all(&[gone, live_a.id()]),
            (vec![live_a.id()], vec![gone])
        );
        assert_eq!(
            kill_all(&[live_b.id(), gone]),
            (vec![live_b.id()], vec![gone])
        );
        // Reap: both sleeps must be dead (SIGKILL), not still running.
        assert!(!live_a.wait().expect("wait sleep a").success());
        assert!(!live_b.wait().expect("wait sleep b").success());
    }
}

#[cfg(test)]
mod fail_line_tests {
    use super::{Kind, record_matches};

    /// Review S2 (PR #9): `kill-mid-intro`'s conformance case accepts a `K2g` record (the paint
    /// probe beat the render-process-terminated event); the S7a series and every other kind stay
    /// strict.
    #[test]
    fn record_matching_accepts_k2g_only_for_the_kill_mid_intro_case() {
        for k in Kind::KNOWN {
            for ok in [false, true] {
                assert!(
                    record_matches(k, k.record(), ok),
                    "{} own record",
                    k.label()
                );
                assert!(!record_matches(k, "K9", ok), "{} unknown record", k.label());
            }
        }
        assert!(record_matches(Kind::KillMidIntro, "K2g", true));
        assert!(
            !record_matches(Kind::KillMidIntro, "K2g", false),
            "the S7a series stays strict"
        );
        assert!(
            !record_matches(Kind::K2, "K2g", true),
            "plain K2 stays strict"
        );
        assert!(!record_matches(Kind::KillMidIntroK1, "K2g", true));
        assert!(!record_matches(Kind::KillMidIntro, "K1", true));
    }

    /// PLAN §2.13.5: every warm kind that is judged has its line, `k3a-mid-intro` included
    /// (K3a line + D-030's 1 s window, ADR 0079); K2/K2g/cold are recorded only.
    #[test]
    fn each_kind_has_the_plan_fail_line() {
        let want = |k: Kind| match k {
            Kind::K1 | Kind::KillMidIntro | Kind::KillMidIntroK1 => Some(500.0),
            Kind::K3a | Kind::K4 => Some(1000.0),
            Kind::K3aMidIntro => Some(2000.0),
            Kind::K2 | Kind::K2g | Kind::K2gStatic | Kind::Cold => None,
        };
        for k in Kind::KNOWN {
            assert_eq!(k.fail_line_ms(), want(k), "{}", k.label());
        }
    }
}
