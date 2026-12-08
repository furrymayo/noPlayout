//! `noplayout-oracle watch`: the show kit's own NDI receivers (M4 mini acceptance, 2026-12-07).
//!
//! The kit used to prove "both NDI sources are sending" from the senders' receiver counts,
//! which needed the operator's NDI Studio Monitor to hold a connection to each source. On the
//! mini the counts read 0 at most checkpoints while two Studio Monitor windows were open, so
//! the gate failed for reasons outside the engine. This holds one receiver per source for the
//! whole run and writes what it actually receives to a status file the driver reads at every
//! checkpoint. "Sending" then means "our receiver is getting frames": the same bar, proven by
//! received frames instead of a connection count.
//!
//! Frames are inspected in place and dropped (no copy, no decode beyond what the NDI SDK does
//! to hand a frame over). A source that is not on the network yet, or that restarts (K6 output
//! recovery), is looked for again until it is back. The watcher stops when its stdin closes,
//! so it cannot outlive the driver that started it.

use noplayout_frames::clock;
use noplayout_ndi::{GraftonRuntime, Runtime as _, RuntimeMissing};
use serde::Serialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct WatchOptions {
    /// The NDI source names (exact: `name` or `<host> (name)`).
    pub names: Vec<String>,
    /// Where the status JSON goes (written atomically: temp file + rename).
    pub status: PathBuf,
    /// How often the status file is rewritten.
    pub interval: Duration,
}

/// One source as the driver sees it. Times are monotonic nanoseconds on this machine
/// ([`clock::mono_ns`]); `ageMs` is the age when the file is written. The driver adds the time
/// since `writtenMonoNs`, read on the same clock, so a stopped or hung watcher ages out
/// (scripts/lib/show-driver.py `ndi_watch_gaps`, review t_5862947a R3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatus {
    pub name: String,
    /// The source has been found on the network and a receiver is open on it.
    pub found: bool,
    /// The NDI SDK reports the receiver connected.
    pub connected: bool,
    /// Video frames received since the watcher started.
    pub frames: u64,
    /// Frames received in the last status interval.
    pub recent_frames: u64,
    /// Milliseconds since the last received frame; `None` before the first.
    pub age_ms: Option<u64>,
    /// Times the receiver went from connected to not connected.
    pub disconnects: u64,
    /// The last error from find/receive, if any (cleared by the next frame).
    pub error: Option<String>,
    #[serde(skip)]
    pub last_frame_ns: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusFile<'a> {
    kit: &'static str,
    runtime_version: &'a str,
    /// Monotonic time of this write, so a reader can tell a stale file (watcher died).
    written_mono_ns: u64,
    /// Wall time of this write, Unix milliseconds.
    written_unix_ms: u128,
    sources: &'a [SourceStatus],
}

/// The status file body for `sources` at monotonic time `now_ns`.
pub fn status_json(
    runtime_version: &str,
    sources: &[SourceStatus],
    now_ns: u64,
    now_unix_ms: u128,
) -> String {
    let sources: Vec<SourceStatus> = sources
        .iter()
        .map(|s| SourceStatus {
            age_ms: s
                .last_frame_ns
                .map(|t| now_ns.saturating_sub(t) / 1_000_000),
            ..s.clone()
        })
        .collect();
    let body = StatusFile {
        kit: "noplayout-show-ndi-watch",
        runtime_version,
        written_mono_ns: now_ns,
        written_unix_ms: now_unix_ms,
        sources: &sources,
    };
    let mut text = serde_json::to_string(&body).expect("status serializes");
    text.push('\n');
    text
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

fn unix_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

/// One source's receive loop: find, receive until the source goes away, find again.
fn watch_source(
    rt: GraftonRuntime,
    index: usize,
    states: Arc<Mutex<Vec<SourceStatus>>>,
    stop: Arc<AtomicBool>,
) {
    let name = states.lock().expect("watch state")[index].name.clone();
    let set = |f: &dyn Fn(&mut SourceStatus)| {
        if let Ok(mut s) = states.lock() {
            f(&mut s[index]);
        }
    };
    while !stop.load(Ordering::Relaxed) {
        let source = match rt.find_source(&name, Duration::from_secs(2)) {
            Ok(Some(s)) => s,
            Ok(None) => continue,
            Err(e) => {
                let e = e.to_string();
                set(&|s| s.error = Some(e.clone()));
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        let rx = match rt.receiver(source) {
            Ok(rx) => rx,
            Err(e) => {
                let e = e.to_string();
                set(&|s| s.error = Some(e.clone()));
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        set(&|s| s.found = true);
        eprintln!("noplayout-oracle watch: receiving {name:?}");
        let mut connected = false;
        let mut quiet_since = clock::mono_ns();
        while !stop.load(Ordering::Relaxed) {
            match rx.inner().capture_video_ref(Duration::from_millis(200)) {
                Ok(Some(frame)) => {
                    drop(frame);
                    let now = clock::mono_ns();
                    quiet_since = now;
                    connected = true;
                    set(&|s| {
                        s.connected = true;
                        s.frames += 1;
                        s.recent_frames += 1;
                        s.last_frame_ns = Some(now);
                        s.error = None;
                    });
                }
                Ok(None) => {
                    let c = rx.is_connected();
                    if connected && !c {
                        set(&|s| s.disconnects += 1);
                    }
                    connected = c;
                    set(&|s| s.connected = c);
                    // A sender that went away for good (renamed or restarted under a new
                    // source entry): after 10 s with no frames, look it up again.
                    if clock::mono_ns().saturating_sub(quiet_since) > 10_000_000_000 {
                        set(&|s| s.found = false);
                        break;
                    }
                }
                Err(e) => {
                    let e = e.to_string();
                    set(&|s| {
                        s.error = Some(e.clone());
                        s.found = false;
                        s.connected = false;
                    });
                    break;
                }
            }
        }
    }
}

/// Run until stdin closes (or `stop` is set). Returns an error only when the NDI runtime is
/// missing or the status file cannot be written.
pub fn watch(opts: &WatchOptions, rt: GraftonRuntime) -> Result<(), String> {
    let states = Arc::new(Mutex::new(
        opts.names
            .iter()
            .map(|n| SourceStatus {
                name: n.clone(),
                ..SourceStatus::default()
            })
            .collect::<Vec<_>>(),
    ));
    let stop = Arc::new(AtomicBool::new(false));
    let version = rt.version();
    for i in 0..opts.names.len() {
        let (rt, states, stop) = (rt.clone(), states.clone(), stop.clone());
        std::thread::Builder::new()
            .name(format!("ndi-watch-{i}"))
            .spawn(move || watch_source(rt, i, states, stop))
            .map_err(|e| e.to_string())?;
    }
    {
        let stop = stop.clone();
        std::thread::Builder::new()
            .name("ndi-watch-stdin".into())
            .spawn(move || {
                let mut sink = [0u8; 64];
                let mut stdin = std::io::stdin();
                while matches!(stdin.read(&mut sink), Ok(n) if n > 0) {}
                stop.store(true, Ordering::Relaxed);
            })
            .map_err(|e| e.to_string())?;
    }
    while !stop.load(Ordering::Relaxed) {
        let text = {
            let mut s = states.lock().map_err(|e| e.to_string())?;
            let text = status_json(&version, &s, clock::mono_ns(), unix_ms());
            for x in s.iter_mut() {
                x.recent_frames = 0;
            }
            text
        };
        write_atomic(&opts.status, &text).map_err(|e| format!("{}: {e}", opts.status.display()))?;
        std::thread::sleep(opts.interval);
    }
    eprintln!("noplayout-oracle watch: stdin closed; stopping");
    Ok(())
}

/// The status file when there is no NDI runtime. No search paths: they name this machine's
/// folders, and the status file lands in shareable results.
pub fn missing_json(m: &RuntimeMissing) -> String {
    let mut text = serde_json::json!({
        "kit": "noplayout-show-ndi-watch",
        "runtimeMissing": true,
        "places": m.searched.len(),
    })
    .to_string();
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reports_frame_age_and_counts() {
        let sources = vec![
            SourceStatus {
                name: "NOPLAYOUT Show Main".into(),
                found: true,
                connected: true,
                frames: 120,
                recent_frames: 30,
                last_frame_ns: Some(9_000_000_000),
                ..SourceStatus::default()
            },
            SourceStatus {
                name: "NOPLAYOUT Show Video Board".into(),
                ..SourceStatus::default()
            },
        ];
        let v: serde_json::Value =
            serde_json::from_str(&status_json("6.3.2.0", &sources, 9_250_000_000, 7)).unwrap();
        assert_eq!(v["kit"], "noplayout-show-ndi-watch");
        assert_eq!(v["writtenMonoNs"], 9_250_000_000u64);
        let main = &v["sources"][0];
        assert_eq!(main["frames"], 120);
        assert_eq!(main["recentFrames"], 30);
        assert_eq!(main["ageMs"], 250);
        assert_eq!(main["connected"], true);
        assert!(main.get("lastFrameNs").is_none());
        let board = &v["sources"][1];
        assert_eq!(board["found"], false);
        assert!(board["ageMs"].is_null());
        assert_eq!(board["frames"], 0);
    }
}
