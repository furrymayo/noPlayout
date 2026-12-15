//! `noplayout-conformance [conformance | negative | pixels | recovery | all] [--bless] [--only NAME]
//! [--bin DIR] [--host DIR]`: M1 tasks 9 and 10 against the built engine, output process and CEF
//! renderer (`cargo xtask conformance` builds them first). Exit 0 when everything passes,
//! including the negative controls failing as they must. Candidate PNGs
//! of failed or missing goldens, and `report.json`, go to `target/conformance/`; `--bless`
//! writes the goldens instead.

mod conformance;
mod engine;
mod inconclusive;
mod pixels;
mod recovery;
mod s7a;
mod s7b;
#[cfg(test)]
mod s7b_review_probes;
#[cfg(test)]
mod tests;
mod witness;

use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

const EBU: [&str; 9] = [
    "bar-chart",
    "headline",
    "l3rd-name",
    "minimal",
    "ograf-logo",
    "renderer-test",
    "responsive-lower-third",
    "scoreboard",
    "weather",
];
const BASKETBALL: [&str; 6] = [
    "bball-lower-third",
    "bball-matchup",
    "bball-scorebug",
    "bball-sponsor-bug",
    "bball-stat-card",
    "bball-ticker",
];
/// Basketball per-OS goldens may differ in this many pixels beyond ±2 LSB (text rasterisation
/// noise; measured 0–2 px run to run, ADR 0064).
const TEXT_GOLDEN_BUDGET: usize = 32;
/// The scorebug with a changed score, compared with the unchanged golden, must fail (ADR 0064).
const CHANGED_SCORE: &str = "bball-scorebug-changed-score";

/// Pixels a case may differ from its golden beyond ±2 LSB: geometry goldens (`shape`, and the
/// per-OS `gradient-shape`) none, Basketball text goldens [`TEXT_GOLDEN_BUDGET`].
fn budget(group: &str, name: &str) -> usize {
    if group == "shape" || name == "gradient-shape" {
        0
    } else {
        TEXT_GOLDEN_BUDGET
    }
}

/// A8's negative controls: the fixture's `fault` and the text its detector's failure must carry.
const NEGATIVE: [(&str, &str); 4] = [
    (
        "console-error",
        "console error: negative-control: deliberate console.error",
    ),
    (
        "uncaught",
        "negative-control: deliberate uncaught exception",
    ),
    ("status", "\"statusCode\":500"),
    ("wrong-step", "play #1: currentStep 1, expected 0"),
];

/// A negative control passes when the harness failed the graphic with the intended detector.
fn negative_verdict(fault: &str, detector: &str, failures: &[String]) -> Vec<String> {
    if failures.iter().any(|f| f.contains(detector)) {
        vec![]
    } else {
        vec![format!(
            "the harness did not fail `{fault}` with its detector ({detector}); got {failures:?}"
        )]
    }
}

/// An injected S7a case's numbers on its line (its `info` is the run, `RunResult::json`):
/// detection, outage and path. Empty for every other case.
fn run_extra(info: &serde_json::Value) -> String {
    match (info["detectedMs"].as_f64(), info["path"].as_str()) {
        (Some(d), Some(p)) => {
            let outage = info["outageMs"]
                .as_f64()
                .map_or("n/a".to_owned(), |o| format!("{o:.0} ms"));
            format!(" (detected {d:.0} ms, outage {outage}, {p})")
        }
        _ => String::new(),
    }
}

/// ADR 0180: replace the sequential `windowUtcMs` of the rows named in `own` with the case's
/// own run window (S7a cases run as one batch before their rows print).
fn with_own_windows(report: &mut [serde_json::Value], own: &[(&str, serde_json::Value)]) {
    for (name, w) in own {
        if let Some(r) = report.iter_mut().find(|r| r["name"] == *name) {
            r["windowUtcMs"] = w.clone();
        }
    }
}

/// D-024 controls: kill the active renderer and wait (≤ 15 s) until the supervisor records it.
fn kill_and_wait(e: &engine::Engine) {
    let n = e.recoveries().len();
    let _ = e.ctl(&["kill-renderer"]);
    let t0 = std::time::Instant::now();
    while e.recoveries().len() == n && t0.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A shared-engine group's D-024 state: how many fresh engines it started, and how many
/// recovery records the current engine had when last read (so a record landing between two
/// cases is attributed to the next case, never lost).
struct Group {
    fresh: u16,
    seen: usize,
}

impl Group {
    fn new(e: &engine::Engine) -> Group {
        Group {
            fresh: 0,
            seen: e.recoveries().len(),
        }
    }
}

/// D-024 on a shared engine: run `case` on `*e`; if the supervisor recorded a renderer recovery
/// during it, start a fresh engine (it replaces `*e` for the rest of the group) and run the case
/// once more. `fail` builds the case's result when the fresh engine cannot start.
fn guarded_on<T>(
    e: &mut engine::Engine,
    g: &mut Group,
    start: &dyn Fn(u16) -> Result<engine::Engine, String>,
    fail: impl Fn(String) -> T,
    mut case: impl FnMut(&engine::Engine) -> T,
) -> inconclusive::Guarded<T> {
    inconclusive::guarded(|again| {
        if again {
            g.fresh += 1;
            // Stop the old engine first: at most one engine at a time (C6, ADR 0070).
            let _ = e.shut();
            match start(g.fresh) {
                Ok(n) => {
                    *e = n;
                    g.seen = e.recoveries().len();
                }
                Err(x) => {
                    return inconclusive::Run {
                        recoveries: vec![],
                        result: fail(format!("re-run: cannot start a fresh engine: {x}")),
                    };
                }
            }
        }
        let result = case(e);
        let mut recoveries = e.recoveries();
        let now = recoveries.len();
        recoveries.drain(..g.seen.min(now));
        g.seen = g.seen.max(now);
        inconclusive::Run { recoveries, result }
    })
}

/// D-024 for a pixel capture (each run has its own engine): the capture that counts, or the
/// two-recoveries failure, and the note naming an inconclusive first run (added to `reruns`).
fn capture_guarded(
    a: &Args,
    work: &Path,
    c: &pixels::Case,
    name: &str,
    reruns: &mut Vec<serde_json::Value>,
) -> (Result<pixels::Capture, String>, String) {
    let gd = inconclusive::guarded(|_| pixels::capture(&a.bin, &a.host, work, c));
    reruns.extend(gd.report(name));
    let note = gd.note();
    let result = match gd.failure() {
        None => gd.result,
        Some(f) => Err(match gd.result {
            Ok(_) => f,
            Err(x) => format!("{f}; re-run: {x}"),
        }),
    };
    (result, note)
}

struct Args {
    what: String,
    bless: bool,
    only: Option<String>,
    root: PathBuf,
    bin: PathBuf,
    host: PathBuf,
}

fn args() -> Result<Args, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = root.canonicalize().unwrap_or(root);
    let mut a = Args {
        what: "all".into(),
        bless: false,
        only: None,
        bin: std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .ok_or("cannot locate the binaries")?,
        host: root.join("web/dist/host"),
        root,
    };
    let mut it = std::env::args().skip(1);
    while let Some(s) = it.next() {
        match s.as_str() {
            "conformance" | "negative" | "pixels" | "recovery" | "all" => a.what = s,
            "--bless" => a.bless = true,
            "--only" => a.only = it.next(),
            "--bin" => a.bin = it.next().ok_or("--bin needs a value")?.into(),
            "--host" => a.host = it.next().ok_or("--host needs a value")?.into(),
            _ => return Err(format!("unknown argument {s}")),
        }
    }
    Ok(a)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("noplayout-conformance: {e}");
            ExitCode::from(2)
        }
    }
}

/// `s7a [--bin DIR] [--host DIR] [--fixtures DIR] [--work DIR] [harness args…]`; the kit
/// passes its own `bin/`, `host/` and `fixtures/`.
fn s7a_main(raw: &[String]) -> Result<bool, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = root.canonicalize().unwrap_or(root);
    let mut p = s7a::Paths {
        bin: std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .ok_or("cannot locate the binaries")?,
        host: root.join("web/dist/host"),
        fixtures: root.join("fixtures"),
        work: std::env::temp_dir().join(format!("np-s7a-{}", std::process::id())),
    };
    let mut rest = Vec::new();
    let mut it = raw.iter();
    while let Some(s) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{s} needs a value"));
        match s.as_str() {
            "--bin" => p.bin = val()?.into(),
            "--host" => p.host = val()?.into(),
            "--fixtures" => p.fixtures = val()?.into(),
            "--work" => p.work = val()?.into(),
            _ => rest.push(s.clone()),
        }
    }
    let r = s7a::main(&p, &rest);
    if std::env::var_os("NOPLAYOUT_S7A_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(&p.work);
    }
    r
}

/// `s7b [--bin DIR] [--host DIR] [--fixtures DIR] [--work DIR] [harness args…]`: recovery at an
/// NDI receiver (M2 task 9); the kit passes its own `bin/`, `host/` and `fixtures/`.
fn s7b_main(raw: &[String]) -> Result<bool, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = root.canonicalize().unwrap_or(root);
    let mut p = s7a::Paths {
        bin: std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .ok_or("cannot locate the binaries")?,
        host: root.join("web/dist/host"),
        fixtures: root.join("fixtures"),
        work: std::env::temp_dir().join(format!("np-s7b-{}", std::process::id())),
    };
    let mut rest = Vec::new();
    let mut it = raw.iter();
    while let Some(s) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{s} needs a value"));
        match s.as_str() {
            "--bin" => p.bin = val()?.into(),
            "--host" => p.host = val()?.into(),
            "--fixtures" => p.fixtures = val()?.into(),
            "--work" => p.work = val()?.into(),
            _ => rest.push(s.clone()),
        }
    }
    let r = s7b::main(&p, &rest);
    if std::env::var_os("NOPLAYOUT_S7B_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(&p.work);
    }
    r
}

fn run() -> Result<bool, String> {
    // `noplayout-conformance s7a …`: the paint-level recovery spike (own arguments, own JSON).
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.first().map(String::as_str) == Some("s7a") {
        return s7a_main(&raw[1..]);
    }
    if raw.first().map(String::as_str) == Some("s7b") {
        return s7b_main(&raw[1..]);
    }
    // `noplayout-conformance s7b-rejudge FILE [--out FILE]`: re-judge an S7b results JSON from
    // its per-run receiver excerpts (ADR 0110 round-2 amendment); offline, no engine.
    if raw.first().map(String::as_str) == Some("s7b-rejudge") {
        let file = raw.get(1).ok_or("s7b-rejudge needs a results JSON")?;
        let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        let doc: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("{file}: {e}"))?;
        let (report, ok) = s7b::rejudge(&doc)?;
        let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        match raw.get(2).map(String::as_str) {
            Some("--out") => {
                let out = raw.get(3).ok_or("--out needs a value")?;
                std::fs::write(out, &text).map_err(|e| format!("{out}: {e}"))?;
            }
            Some(other) => return Err(format!("s7b-rejudge: unknown argument {other}")),
            None => println!("{text}"),
        }
        return Ok(ok);
    }
    let a = args()?;
    let out = a.root.join("target/conformance");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    // Every engine's log, kept (and uploaded by CI) only when something failed.
    let logs = out.join("logs");
    let _ = std::fs::remove_dir_all(&logs);
    let _ = engine::LOGS.set(logs.clone());
    let stalls = witness::start(&logs);
    let work = std::env::temp_dir().join(format!("np-conformance-{}", std::process::id()));
    // `--only NAME`, or `--only PREFIX*` for every case whose name starts with PREFIX.
    let want = |n: &str| {
        a.only
            .as_deref()
            .is_none_or(|o| o == n || o.strip_suffix('*').is_some_and(|p| n.starts_with(p)))
    };
    let mut report = Vec::new();
    // D-024: every case that re-ran because a renderer recovery made its first run inconclusive.
    let mut reruns: Vec<serde_json::Value> = Vec::new();
    // D-025 (1): cases not exercised on this lane, neither ok nor FAIL (ADR 0069).
    let mut pending: Vec<serde_json::Value> = Vec::new();
    let mut ok = true;
    // ADR 0180: every row carries its wall-clock window (UTC ms), so CI can read the renderer's
    // own per-second stats for that case out of the kept engine logs. Cases run one after
    // another, so a row's window starts where the previous row's ended; S7a's rows print in
    // one burst after all of them ran, so they get their own run windows below instead.
    let mut since = noplayout_core::outputs::utc_ms();
    let mut own_windows: Vec<(&str, serde_json::Value)> = Vec::new();
    let mut line = |name: &str, fails: &[String], extra: &str| {
        ok &= fails.is_empty();
        println!(
            "{} {name}{extra}",
            if fails.is_empty() { "ok  " } else { "FAIL" }
        );
        for f in fails {
            println!("       {f}");
        }
        let now = noplayout_core::outputs::utc_ms();
        report.push(json!({"name": name, "failures": fails, "windowUtcMs": [since, now]}));
        since = now;
    };

    if a.what == "all" || a.what == "conformance" {
        let mut graphics: Vec<PathBuf> = EBU
            .iter()
            .map(|n| a.root.join("third_party/ograf/v1/examples").join(n))
            .collect();
        graphics.extend(
            BASKETBALL
                .iter()
                .map(|n| a.root.join("fixtures/basketball-ograf-package").join(n)),
        );
        graphics.push(a.root.join("tests/conformance/fixtures/step-unbounded"));
        graphics.retain(|g| want(&g.file_name().unwrap_or_default().to_string_lossy()));
        if !graphics.is_empty() {
            let start = |n: u16| {
                engine::Engine::start(engine::Opts {
                    bin: &a.bin,
                    host: &a.host,
                    port: if n == 0 { 18730 } else { 18750 + n },
                    dir: work.join(format!("conformance-{n}")),
                    env: vec![],
                })
            };
            let mut e = start(0)?;
            let mut grp = Group::new(&e);
            for (i, g) in graphics.iter().enumerate() {
                let n = g.file_name().unwrap_or_default().to_string_lossy();
                let gd = guarded_on(
                    &mut e,
                    &mut grp,
                    &start,
                    |x| conformance::Outcome {
                        name: n.to_string(),
                        actions: 0,
                        failures: vec![x],
                    },
                    |e| conformance::run(e, g, 10 + i as u32, None),
                );
                let name = format!("conformance/{}", gd.result.name);
                let mut fails = gd.result.failures.clone();
                fails.extend(gd.failure());
                let extra = format!(" ({} actions){}", gd.result.actions, gd.note());
                line(&name, &fails, &extra);
                reruns.extend(gd.report(&name));
            }
            e.stop()?;
        }
    }

    // A8: negative controls. The harness must fail a graphic that logs a console error, throws an
    // uncaught exception, answers non-200 or reports the wrong `currentStep`; each control
    // passes only if the matching detector fired.
    if a.what == "all" || a.what == "negative" {
        let controls: Vec<_> = NEGATIVE
            .iter()
            .filter(|(f, _)| want(&format!("negative-{f}")) || want("negative-control"))
            .collect();
        let d024: Vec<_> = [("recovery-once", 1), ("recovery-twice", 2)]
            .into_iter()
            .filter(|(c, _)| want(&format!("negative-{c}")) || want("negative-control"))
            .collect();
        if !controls.is_empty() || !d024.is_empty() {
            let dir = a.root.join("tests/conformance/fixtures/negative-control");
            let start = |n: u16| {
                engine::Engine::start(engine::Opts {
                    bin: &a.bin,
                    host: &a.host,
                    port: if n == 0 { 18731 } else { 18760 + n },
                    dir: work.join(format!("negative-{n}")),
                    env: vec![],
                })
            };
            let mut e = start(0)?;
            let mut grp = Group::new(&e);
            for (i, (fault, detector)) in controls.into_iter().enumerate() {
                let gd = guarded_on(
                    &mut e,
                    &mut grp,
                    &start,
                    |x| vec![x],
                    |e| {
                        let o = conformance::run(
                            e,
                            &dir,
                            10 + i as u32,
                            Some(&json!({"fault": fault})),
                        );
                        negative_verdict(fault, detector, &o.failures)
                    },
                );
                let name = format!("negative/{fault}");
                let mut fails = gd.result.clone();
                fails.extend(gd.failure());
                line(&name, &fails, &format!(" (must fail){}", gd.note()));
                reruns.extend(gd.report(&name));
            }
            // D-024 controls: a renderer killed during `minimal` (`kill-renderer`, K1). Killed in
            // the first run only, the case must re-run on a fresh engine and pass; killed in both
            // runs, it must fail as two recoveries in a row. Injected on purpose, so these are
            // not counted with the re-runs below.
            let minimal = a.root.join("third_party/ograf/v1/examples/minimal");
            for (k, (control, kills)) in d024.into_iter().enumerate() {
                let mut run = 0;
                let gd = guarded_on(
                    &mut e,
                    &mut grp,
                    &start,
                    |x| vec![x],
                    |e| {
                        run += 1;
                        if run <= kills {
                            kill_and_wait(e);
                        }
                        conformance::run(e, &minimal, 20 + k as u32, None).failures
                    },
                );
                let fails = match (kills, gd.failure()) {
                    (1, None) if gd.rerun_after.is_some() && gd.result.is_empty() => vec![],
                    (2, Some(_)) => vec![],
                    _ => vec![format!(
                        "D-024 not applied: first run recoveries {:?}, re-run recoveries {:?}, failures {:?}",
                        gd.rerun_after, gd.twice, gd.result
                    )],
                };
                let must = if kills == 1 {
                    " (must re-run once and pass)"
                } else {
                    " (must fail: two in a row)"
                };
                line(
                    &format!("negative/{control}"),
                    &fails,
                    &format!("{must}{}", gd.note()),
                );
            }
            e.stop()?;
        }
    }

    if a.what == "all" || a.what == "pixels" {
        let os = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        let fx = a.root.join("tests/conformance/fixtures");
        let bb = a.root.join("fixtures/basketball-ograf-package");
        let goldens = a.root.join("tests/conformance/goldens");
        let mut cases: Vec<(String, pixels::Case)> = Vec::new();
        for n in ["alpha-ramp", "gradient-shape"] {
            cases.push((
                // The ramp is exact on every OS; the shape fixture's geometry antialiasing differs
                // between rasterisers (Metal vs software GL: about 2,900 edge pixels), so it is
                // per-OS like the text.
                if n == "alpha-ramp" {
                    "shape".into()
                } else {
                    os.clone()
                },
                pixels::Case {
                    name: n,
                    dir: fx.join(n),
                    data: None,
                    update: None,
                    settle: Duration::from_millis(500),
                    frames: 2,
                    before_play: false,
                },
            ));
        }
        for n in BASKETBALL {
            cases.push((
                os.clone(),
                pixels::Case {
                    name: n,
                    dir: bb.join(n),
                    // The ticker cycles items on a timer; paused, it shows its first item.
                    data: (n == "bball-ticker").then(|| json!({"paused": true})),
                    update: None,
                    settle: Duration::from_millis(3000),
                    frames: 2,
                    before_play: false,
                },
            ));
        }
        for (group, c) in cases.iter().filter(|(_, c)| want(c.name)) {
            let name = format!("pixels/{group}/{}", c.name);
            let (cap, note) = capture_guarded(&a, &work, c, &name, &mut reruns);
            let cap = match cap {
                Ok(cap) => cap,
                Err(e) => {
                    line(&name, &[e], &note);
                    continue;
                }
            };
            let Some(img) = cap.frames.last() else {
                line(&name, &["no frames dumped".into()], &note);
                continue;
            };
            let mut fails = if c.name == "alpha-ramp" {
                pixels::check_ramp(img)
            } else {
                vec![]
            };
            let golden = goldens.join(group).join(format!("{}.png", c.name));
            let candidate = out
                .join("candidates")
                .join(group)
                .join(format!("{}.png", c.name));
            let mut extra = String::new();
            if a.bless {
                pixels::write_png(&golden, img)?;
                extra = " (blessed)".into();
            } else if !golden.exists() {
                pixels::write_png(&candidate, img)?;
                fails.push(format!(
                    "no golden {group}/{}.png; candidate written",
                    c.name
                ));
            } else {
                let budget = budget(group, c.name);
                let (bad, worst) = pixels::diff(img, &pixels::read_png(&golden)?, 2);
                extra = format!(" ({bad} px beyond ±2, max diff {worst})");
                if bad > budget {
                    pixels::write_png(&candidate, img)?;
                    fails.push(format!(
                        "{bad} pixels beyond ±2 LSB (budget {budget}); candidate written"
                    ));
                }
            }
            line(&name, &fails, &format!("{extra}{note}"));
        }
        // Negative control: a changed score must not pass the scorebug's golden.
        if want(CHANGED_SCORE) && !a.bless {
            let name = format!("pixels/{os}/{CHANGED_SCORE}");
            let golden = goldens.join(&os).join("bball-scorebug.png");
            let c = pixels::Case {
                name: CHANGED_SCORE,
                dir: bb.join("bball-scorebug"),
                data: None,
                update: Some(json!({"awayScore": 77, "homeScore": 88})),
                settle: Duration::from_millis(3000),
                frames: 2,
                before_play: false,
            };
            let mut extra = " (must differ from bball-scorebug's golden)".to_owned();
            let (cap, note) = capture_guarded(&a, &work, &c, &name, &mut reruns);
            let fails = match (pixels::read_png(&golden), cap) {
                (Err(e), _) => vec![format!("no golden to compare with: {e}")],
                (_, Err(e)) => vec![e],
                (Ok(g), Ok(cap)) => match cap.frames.last() {
                    None => vec!["no frames dumped".into()],
                    Some(img) => {
                        let (bad, _) = pixels::diff(img, &g, 2);
                        let budget = budget(&os, "bball-scorebug");
                        extra = format!(" ({bad} px beyond ±2; must exceed {budget})");
                        if bad > budget {
                            vec![]
                        } else {
                            vec![format!(
                                "a changed score differs in only {bad} px (budget {budget}): the golden compare cannot see it"
                            )]
                        }
                    }
                },
            };
            line(&name, &fails, &format!("{extra}{note}"));
        }
        if want("scorebug-sequence") {
            let c = pixels::Case {
                name: "scorebug-sequence",
                dir: bb.join("bball-scorebug"),
                data: None,
                update: None,
                settle: Duration::from_millis(300),
                frames: 40,
                before_play: true,
            };
            let name = "pixels/scorebug-sequence";
            let (cap, note) = capture_guarded(&a, &work, &c, name, &mut reruns);
            let fails = match cap {
                Ok(cap) => pixels::check_scorebug(&cap.frames),
                Err(e) => vec![e],
            };
            line(
                name,
                &fails,
                &format!(" (40 slots across the entry animation){note}"),
            );
        }
    }

    if a.what == "all" || a.what == "recovery" {
        let sb = a
            .root
            .join("fixtures/basketball-ograf-package/bball-scorebug");
        for (n, f) in [
            (
                "warm-and-loop-guard",
                recovery::warm as fn(&Path, &Path, &Path, &Path) -> recovery::Outcome,
            ),
            ("cold-no-standby", recovery::cold),
            ("output-recycle", recovery::output),
        ] {
            if want(n) {
                let o = f(&a.bin, &a.host, &work, &sb);
                line(o.name, &o.failures, "");
            }
        }
        if want("poison-action") {
            let g = a.root.join("tests/conformance/fixtures/poison-action");
            let o = recovery::poison(&a.bin, &a.host, &work, &g);
            line(o.name, &o.failures, "");
        }
        // S7a's functional cases (§2.13.6): K2/K2g injection, the probe declarations and their
        // negative control, the Basketball timed-message cases. No timing is asserted.
        let paths = s7a::Paths {
            bin: a.bin.clone(),
            host: a.host.clone(),
            fixtures: a.root.join("fixtures"),
            work: work.join("s7a"),
        };
        for c in s7a::cases::ci(&paths, 18800, &want) {
            // A receiver reference engine that recovered was replaced (D-024, ADR 0070 §4).
            for r in c.info["referenceReruns"].as_array().into_iter().flatten() {
                reruns.push(json!({
                    "name": format!("{} (reference)", c.name),
                    "firstRunRecoveries": r["records"],
                    "rerunRecoveries": [],
                }));
            }
            match c.pending() {
                Some(why) => {
                    println!("pend {}: {why}", c.name);
                    pending.push(json!({"name": c.name, "why": why}));
                }
                None => {
                    line(c.name, &c.failures, &run_extra(&c.info));
                    if let Some(w) = c.info.get("windowUtcMs") {
                        own_windows.push((c.name, w.clone()));
                    }
                }
            }
        }
        if want("recovery/static-scene") {
            // 60 s here; the S7a run's own control is 10 min (PLAN §2.13.6).
            let (f, _) = s7a::static_control(&paths, 60, 18799);
            line(
                "recovery/static-scene (60 s, no false PaintStall, paint probe answers)",
                &f,
                "",
            );
        }
    }

    let _ = std::fs::remove_dir_all(&work);
    // NOPLAYOUT_CONFORMANCE_KEEP_LOGS=1 keeps them after a clean run too (local diagnosis).
    if ok && reruns.is_empty() && std::env::var_os("NOPLAYOUT_CONFORMANCE_KEEP_LOGS").is_none() {
        let _ = std::fs::remove_dir_all(&logs);
    }
    // D-024: count every re-run, so a lane that recovers often is visible even when it passes.
    println!(
        "re-runs after a renderer recovery (D-024): {}",
        reruns.len()
    );
    for r in &reruns {
        println!("       {r}");
    }
    let seen = stalls.summary();
    println!("{seen}");
    println!("pending, not exercised on this lane: {}", pending.len());
    for p in &pending {
        println!("       {}", p["name"].as_str().unwrap_or_default());
    }
    with_own_windows(&mut report, &own_windows);
    let text = serde_json::to_string_pretty(&json!({
        "ok": ok, "results": report, "reruns": reruns, "pending": pending, "hostStalls": seen
    }))
    .map_err(|e| e.to_string())?;
    std::fs::write(out.join("report.json"), text).map_err(|e| e.to_string())?;
    Ok(ok)
}
