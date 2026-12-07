//! `noplayout-engine --self-test`: launch an output process and a renderer, check their `Hello`,
//! a heartbeat round trip, the renderer's first CEF paint and a clean `Shutdown` (PLAN §7 M0:
//! the headless smoke on lanes without a desktop), and on macOS that the renderer made no
//! Chromium bundle clone (ADR 0105). Needs no lock, port or data directory.
//!
//! The renderer is launched twice (ADR 0078). The first launch is the cold start: Chromium's
//! first initialise on a machine (fonts, frameworks, system services) can take several seconds
//! on a CI runner, so it has its own bound, [`COLD_START_BOUND`]. The second launch is checked
//! against the PLAN §4.2 10 s `Hello` bound, then pinged, painted and shut down.
//! Both are gated: a renderer that never says hello fails the cold start.

use crate::children::{self, Kind, Launch};
use crate::health::ChildHealth;
use noplayout_proto::Hello;
use serde::Serialize;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

/// Bound on the self-test's first renderer launch (ADR 0078). The macos-x64 runner has been
/// measured at up to 6.7 s on a fresh runner and over 10 s on a loaded build runner. A
/// renderer that hasn't said hello by then has failed.
pub const COLD_START_BOUND: Duration = Duration::from_secs(30);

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
    if cold_start_renderer(&mut report, &renderer_exe, cache_root).await {
        check_renderer(&mut report, renderer_exe, cache_root).await;
    }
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
        output_format: None,
        env_remove: vec![],
        monitor: None,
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
            "pid {} version {} epoch utc_100ns {} after {} ms",
            h.pid,
            h.version,
            h.epoch.utc_100ns,
            child.hello_after.as_millis()
        )),
        other => Err(format!("wrong hello kind: {other:?}")),
    };
    report.push("output: hello", hello);
    let ping = child.ping(Duration::from_secs(5)).await;
    report.push("output: ping", ping.map(|p| format!("pong seq {}", p.seq)));
    let exit = child.shutdown().await;
    report.push("output: shutdown", exit_ok(exit));
}

/// First renderer launch, bounded by [`COLD_START_BOUND`] instead of the 10 s `Hello` bound:
/// `Hello`, then a clean `Shutdown`. `false` if it failed; the checks after it are then skipped.
async fn cold_start_renderer(report: &mut Report, exe: &Path, cache_root: &Path) -> bool {
    let launch = Launch {
        kind: Kind::Renderer,
        exe: exe.to_path_buf(),
        args: vec![
            "--channel".into(),
            "selftest".into(),
            "--slot".into(),
            "a".into(),
            OsString::from("--cache-dir"),
            cache_root.join("cef-cache-cold").into_os_string(),
        ],
        output_format: None,
        env_remove: vec![],
        monitor: None,
    };
    let child = match children::launch_within(launch, slot(), COLD_START_BOUND).await {
        Ok(c) => c,
        Err(e) => {
            report.push("renderer: cold start", Err(e.to_string()));
            return false;
        }
    };
    let hello = match &child.hello {
        Hello::Renderer(_) => Ok(format!(
            "hello after {} ms (bound {} s, ADR 0078)",
            child.hello_after.as_millis(),
            COLD_START_BOUND.as_secs()
        )),
        other => Err(format!("wrong hello kind: {other:?}")),
    };
    let hello_ok = report.push("renderer: cold start", hello);
    let exit = child.shutdown().await;
    let down_ok = report.push("renderer: cold-start shutdown", exit_ok(exit));
    hello_ok && down_ok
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
        output_format: None,
        env_remove: vec![],
        monitor: None,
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
            "pid {} CEF {} (Chromium {}) after {} ms",
            h.pid,
            h.cef_version,
            h.chromium_version,
            child.hello_after.as_millis()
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
                preview_url: None,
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
                 MacAppCodeSignClone is not disabled (ADR 0105), or another renderer started \
                 meanwhile",
                clone_dir().map_or_else(|| "?".into(), |d| d.display().to_string())
            )),
            (Err(e), _) | (_, Err(e)) => Err(e),
        },
    );
}

#[cfg(target_os = "macos")]
const CLONE_CHECK_OK: &str = "none made, none left (ADR 0105)";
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A stand-in renderer that starts and then neither connects nor says `Hello`. Written while
    /// no other test can fork (a child forked with the script open for writing would make its
    /// exec fail with ETXTBSY on Linux); the guard returned lets other spawning tests run.
    async fn silent_renderer() -> (PathBuf, PathBuf, tokio::sync::RwLockReadGuard<'static, ()>) {
        use std::os::unix::fs::PermissionsExt;
        let no_forks = crate::FORK_GUARD.write().await;
        let root = std::env::temp_dir().join(format!("noplayout-silent-{}", crate::new_token()));
        std::fs::create_dir_all(&root).unwrap();
        let exe = root.join("silent-renderer");
        std::fs::write(&exe, "#!/bin/sh\nexec sleep 60\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        (root, exe, no_forks.downgrade())
    }

    fn check<'a>(report: &'a Report, name: &str) -> Option<&'a Check> {
        report.checks.iter().find(|c| c.name == name)
    }

    /// ADR 0078: the warm launch is still held to the PLAN §4.2 10 s `Hello` bound, with no
    /// grace and no retry.
    #[tokio::test]
    async fn the_warm_launch_fails_a_silent_renderer_at_10_s() {
        assert_eq!(Kind::Renderer.hello_timeout(), Duration::from_secs(10));
        let (root, renderer, _forks) = silent_renderer().await;
        let mut report = Report {
            ok: false,
            checks: Vec::new(),
        };

        let started = Instant::now();
        check_renderer(&mut report, renderer, &root).await;
        let elapsed = started.elapsed();
        let _ = std::fs::remove_dir_all(&root);

        let hello = check(&report, "renderer: hello").expect("no renderer: hello check");
        assert!(!hello.ok);
        assert_eq!(hello.detail, "the renderer did not say hello within 10 s");
        assert!(
            check(&report, "renderer: ping + first paint").is_none(),
            "the self-test went on past a failed hello"
        );
        assert!(
            elapsed >= Duration::from_secs(10),
            "gave up after {elapsed:?}, before the 10 s bound"
        );
        assert!(
            elapsed < Duration::from_secs(15),
            "took {elapsed:?}: something waits longer than the 10 s bound"
        );
    }

    /// ADR 0078: the cold start can't turn a renderer that never says hello into a pass. The
    /// self-test fails at the cold-start bound and runs nothing after it.
    #[tokio::test]
    async fn a_renderer_that_never_says_hello_fails_the_self_test_at_the_cold_start() {
        assert_eq!(COLD_START_BOUND, Duration::from_secs(30));
        let (root, renderer, _forks) = silent_renderer().await;

        let started = Instant::now();
        let report = run(root.join("no-output-here"), renderer, &root).await;
        let elapsed = started.elapsed();
        let _ = std::fs::remove_dir_all(&root);

        assert!(!report.ok, "the self-test passed with a silent renderer");
        let cold = check(&report, "renderer: cold start").expect("no cold-start check");
        assert!(!cold.ok);
        assert_eq!(cold.detail, "the renderer did not say hello within 30 s");
        assert!(
            check(&report, "renderer: hello").is_none(),
            "the warm launch ran after a failed cold start"
        );
        assert!(
            elapsed >= COLD_START_BOUND,
            "gave up after {elapsed:?}, before the cold-start bound"
        );
        assert!(
            elapsed < COLD_START_BOUND + Duration::from_secs(5),
            "took {elapsed:?}: something waits longer than the cold-start bound"
        );
    }
}
