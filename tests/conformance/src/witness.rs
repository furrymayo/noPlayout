//! Host-stall witness (D-024 evidence): a thread in the harness process that sleeps 5 ms at a
//! time and records every wake-up 150 ms or more late. The harness is not under test, so a gap
//! here at the moment an engine logs a detection means the host stopped running processes, not
//! that the engine misjudged one. Gaps go to `logs/host-stalls.log` (UTC ms since the Unix
//! epoch, gap ms) and into the summary.

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TICK: Duration = Duration::from_millis(5);
/// A wake-up this late is recorded.
pub const STALL: Duration = Duration::from_millis(150);

#[derive(Default)]
struct Seen {
    count: usize,
    max_ms: u128,
}

pub struct Witness(Arc<Mutex<Seen>>);

pub fn start(logs: &Path) -> Witness {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let shared = seen.clone();
    let path = logs.join("host-stalls.log");
    let _ = std::thread::Builder::new()
        .name("stall-witness".into())
        .spawn(move || {
            let mut last = Instant::now();
            loop {
                std::thread::sleep(TICK);
                let now = Instant::now();
                let gap = now.duration_since(last);
                last = now;
                if gap < STALL {
                    continue;
                }
                let utc_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis());
                {
                    let mut s = shared.lock().unwrap_or_else(|p| p.into_inner());
                    s.count += 1;
                    s.max_ms = s.max_ms.max(gap.as_millis());
                }
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                {
                    let _ = writeln!(f, "{utc_ms} {}", gap.as_millis());
                }
            }
        });
    Witness(seen)
}

impl Witness {
    pub fn summary(&self) -> String {
        let s = self.0.lock().unwrap_or_else(|p| p.into_inner());
        format!(
            "host stalls the harness saw (wake-ups {} ms or more late): {}, longest {} ms",
            STALL.as_millis(),
            s.count,
            s.max_ms
        )
    }
}
