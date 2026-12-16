//! Producer-only bounded union-of-windows retention, NOT a new selector or judge.
use super::*;
use std::collections::{BTreeMap, HashSet};
#[path = "buffer_controls.rs"]
mod controls;

pub(super) fn window(
    time: u64,
    target: u64,
    duration: u64,
    num: u64,
    den: u64,
    next: Option<u64>,
) -> bool {
    if num == 0 || den == 0 || target > duration || time > duration {
        return false;
    }
    if target == 0 {
        return time <= 250_000;
    }
    if target == duration {
        return u128::from(time.abs_diff(target)) * u128::from(num) <= 1_000_000 * u128::from(den);
    }
    (time >= target || u128::from(target - time) * u128::from(num) <= 1_000_000 * u128::from(den))
        && u128::from(time) <= u128::from(target) + 250_000
        && next.is_none_or(|n| {
            time < n && u128::from(n - time) * u128::from(num) > 1_000_000 * u128::from(den)
        })
}

pub(super) fn eligible(pixels: &[u8], plan: &Value) -> Result<bool, String> {
    let targets = plan["targets"].as_array().ok_or("missing frozen targets")?;
    let targets: Vec<u64> = targets
        .iter()
        .map(|v| v.as_u64().ok_or("invalid target"))
        .collect::<Result<_, _>>()?;
    let number = |k: &str| plan[k].as_u64().ok_or_else(|| format!("missing {k}"));
    let duration = number("durationUs")?;
    let num = number("rateNum")?;
    let den = number("rateDen")?;
    if targets.is_empty()
        || targets.windows(2).any(|w| w[0] >= w[1])
        || targets.iter().any(|t| *t > duration)
        || (num, den) != (60_000, 1001)
    {
        return Err("invalid frozen acquisition windows".into());
    }
    let Ok(patch) = m5::decode_patch(m5::Pixels {
        width: 1920,
        height: 1080,
        bgra: pixels,
    }) else {
        return Ok(false);
    };
    if u64::from(patch.fixture) != number("fixture")?
        || u64::from(patch.revision) != number("revision")?
        || u64::from(patch.segment) != number("segment")?
    {
        return Ok(false);
    }
    Ok(targets.iter().enumerate().any(|(i, t)| {
        window(
            patch.time_us,
            *t,
            duration,
            num,
            den,
            targets.get(i + 1).copied(),
        )
    }))
}

/// Pending KEYs are memory-only until their ordered FILL proves window membership.
/// Strictly ordered per-plane SDK timecodes are required to discard outside-window
/// transient KEYs. A regression refuses; it never silently loses a candidate.
#[derive(Default)]
pub(super) struct Buffer {
    pub(super) count: u64,
    last: [Option<i64>; 2],
    waiting: HashSet<i64>,
    keys: BTreeMap<i64, (Vec<u8>, Value)>,
    fills: Vec<(m5::Patch, i64)>,
    paired_keys: HashSet<i64>,
}
impl Buffer {
    pub(super) fn complete(&self, expected: &[m5::Patch]) -> bool {
        !expected.is_empty()
            && expected.iter().all(|patch| {
                self.fills
                    .iter()
                    .find(|(actual, _)| actual == patch)
                    .is_some_and(|(_, tc)| self.paired_keys.contains(tc))
            })
    }
    pub(super) fn push(
        &mut self,
        plane: usize,
        tc: i64,
        pixels: Vec<u8>,
        metadata: Value,
        keep: bool,
        storage: (&Path, &mut fs::File),
    ) -> Result<(), String> {
        let (root, stream) = storage;
        if self.last[plane].is_some_and(|last| tc < last) {
            return Err("NDI producer cannot compact regressing plane timecodes".into());
        }
        self.last[plane] = Some(tc);
        if plane == 0 {
            let first = if keep {
                let patch = m5::decode_patch(m5::Pixels {
                    width: 1920,
                    height: 1080,
                    bgra: &pixels,
                })?;
                !self.fills.iter().any(|(seen, _)| *seen == patch)
            } else {
                false
            };
            // Storage deduplication only: the unchanged normalizer would choose
            // only this FIRST exact Patch. A held END/load never fills the spool;
            // later repeats can NEVER replace this first candidate's missing KEY.
            if first {
                self.save("FILL", tc, &pixels, metadata, root, stream)?;
                if let Some((key, meta)) = self.keys.remove(&tc) {
                    self.save("KEY", tc, &key, meta, root, stream)?;
                } else {
                    self.waiting.insert(tc);
                }
            }
            self.keys.retain(|time, _| *time >= tc);
        } else if self.waiting.remove(&tc) {
            self.save("KEY", tc, &pixels, metadata, root, stream)?;
        } else if self.last[0].is_none_or(|last| tc >= last) {
            if self.keys.len() >= 128 {
                return Err("NDI pending KEY memory reached 128-frame cap".into());
            }
            self.keys.entry(tc).or_insert((pixels, metadata));
        }
        Ok(())
    }
    fn save(
        &mut self,
        plane: &str,
        tc: i64,
        pixels: &[u8],
        metadata: Value,
        root: &Path,
        stream: &mut fs::File,
    ) -> Result<(), String> {
        if self.count >= 128 {
            return Err(
                "NDI raw spool reached its 128-frame cap; retained acquisition is not a pass"
                    .into(),
            );
        }
        // Same disk floor as the surrounding acceptance harness, checked at every
        // write. The installed helper does not invoke Python or choose a runtime.
        disk(root)?;
        let path = format!("{:08}.raw", self.count);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(&path))
            .map_err(|e| e.to_string())?;
        file.write_all(pixels)
            .and_then(|()| file.sync_all())
            .map_err(|e| e.to_string())?;
        writeln!(stream,"{}",json!({"plane":plane,"path":path,"timecode":tc,"metadata":metadata,"width":1920,"height":1080,"stride":7680,"bytes":pixels.len()})).and_then(|()|stream.flush()).map_err(|e|e.to_string())?;
        if plane == "FILL" {
            let patch = m5::decode_patch(m5::Pixels {
                width: 1920,
                height: 1080,
                bgra: pixels,
            })?;
            self.fills.push((patch, tc));
        } else {
            self.paired_keys.insert(tc);
        }
        self.count += 1;
        Ok(())
    }
}
#[cfg(unix)]
fn disk(root: &Path) -> Result<(), String> {
    let output = std::process::Command::new("df")
        .args(["-Pk"])
        .arg(root)
        .output()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
    let free = text
        .lines()
        .last()
        .and_then(|line| line.split_whitespace().nth(3))
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or("NDI disk availability unreadable")?;
    if !output.status.success() || free < 20 * 1024 * 1024 {
        return Err("INFRA_STOP_DISK: NDI spool below 20 GiB floor".into());
    }
    Ok(())
}

// The M5 kit's Unix disk guard has no Windows runtime qualification. Refuse
// explicitly there; never probe df or silently waive the same 20 GiB floor.
#[cfg(not(unix))]
fn disk(_root: &Path) -> Result<(), String> {
    Err("M5 raw-spool disk guard requires Unix df; Windows capture is unsupported".into())
}

// New Unix integration control: Windows CI does not set up python3. The
// portable arithmetic/identity/cap controls still execute on that Cargo lane.
#[cfg(unix)]
#[test]
fn window_boundaries_equal_the_unchanged_python_acquisition_predicate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/m5/buffer_vectors.py");
    let output = std::process::Command::new("python3")
        .arg(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    assert!(rows.len() > 100);
    for r in rows {
        assert_eq!(
            window(
                r["time"].as_u64().unwrap(),
                r["target"].as_u64().unwrap(),
                r["duration"].as_u64().unwrap(),
                r["num"].as_u64().unwrap(),
                r["den"].as_u64().unwrap(),
                r["next"].as_u64()
            ),
            r["eligible"].as_bool().unwrap(),
            "{r}"
        );
    }
}

#[test]
fn portable_window_boundary_controls_require_no_external_programs() {
    for (time, target, duration, next, expected) in [
        (250000, 0, 65000000, None, true),
        (250001, 0, 65000000, None, false),
        (9983316, 10000000, 65000000, Some(65000000), false),
        (9983317, 10000000, 65000000, Some(65000000), true),
        (10250000, 10000000, 65000000, Some(65000000), true),
        (10250001, 10000000, 65000000, Some(65000000), false),
        (483316, 250000, 1000000, Some(500000), true),
        (483317, 250000, 1000000, Some(500000), false),
        (983316, 1000000, 1000000, None, false),
        (983317, 1000000, 1000000, None, true),
        (1000001, 1000000, 1000000, None, false),
    ] {
        assert_eq!(
            window(time, target, duration, 60000, 1001, next),
            expected,
            "{time}/{target}"
        );
    }
    assert!(!window(0, 0, 1000000, 0, 1001, None));
    assert!(!window(0, 1000001, 1000000, 60000, 1001, None));
}

#[cfg(not(unix))]
#[test]
fn unsupported_non_unix_capture_refuses_without_external_disk_tools() {
    assert!(disk(Path::new(".")).unwrap_err().contains("unsupported"));
}
