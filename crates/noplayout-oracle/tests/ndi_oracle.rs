//! The receiver-side oracle against a real engine, output process and CEF renderer with the
//! real NDI runtime (PLAN §7 M2 task 7; ADR 0094). Without a runtime it prints
//! `skipped: NDI runtime not found (searched …)` and passes.
//!
//! What it needs, and where it looks:
//! - the engine, output and renderer binaries: `NOPLAYOUT_BIN` (a directory, as the kit sets
//!   it), else the profile directory this test executable was built into (`target/<profile>`,
//!   after `cargo xtask bundle` for the renderer's macOS app bundle);
//! - the host runtime: `NOPLAYOUT_HOST_DIR`, else `web/dist/host` (`cargo xtask web`);
//! - for the injected faults, an output process built with `--features fault-inject`:
//!   `NOPLAYOUT_FAULT_OUTPUT`, else `target/fault-inject/<profile>/noplayout-output` (where
//!   `cargo xtask conformance` and `cargo xtask kit` put it); without one the fault cases print
//!   why they did not run and the test fails only when `NOPLAYOUT_NDI_ORACLE_REQUIRE=1`.
//!
//! The decode and receiver checks (geometry, FrameRate, FourCC, readable patches, tears,
//! KEY/alpha pairing, the ramp, the alpha round trip) are asserted always. The timing rows
//! (repeats, skips, timecode, step errors, lag band, arrival gaps) depend on the session: a
//! gateway or SSH shell on macOS coalesces timers (AGENTS.md), so they are asserted only with
//! `NOPLAYOUT_ORACLE_STRICT=1` (the kit's S1b rows judge them with the binary itself) and
//! printed otherwise. Each injected fault must still trip its detector; strict mode also
//! asserts the dump path's exact failure set.
//!
//! The alpha round trip is judged differentially (D-036, ADR 0103): before the clean run, the
//! plain reference sender (`noplayout-oracle send-ref`) and a receiver run on this machine
//! produce the reference report for each layout in use (300 judged frames at the rate), and
//! every receiver run passes it as `--alpha-reference`. `NOPLAYOUT_ALPHA_REF_DIR` names a
//! directory with ready references (`ref-<layout>-<fill>-<num>_<den>.json`, as the kit writes
//! them); a missing file is made here.
//!
//! Knobs: `NOPLAYOUT_DRIVE_MODE` (A, default, or B), `NOPLAYOUT_RATE`, `NOPLAYOUT_NDI_LAYOUT`
//! (`fill-alpha`, default, or `fill-key`; the fault cases always run FILL + KEY),
//! `NOPLAYOUT_NDI_ORACLE_FRAMES` (judged frames, default 1800), `NOPLAYOUT_NDI_ORACLE_FAULTS`
//! (comma list of the fault tags to run, default all eight).

use noplayout_ndi::{Grafton, skipped_line};
use std::io::{BufRead, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const TOKEN: &str = "ndi-oracle";
/// Output slot (from the first paint) at which an output-side fault fires: about 20 s in, inside
/// the receiver's judged window (the page is on air 5–10 s after the first paint, warm-up 2 s,
/// judged for `frames` slots).
const FAULT_SLOT: u64 = 1200;
const FREEZE_AFTER: Duration = Duration::from_secs(8);

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn profile_dir() -> PathBuf {
    // target/<profile>/deps/<test exe> → target/<profile>
    let exe = std::env::current_exe().unwrap_or_default();
    let mut d = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    if d.file_name().is_some_and(|n| n == "deps") {
        d.pop();
    }
    d
}

struct Paths {
    bin: PathBuf,
    host: PathBuf,
    oracle: PathBuf,
    fault_output: Option<PathBuf>,
}

fn paths() -> Result<Paths, String> {
    let bin = env("NOPLAYOUT_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(profile_dir);
    let engine = bin.join(format!("noplayout-engine{}", std::env::consts::EXE_SUFFIX));
    if !engine.is_file() {
        return Err(format!(
            "no engine at {} (set NOPLAYOUT_BIN or build the engine, output and renderer; `cargo xtask bundle --release`)",
            engine.display()
        ));
    }
    let host = env("NOPLAYOUT_HOST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist/host"));
    if !host.join("renderer.html").is_file() {
        return Err(format!(
            "no host runtime at {} (set NOPLAYOUT_HOST_DIR or run `cargo xtask web`)",
            host.display()
        ));
    }
    let oracle = if env("NOPLAYOUT_BIN").is_some() {
        bin.join(format!("noplayout-oracle{}", std::env::consts::EXE_SUFFIX))
    } else {
        PathBuf::from(env!("CARGO_BIN_EXE_noplayout-oracle"))
    };
    let fault_output = env("NOPLAYOUT_FAULT_OUTPUT")
        .map(PathBuf::from)
        .or_else(|| {
            let p = bin
                .join("fault-inject")
                .join(format!("noplayout-output{}", std::env::consts::EXE_SUFFIX));
            p.is_file().then_some(p)
        })
        .or_else(|| {
            let profile = bin.file_name()?.to_owned();
            let p = bin
                .parent()?
                .join("fault-inject")
                .join(profile)
                .join(format!("noplayout-output{}", std::env::consts::EXE_SUFFIX));
            p.is_file().then_some(p)
        });
    Ok(Paths {
        bin,
        host,
        oracle,
        fault_output,
    })
}

fn fixtures() -> PathBuf {
    env("NOPLAYOUT_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures"))
}

fn http_post(port: u16, path: &str) -> Result<(), String> {
    let mut s = TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}").parse().unwrap(),
        Duration::from_secs(2),
    )
    .map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok();
    write!(
        s,
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nx-noplayout-token: {TOKEN}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .map_err(|e| e.to_string())?;
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    Ok(())
}

struct Engine {
    child: Child,
    port: u16,
    log: PathBuf,
    dir: PathBuf,
    bin: PathBuf,
}

impl Engine {
    fn start(p: &Paths, tag: &str, port: u16, env: &[(&str, String)]) -> Result<Engine, String> {
        let dir = std::env::temp_dir().join(format!("np-ndi-oracle-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let log = dir.join("engine.log");
        let out = std::fs::File::create(&log).map_err(|e| e.to_string())?;
        let err = out.try_clone().map_err(|e| e.to_string())?;
        let mut cmd = Command::new(
            p.bin
                .join(format!("noplayout-engine{}", std::env::consts::EXE_SUFFIX)),
        );
        cmd.arg("--port")
            .arg(port.to_string())
            .env("NOPLAYOUT_DATA_DIR", dir.join("data"))
            .env("NOPLAYOUT_UI_TOKEN", TOKEN)
            .env("NOPLAYOUT_HOST_DIR", &p.host)
            .env("RUST_LOG", "info,noplayout_core::supervisor=debug")
            .env_remove("NOPLAYOUT_FAULT_INJECT")
            .env_remove("NOPLAYOUT_OUTPUT")
            .env_remove("NOPLAYOUT_DUMP_PAINTS")
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err);
        for (k, v) in env {
            cmd.env(k, v);
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("cannot start the engine: {e}"))?;
        let e = Engine {
            child,
            port,
            log,
            dir,
            bin: p.bin.clone(),
        };
        // Ready: the program page registered (ctl inspect lists a page).
        let t0 = Instant::now();
        loop {
            if t0.elapsed() > Duration::from_secs(40) {
                return Err(format!(
                    "no program page after 40 s; see {}",
                    e.log.display()
                ));
            }
            if let Ok(v) = e.ctl(&["inspect"])
                && v["pages"].as_array().is_some_and(|a| !a.is_empty())
            {
                std::thread::sleep(Duration::from_millis(500));
                return Ok(e);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn ctl(&self, args: &[&str]) -> Result<serde_json::Value, String> {
        let out = Command::new(
            self.bin
                .join(format!("noplayout-engine{}", std::env::consts::EXE_SUFFIX)),
        )
        .arg("ctl")
        .arg("--port")
        .arg(self.port.to_string())
        .args(args)
        .env("NOPLAYOUT_UI_TOKEN", TOKEN)
        .output()
        .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stdout);
        serde_json::from_str(text.trim()).map_err(|e| {
            format!(
                "ctl {}: {e}: {text} {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr)
            )
        })
    }

    fn ctl_ok(&self, args: &[&str]) -> Result<serde_json::Value, String> {
        let v = self.ctl(args)?;
        if v["result"]["statusCode"] != 200 {
            return Err(format!("ctl {}: {v}", args.join(" ")));
        }
        Ok(v)
    }

    fn log_text(&self) -> String {
        String::from_utf8_lossy(&std::fs::read(&self.log).unwrap_or_default()).into_owned()
    }

    fn stop(mut self) {
        let _ = http_post(self.port, "/api/v1/internal/shutdown");
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(15) {
            if let Ok(Some(_)) = self.child.try_wait() {
                let _ = std::fs::remove_dir_all(&self.dir);
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `noplayout-oracle receive …` as a child; its stderr lines come back on a channel.
struct Receiver {
    child: Child,
    lines: mpsc::Receiver<String>,
    stdout: std::thread::JoinHandle<String>,
}

impl Receiver {
    fn start(
        p: &Paths,
        name: &str,
        layout: &str,
        mode: &str,
        rate: &str,
        frames: usize,
        alpha_ref: Option<&Path>,
    ) -> Receiver {
        let mut cmd = Command::new(&p.oracle);
        cmd.args([
            "receive",
            "--name",
            name,
            "--layout",
            layout,
            "--mode",
            mode,
            "--rate",
            rate,
            "--frames",
            &frames.to_string(),
            "--find-timeout",
            "30",
            "--lead-in-timeout",
            "60",
            "--frame-timeout",
            "15",
        ]);
        if let Some(r) = alpha_ref {
            cmd.arg("--alpha-reference").arg(r);
        }
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start noplayout-oracle receive");
        let (tx, lines) = mpsc::channel();
        let err = child.stderr.take().unwrap();
        std::thread::spawn(move || {
            for l in std::io::BufReader::new(err).lines().map_while(Result::ok) {
                eprintln!("  [receiver] {l}");
                let _ = tx.send(l);
            }
        });
        let mut out = child.stdout.take().unwrap();
        let stdout = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = out.read_to_string(&mut s);
            s
        });
        Receiver {
            child,
            lines,
            stdout,
        }
    }

    /// Wait for the receiver's "first readable frame" line.
    fn wait_first_readable(&self, within: Duration) -> bool {
        let t0 = Instant::now();
        while t0.elapsed() < within {
            match self.lines.recv_timeout(Duration::from_millis(200)) {
                Ok(l) if l.contains("first readable frame") => return true,
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return false,
            }
        }
        false
    }

    fn finish(mut self, within: Duration) -> Result<serde_json::Value, String> {
        let t0 = Instant::now();
        while t0.elapsed() < within {
            if let Ok(Some(_)) = self.child.try_wait() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
            return Err("the receiver did not finish in time".into());
        }
        let text = self.stdout.join().unwrap_or_default();
        let line = text
            .lines()
            .find(|l| l.starts_with('{'))
            .ok_or_else(|| format!("receiver printed no report: {text}"))?;
        serde_json::from_str(line).map_err(|e| format!("{e}: {line}"))
    }
}

struct Run {
    report: serde_json::Value,
    engine_log: String,
}

fn rate() -> String {
    env("NOPLAYOUT_RATE").unwrap_or_else(|| "60000/1001".into())
}

/// The kit's file name for a reference: `ref-<layout>-<fill>-<num>_<den>.json`.
fn reference_name(layout: &str, rate: &str) -> String {
    let fill = if layout == "fill-key" {
        "shaped"
    } else {
        "unshaped"
    };
    format!("ref-{layout}-{fill}-{}.json", rate.replace('/', "_"))
}

/// The alpha round-trip reference for `layout` at the channel's rate (D-036): the file in
/// `NOPLAYOUT_ALPHA_REF_DIR` when there is one, else `send-ref` → `receive` on this machine,
/// 300 judged frames at 1080p, the receiver's report written to `dir`. The reference run's
/// own verdict is not judged (that sender is not under test): its failures are printed.
fn reference(p: &Paths, layout: &str, dir: &Path) -> Result<PathBuf, String> {
    let rate = rate();
    let name = reference_name(layout, &rate);
    if let Some(d) = env("NOPLAYOUT_ALPHA_REF_DIR") {
        let f = Path::new(&d).join(&name);
        if f.is_file() {
            eprintln!("reference {layout}: using {}", f.display());
            return Ok(f);
        }
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let source = format!("NOPLAYOUT Reference {layout} {}", std::process::id());
    let rx = Receiver::start(p, &source, layout, "A", &rate, 300, None);
    let mut sender = Command::new(&p.oracle)
        .args([
            "send-ref",
            "--name",
            &source,
            "--layout",
            layout,
            "--rate",
            &rate,
            "--size",
            "1920x1080",
            "--frames",
            "0",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("cannot start send-ref: {e}"))?;
    let r = (|| {
        if !rx.wait_first_readable(Duration::from_secs(40)) {
            return Err("the receiver saw no readable reference frame within 40 s".into());
        }
        rx.finish(Duration::from_secs(60))
    })();
    // Stdin EOF stops the sender.
    drop(sender.stdin.take());
    let _ = sender.wait();
    let r = r.map_err(|e| format!("reference {layout}: {e}"))?;
    let f = dir.join(&name);
    std::fs::write(&f, serde_json::to_string(&r).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", f.display()))?;
    eprintln!(
        "reference {layout}: {} judged frames, alpha round trip max {} LSB, by step {}; informational rows {:?}; written to {}",
        r["frames"],
        r["receiver"]["alphaRoundTripMaxErr"],
        r["receiver"]["alphaRoundTripByStep"],
        failures(&r),
        f.display()
    );
    Ok(f)
}

/// One engine with the oracle on air, one receiver run; `fault` = `(output exe, NOPLAYOUT_FAULT_INJECT)`;
/// `freeze` = inject the fixture's freeze once the receiver is judging; `alpha_ref` = the
/// receiver's `--alpha-reference`.
fn e2e(
    p: &Paths,
    tag: &str,
    port: u16,
    layout: &str,
    fault: Option<(&Path, String)>,
    freeze: bool,
    alpha_ref: Option<&Path>,
) -> Result<Run, String> {
    let mode = env("NOPLAYOUT_DRIVE_MODE").unwrap_or_else(|| "A".into());
    let rate = rate();
    let frames: usize = env("NOPLAYOUT_NDI_ORACLE_FRAMES")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1800);
    let name = format!("NOPLAYOUT oracle {tag} {}", std::process::id());
    let mut envs = vec![
        ("NOPLAYOUT_NDI_NAME", name.clone()),
        ("NOPLAYOUT_NDI_LAYOUT", layout.to_owned()),
        ("NOPLAYOUT_DRIVE_MODE", mode.clone()),
        ("NOPLAYOUT_RATE", rate.clone()),
    ];
    if let Some((exe, inject)) = &fault {
        envs.push(("NOPLAYOUT_OUTPUT", exe.to_string_lossy().into_owned()));
        envs.push(("NOPLAYOUT_FAULT_INJECT", inject.clone()));
    }
    let e = Engine::start(p, tag, port, &envs)?;
    let rx = Receiver::start(p, &name, layout, &mode, &rate, frames, alpha_ref);
    let r = (|| -> Result<serde_json::Value, String> {
        let m = e.ctl(&["import", &fixtures().join("frame-oracle").to_string_lossy()])?;
        let url = m["manifestUrl"]
            .as_str()
            .ok_or(format!("import: {m}"))?
            .to_owned();
        e.ctl_ok(&["load", "10", &url])?;
        e.ctl_ok(&["play", "10"])?;
        if !rx.wait_first_readable(Duration::from_secs(60)) {
            return Err("the receiver saw no readable frame within 60 s".into());
        }
        if freeze {
            std::thread::sleep(FREEZE_AFTER);
            e.ctl_ok(&["custom", "10", "freeze", r#"{"frames":10}"#])?;
            eprintln!("{tag}: freeze injected");
        }
        let per_frame = Duration::from_millis(25);
        rx.finish(per_frame * (frames as u32 + 120) + Duration::from_secs(30))
    })();
    let engine_log = e.log_text();
    e.stop();
    Ok(Run {
        report: r?,
        engine_log,
    })
}

fn failures(v: &serde_json::Value) -> Vec<String> {
    let mut f: Vec<String> = v["failures"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    f.sort_unstable();
    f
}

const TIMING_ROWS: [&str; 10] = [
    "repeats",
    "skips",
    "backwards",
    "timecode",
    "keyTimecode",
    "stepErrors",
    "lagBand",
    "arrivalGaps",
    "sourcePeriod",
    "unpaired",
];

/// `(tag, NOPLAYOUT_FAULT_INJECT kind, fixture freeze, detector, strict failure set)`.
type Case = (
    &'static str,
    Option<&'static str>,
    bool,
    &'static str,
    &'static [&'static str],
);

fn strict() -> bool {
    env("NOPLAYOUT_ORACLE_STRICT").is_some_and(|v| v == "1")
}

/// The output's `fault not applied` lines (`noplayout-output` pacer, t_c2d058d4), trimmed.
fn not_applied(engine_log: &str) -> Vec<&str> {
    engine_log
        .lines()
        .filter(|l| l.contains("fault not applied"))
        .map(str::trim)
        .collect()
}

#[test]
fn a_fault_not_applied_line_is_surfaced() {
    let log = "noplayout-output: fault-inject KeyPrev at slot 1257\n\
               noplayout-output: fault-inject: KeyPrev fault not applied at slot 1257: no \
               distinct older paint in the delay line (aired paint inc 3 seq 172); this slot \
               went out clean\n\
               noplayout-output: pacer 1 Hz: slots 60\n";
    let got = not_applied(log);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].contains("KeyPrev fault not applied at slot 1257"));
    assert!(not_applied("noplayout-output: fault-inject Tear at slot 9\n").is_empty());
}

fn session() -> String {
    std::process::Command::new("launchctl")
        .arg("managername")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

#[test]
fn receiver_oracle_against_a_real_engine_and_renderer() {
    if let Err(m) = Grafton::new().detect_runtime() {
        println!("{}", skipped_line(&m));
        return;
    }
    let p = match paths() {
        Ok(p) => p,
        Err(e) => {
            if env("NOPLAYOUT_NDI_ORACLE_REQUIRE").is_some_and(|v| v == "1") {
                panic!("{e}");
            }
            println!("skipped: {e}");
            return;
        }
    };
    let layout = env("NOPLAYOUT_NDI_LAYOUT").unwrap_or_else(|| "fill-alpha".into());
    let strict = strict();
    eprintln!(
        "ndi_oracle: session {}, strict {strict}, layout {layout}, bin {}",
        session(),
        p.bin.display()
    );

    // The alpha round-trip reference for the clean run's layout (D-036), then the clean run:
    // every finding is collected, so one run shows them all.
    let ref_dir = std::env::temp_dir().join(format!("np-ndi-oracle-ref-{}", std::process::id()));
    let clean_ref = reference(&p, &layout, &ref_dir).unwrap_or_else(|e| panic!("reference: {e}"));
    let mut bad = Vec::new();
    let Run {
        report: r,
        engine_log,
    } = e2e(&p, "clean", 18760, &layout, None, false, Some(&clean_ref))
        .unwrap_or_else(|e| panic!("clean: {e}"));
    println!("clean: {r}");
    let f = failures(&r);
    let decode_fail: Vec<&String> = f
        .iter()
        .filter(|x| !TIMING_ROWS.contains(&x.as_str()))
        .collect();
    let mut check = |ok: bool, what: String| {
        if !ok {
            bad.push(format!("clean: {what}"));
        }
    };
    check(
        decode_fail.is_empty(),
        format!("decode / receiver checks failed: {decode_fail:?}"),
    );
    check(
        r["receiver"]["alphaRoundTripMode"] == "differential",
        format!(
            "alpha round trip mode {}, not differential",
            r["receiver"]["alphaRoundTripMode"]
        ),
    );
    check(
        r["receiver"]["alphaRoundTripReference"]["byStep"]
            .as_array()
            .is_some_and(|a| a.len() == 16),
        format!(
            "no reference block in the report: {}",
            r["receiver"]["alphaRoundTripReference"]
        ),
    );
    check(
        r["unreadable"] == 0,
        format!("unreadable {}", r["unreadable"]),
    );
    check(r["tears"] == 0, format!("tears {}", r["tears"]));
    check(
        r["keyMismatch"] == 0,
        format!("keyMismatch {}", r["keyMismatch"]),
    );
    check(
        r["rampErrors"] == 0,
        format!("rampErrors {}", r["rampErrors"]),
    );
    check(
        r["receiver"]["alphaRoundTripErrors"] == 0,
        format!(
            "alpha round trip: {} errors of {} cells, max {} LSB, by step {}",
            r["receiver"]["alphaRoundTripErrors"],
            r["receiver"]["alphaRoundTripChecked"],
            r["receiver"]["alphaRoundTripMaxErr"],
            r["receiver"]["alphaRoundTripByStep"]
        ),
    );
    check(
        r["receiver"]["alphaRoundTripChecked"].as_u64().unwrap_or(0) > 0,
        "no round-trip cell checked".into(),
    );
    check(
        !engine_log.contains("SenderStall") && !engine_log.contains("SenderStuck"),
        "the engine saw a sender stall".into(),
    );
    eprintln!(
        "clean: alpha round trip ({}) max error {} LSB over {} cells, by step {}; lag band {} ms (limit {}); failures {f:?}",
        r["receiver"]["alphaRoundTripMode"],
        r["receiver"]["alphaRoundTripMaxErr"],
        r["receiver"]["alphaRoundTripChecked"],
        r["receiver"]["alphaRoundTripByStep"],
        r["lagBandMs"],
        r["lagBandLimitMs"]
    );
    if strict {
        check(f.is_empty(), format!("(strict) failures {f:?}"));
    } else if !f.is_empty() {
        eprintln!(
            "clean: timing rows not asserted (session {}; set NOPLAYOUT_ORACLE_STRICT=1): {f:?}",
            session()
        );
    }

    // The injected faults (FILL + KEY, as the dump path).
    let Some(fault_exe) = &p.fault_output else {
        let msg = "fault cases not run: no fault-inject output process (set NOPLAYOUT_FAULT_OUTPUT or build one as `cargo xtask conformance` does)";
        if env("NOPLAYOUT_NDI_ORACLE_REQUIRE").is_some_and(|v| v == "1") {
            bad.push(msg.into());
        } else {
            println!("skipped: {msg}");
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
        return;
    };
    let cases: [Case; 8] = [
        (
            "repeat",
            Some("repeat"),
            false,
            "repeats",
            &["lagBand", "repeats"],
        ),
        ("skip", Some("skip"), false, "skips", &["lagBand", "skips"]),
        (
            "back",
            Some("backwards"),
            false,
            "backwards",
            &["backwards", "lagBand"],
        ),
        (
            "keyprev",
            Some("key-prev"),
            false,
            "keyMismatch",
            &["keyMismatch"],
        ),
        ("tear", Some("tear"), false, "tears", &["tears"]),
        (
            "tcbump",
            Some("tc-bump"),
            false,
            "timecode",
            &["keyMismatch", "keyTimecode", "timecode"],
        ),
        (
            "freeze",
            None,
            true,
            "stepErrors",
            &["lagBand", "stepErrors"],
        ),
        (
            "block",
            Some("block-key"),
            false,
            "unpaired",
            &["arrivalGaps", "keyTimecode", "unpaired"],
        ),
    ];
    let only: Option<Vec<String>> = env("NOPLAYOUT_NDI_ORACLE_FAULTS")
        .map(|v| v.split(',').map(|s| s.trim().to_owned()).collect());
    // The fault cases run FILL + KEY: their reference (the round trip is set aside for them,
    // but the receiver still judges and reports it differentially).
    let fault_ref = if layout == "fill-key" {
        Some(clean_ref.clone())
    } else {
        match reference(&p, "fill-key", &ref_dir) {
            Ok(f) => Some(f),
            Err(e) => {
                bad.push(format!("reference fill-key: {e}"));
                None
            }
        }
    };
    for (i, (tag, kind, freeze, detector, strict_set)) in cases.iter().enumerate() {
        if only.as_ref().is_some_and(|o| !o.iter().any(|x| x == tag)) {
            continue;
        }
        let inject = kind.map(|k| {
            if k == "block-key" {
                format!("{k}@{FAULT_SLOT}:300")
            } else {
                format!("{k}@{FAULT_SLOT}")
            }
        });
        let fault = inject.map(|s| (fault_exe.as_path(), s));
        let run = match e2e(
            &p,
            tag,
            18761 + i as u16,
            "fill-key",
            fault,
            *freeze,
            fault_ref.as_deref(),
        ) {
            Ok(r) => r,
            Err(e) => {
                bad.push(format!("{tag}: {e}"));
                continue;
            }
        };
        let r = run.report;
        println!("{tag}: {r}");
        // The alpha round trip is the codec's, measured and judged by the clean run above,
        // never an injection's detector: set aside for the fault cases.
        let f: Vec<String> = failures(&r)
            .into_iter()
            .filter(|x| x != "alphaRoundTrip")
            .collect();
        // The pacer's own line (`fault-inject <Kind> at slot k`), not the fault-inject output
        // binary's path in the engine's launch line.
        let fired = *freeze || run.engine_log.contains("fault-inject ");
        eprintln!("{tag}: failures {f:?}; injection fired: {fired}");
        if !fired {
            bad.push(format!(
                "{tag}: the output never reported firing the injection"
            ));
        }
        // An injection that aired a clean frame or row (KeyPrev/Tear on held paints, or a row
        // the splice left unchanged) says so loudly (t_c2d058d4, t_eb34df75); the row names it
        // as the reason.
        for line in not_applied(&run.engine_log) {
            bad.push(format!("{tag}: {line}"));
        }
        if r["pass"] == true {
            bad.push(format!("{tag}: the run passed"));
        }
        if !f.iter().any(|x| x == detector) {
            bad.push(format!("{tag}: {detector} not among {f:?}"));
        }
        if *tag == "block" {
            // Both KEY lanes must have blocked: the fixed counting lane and the NDI sender's
            // (the hook is one shot per lane; the counting lane alone was the kit-run false
            // pass), and K5 must name a stalled sender. The hook prints `Plane::label()`,
            // which is lower-case (`blocking key submit`); kit run 20261203T023049Z failed
            // this case on an upper-case needle that matched nothing while the receiver saw
            // the 322 ms KEY gap.
            let blocked = run.engine_log.matches("blocking key submit").count();
            if blocked < 2 {
                bad.push(format!(
                    "{tag}: {blocked} KEY lane(s) blocked, expected the counting lane and the NDI sender"
                ));
            }
            if !run.engine_log.contains("SenderStall") {
                bad.push(format!("{tag}: no SenderStall in the engine log"));
            }
        }
        if strict
            && f != strict_set
                .iter()
                .map(|s| (*s).to_owned())
                .collect::<Vec<_>>()
        {
            bad.push(format!("{tag} (strict): {f:?} ≠ {strict_set:?}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
