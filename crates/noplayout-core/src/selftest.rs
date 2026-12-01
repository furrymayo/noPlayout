//! `noplayout-engine --self-test`: launch an output process and a renderer, check their `Hello`,
//! a heartbeat round trip, the renderer's first CEF paint and a clean `Shutdown` (PLAN §7 M0:
//! the headless smoke on lanes without a desktop), and on macOS that the renderer made no
//! Chromium bundle clone (ADR 0104). Needs no lock, port or data directory.

use crate::children::{self, Kind, Launch};
use crate::health::ChildHealth;
use noplayout_proto::Hello;
use serde::Serialize;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub ok: bool,
    pub checks: Vec<Check>,
}

impl Report {
    fn push(&mut self, name: &str, result: Result<String, String>) -> bool {
        let ok = result.is_ok();
        let detail = result.unwrap_or_else(|e| e);
        self.checks.push(Check {
            name: name.to_owned(),
            ok,
            detail,
        });
        ok
    }
}

/// Run the smoke. `cache_root` holds the renderer's throwaway CEF cache.
pub async fn run(output_exe: PathBuf, renderer_exe: PathBuf, cache_root: &Path) -> Report {
    let mut report = Report {
        ok: false,
        checks: Vec::new(),
    };
    check_output(&mut report, output_exe).await;
    check_renderer(&mut report, renderer_exe, cache_root).await;
    report.ok = report.checks.iter().all(|c| c.ok);
    report
}

fn slot() -> Arc<RwLock<ChildHealth>> {
    Arc::new(RwLock::new(ChildHealth::starting()))
}

async fn check_output(report: &mut Report, exe: PathBuf) {
    let launch = Launch {
        kind: Kind::Output,
        exe,
        args: vec!["--channel".into(), "selftest".into()],
        env_remove: vec![],
    };
    let child = match children::launch(launch, slot()).await {
        Ok(c) => c,
        Err(e) => {
            report.push("output: hello", Err(e.to_string()));
            return;
        }
    };
    let hello = match &child.hello {
        Hello::Output(h) => Ok(format!(
            "pid {} version {} epoch utc_100ns {}",
            h.pid, h.version, h.epoch.utc_100ns
        )),
        other => Err(format!("wrong hello kind: {other:?}")),
    };
    report.push("output: hello", hello);
    let ping = child.ping(Duration::from_secs(5)).await;
    report.push("output: ping", ping.map(|p| format!("pong seq {}", p.seq)));
    let exit = child.shutdown().await;
    report.push("output: shutdown", exit_ok(exit));
}

async fn check_renderer(report: &mut Report, exe: PathBuf, cache_root: &Path) {
    let cache = cache_root.join("cef-cache");
    let clones_before = code_sign_clones();
    let launch = Launch {
        kind: Kind::Renderer,
        exe,
        args: vec![
            "--channel".into(),
            "selftest".into(),
            "--slot".into(),
            "a".into(),
            OsString::from("--cache-dir"),
            cache.into_os_string(),
        ],
        env_remove: vec![],
    };
    let child = match children::launch(launch, slot()).await {
        Ok(c) => c,
        Err(e) => {
            report.push("renderer: hello", Err(e.to_string()));
            return;
        }
    };
    let hello = match &child.hello {
        Hello::Renderer(h) => Ok(format!(
            "pid {} CEF {} (Chromium {})",
            h.pid, h.cef_version, h.chromium_version
        )),
        other => Err(format!("wrong hello kind: {other:?}")),
    };
    report.push("renderer: hello", hello);

    // A transparent OSR browser on about:blank must paint into a paint ring the engine can read
    // (the M1 path: Configure → ring → on_paint copy).
    let ring =
        noplayout_frames::ring_name(&crate::new_token(), "st", u64::from(std::process::id()));
    let registry = noplayout_frames::shm::Registry::new(cache_root.join("rings.txt"));
    let _ = registry.sweep();
    if let Err(e) = registry.record(&ring) {
        report.push("renderer: configure", Err(e.to_string()));
    }
    let configure = child
        .send(noplayout_proto::Down::Configure(
            noplayout_proto::RendererConfig {
                format: noplayout_proto::Format::HD1080P5994,
                mode: noplayout_proto::DriveMode::B,
                epoch_mono_ns: noplayout_frames::clock::mono_ns(),
                lead_ns: 16_683_333,
                url: "about:blank".into(),
                page_inc: 1,
                page_token: "selftest".into(),
                ring: ring.clone(),
                active: true,
            },
        ))
        .await;
    report.push("renderer: configure", configure.map(|()| ring.clone()));

    let deadline = Instant::now() + Duration::from_secs(10);
    let paint = loop {
        match child.ping(Duration::from_secs(5)).await {
            Ok(p) if p.last_paint_seq > 0 => {
                break Ok(format!("{} paint(s) from CEF", p.last_paint_seq));
            }
            Ok(_) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            Ok(_) => break Err("no paint from CEF within 10 s".to_owned()),
            Err(e) => break Err(e),
        }
    };
    report.push("renderer: ping + first paint", paint);
    // The Pong's paint count can lead the ring commit by a moment (seen once on macos-x64 CI):
    // look for up to 2 s before calling the ring empty.
    let ring_deadline = Instant::now() + Duration::from_secs(2);
    let in_ring = match noplayout_frames::Reader::open(&ring) {
        Ok(r) => match loop {
            match r.take_newest(u64::MAX) {
                Some(s) => break Some(s),
                None if Instant::now() < ring_deadline => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                None => break None,
            }
        } {
            Some(s) if (s.meta.width, s.meta.height) == (1920, 1080) => Ok(format!(
                "paint {} {}x{} in ring, alpha {}",
                s.meta.paint_seq,
                s.meta.width,
                s.meta.height,
                s.pixels()[3]
            )),
            Some(s) => Err(format!("paint is {}x{}", s.meta.width, s.meta.height)),
            None => Err("no paint in the ring".into()),
        },
        Err(e) => Err(format!("cannot open ring {ring}: {e}")),
    };
    report.push("renderer: paint ring", in_ring);
    // CEF is up and painting, so Chromium would have made its bundle clone by now.
    let running = new_clones(&clones_before);
    let exit = child.shutdown().await;
    report.push("renderer: shutdown", exit_ok(exit));
    let _ = registry.sweep();
    report.push(
        "renderer: no code-sign clone",
        match (running, new_clones(&clones_before)) {
            (Ok(0), Ok(0)) => Ok(CLONE_CHECK_OK.into()),
            (Ok(r), Ok(a)) => Err(format!(
                "{r} new bundle clone(s) while running, {a} left after exit, in {}; Chromium's \
                 MacAppCodeSignClone is not disabled (ADR 0104), or another renderer started \
                 meanwhile",
                clone_dir().map_or_else(|| "?".into(), |d| d.display().to_string())
            )),
            (Err(e), _) | (_, Err(e)) => Err(e),
        },
    );
}

#[cfg(target_os = "macos")]
const CLONE_CHECK_OK: &str = "none made, none left (ADR 0104)";
#[cfg(not(target_os = "macos"))]
const CLONE_CHECK_OK: &str = "not applicable (macOS only)";

/// Where Chromium clones the renderer bundle on macOS:
/// `$(getconf DARWIN_USER_TEMP_DIR)../X/<bundle id>.code_sign_clone`. It uses the per-user
/// confstr directory, not `$TMPDIR`, so `std::env::temp_dir` would look in the wrong place
/// whenever `TMPDIR` is overridden. `None` off macOS.
fn clone_dir() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = std::process::Command::new("/usr/bin/getconf")
        .arg("DARWIN_USER_TEMP_DIR")
        .output()
        .ok()?;
    let temp = String::from_utf8(out.stdout).ok()?;
    let temp = Path::new(temp.trim());
    Some(temp.join("../X/org.noplayout.renderer.code_sign_clone"))
}

/// The clone directory's entries (empty when it does not exist or off macOS).
fn code_sign_clones() -> Result<BTreeSet<OsString>, String> {
    if !cfg!(target_os = "macos") {
        return Ok(BTreeSet::new());
    }
    let dir = clone_dir().ok_or("getconf DARWIN_USER_TEMP_DIR failed")?;
    match std::fs::read_dir(&dir) {
        Ok(entries) => Ok(entries
            .filter_map(|e| e.ok().map(|e| e.file_name()))
            .collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(e) => Err(format!("cannot list {}: {e}", dir.display())),
    }
}

/// How many clone entries exist now that were not in `before`.
fn new_clones(before: &Result<BTreeSet<OsString>, String>) -> Result<usize, String> {
    let before = before.as_ref().map_err(Clone::clone)?;
    Ok(code_sign_clones()?.difference(before).count())
}

fn exit_ok(r: Result<std::process::ExitStatus, String>) -> Result<String, String> {
    match r {
        Ok(s) if s.success() => Ok("exited cleanly".into()),
        Ok(s) => Err(format!("exited with {s}")),
        Err(e) => Err(e),
    }
}
