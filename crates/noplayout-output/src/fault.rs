//! Output-side fault injection (PLAN §5.5 injections 1–6 and 8). Built only with the
//! `fault-inject` feature; a release build refuses `NOPLAYOUT_FAULT_INJECT`.
//!
//! `NOPLAYOUT_FAULT_INJECT=<kind>@<k>[:<ms>]`, kinds: `repeat`, `skip`, `backwards`,
//! `key-prev`, `tear`, `tc-bump`, `block-fill`, `block-key`. With any fault set the pacer runs a
//! one-slot delay line (constant extra latency the oracle cannot see) so that `skip` and `tear`
//! have a later paint to use; `repeat`/`skip`/`backwards` change that delay permanently
//! (+1, −1, +3), so each produces exactly one discontinuity.
//! `configure-sleep:<ms>` is separate: a control-thread-only stall, without that delay line.

use crate::sink::Plane;
use std::sync::Arc;

pub const ENV: &str = "NOPLAYOUT_FAULT_INJECT";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Repeat,
    Skip,
    Backwards,
    KeyPrev,
    Tear,
    TcBump,
    Block(Plane, u64),
    /// Control-thread configure stall (K6); no per-frame fault or delay line.
    ConfigureSleep(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fault {
    pub kind: Kind,
    /// Output slot index, counted from the first slot that carried a paint.
    pub at: u64,
}

/// Called by a sender thread before `submit` (injection 8).
pub type SubmitHook = Arc<dyn Fn(Plane, u64) + Send + Sync>;

pub fn parse(s: &str) -> Result<Fault, String> {
    if let Some(ms) = s.strip_prefix("configure-sleep:") {
        let ms = ms
            .parse::<u64>()
            .map_err(|_| "bad configure-sleep duration".to_owned())?;
        return Ok(Fault {
            kind: Kind::ConfigureSleep(ms),
            at: u64::MAX,
        });
    }
    let bad = || format!("bad {ENV} value {s}: expected <kind>@<slot>[:<ms>]");
    let (kind, rest) = s.split_once('@').ok_or_else(bad)?;
    let (at, ms) = match rest.split_once(':') {
        Some((a, m)) => (a, Some(m.parse::<u64>().map_err(|_| bad())?)),
        None => (rest, None),
    };
    let at = at.parse::<u64>().map_err(|_| bad())?;
    let kind = match (kind, ms) {
        ("repeat", None) => Kind::Repeat,
        ("skip", None) => Kind::Skip,
        ("backwards", None) => Kind::Backwards,
        ("key-prev", None) => Kind::KeyPrev,
        ("tear", None) => Kind::Tear,
        ("tc-bump", None) => Kind::TcBump,
        ("block-fill", Some(ms)) => Kind::Block(Plane::Fill, ms),
        ("block-key", Some(ms)) => Kind::Block(Plane::Key, ms),
        _ => return Err(bad()),
    };
    Ok(Fault { kind, at })
}

/// The configured fault, if any. Without the feature a set variable is an error.
pub fn from_env() -> Result<Option<Fault>, String> {
    let Ok(v) = std::env::var(ENV) else {
        return Ok(None);
    };
    if !cfg!(feature = "fault-inject") {
        return Err(format!(
            "{ENV} is set but this noplayout-output was built without the fault-inject feature"
        ));
    }
    parse(&v).map(Some)
}

/// Deliberately blocks the *existing* control-thread configure path, feature-only.
/// Never move configure onto another thread to make this hook pass.
pub fn before_configure(fault: Option<Fault>) {
    #[cfg(feature = "fault-inject")]
    if let Some(Fault {
        kind: Kind::ConfigureSleep(ms),
        ..
    }) = fault
    {
        noplayout_proto::stderr_line!("noplayout-output: fault-inject: configure sleep {ms} ms");
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    #[cfg(not(feature = "fault-inject"))]
    let _ = fault;
}

/// Injection 8: block `plane`'s sender for `ms` before submitting the slot that carries
/// index `at` (slot numbers in the hook are output `k`; the pacer translates).
///
/// One shot **per lane**: the slot `k_at` is shared (the pacer writes it once), the fired flag
/// is this hook's own. The real output always has a fixed counting lane per plane next to the
/// NDI sender's lane, so a one-shot shared through `k_at` fired on whichever KEY lane
/// submitted first — the counting lane, instantly — and the NDI KEY sender never blocked
/// (kit run 20261202T170349Z, e2e `block`: 1799/1799 frames, no gap, `unpaired` 0).
pub fn submit_hook(plane: Plane, ms: u64, k_at: Arc<std::sync::atomic::AtomicU64>) -> SubmitHook {
    use std::sync::atomic::{AtomicBool, Ordering};
    let fired = AtomicBool::new(false);
    Arc::new(move |p, k| {
        // On the first submit at or after the fault slot: slot `k` itself may never reach
        // `submit` (latest-wins displaces it on a slow host; CI macos-arm64 hit that).
        let at = k_at.load(Ordering::Relaxed);
        if p == plane && at != u64::MAX && k >= at && !fired.swap(true, Ordering::Relaxed) {
            noplayout_proto::stderr_line!(
                "noplayout-output: fault-inject: blocking {} submit for {ms} ms (slot {k})",
                p.label()
            );
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_kind() {
        assert_eq!(
            parse("configure-sleep:3000").unwrap(),
            Fault {
                kind: Kind::ConfigureSleep(3000),
                at: u64::MAX
            }
        );
        assert!(parse("configure-sleep:nope").is_err());
        assert!(parse("configure-sleep:-1").is_err());
        assert_eq!(
            parse("repeat@300").unwrap(),
            Fault {
                kind: Kind::Repeat,
                at: 300
            }
        );
        assert_eq!(
            parse("block-fill@10:300").unwrap().kind,
            Kind::Block(Plane::Fill, 300)
        );
        assert!(parse("block-fill@10").is_err());
        assert!(parse("repeat@x").is_err());
        assert!(parse("melt@3").is_err());
        for k in ["skip", "backwards", "key-prev", "tear", "tc-bump"] {
            assert!(parse(&format!("{k}@5")).is_ok(), "{k}");
        }
    }

    /// The block fires once per lane, on the first submit of its plane at or after the fault
    /// slot, even when that slot itself was displaced before reaching `submit`; a second lane
    /// of the same plane (the output's fixed counting lane beside the NDI sender) fires its own.
    #[test]
    fn block_fires_once_per_lane_even_if_the_fault_slot_is_displaced() {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::Instant;
        let at = Arc::new(AtomicU64::new(u64::MAX));
        let hook = submit_hook(Plane::Key, 30, at.clone());
        let other_lane = submit_hook(Plane::Key, 30, at.clone());
        let timed = |h: &SubmitHook, p: Plane, k: u64| {
            let t = Instant::now();
            h(p, k);
            t.elapsed() >= std::time::Duration::from_millis(30)
        };
        assert!(!timed(&hook, Plane::Key, 5), "not armed yet");
        at.store(120, Ordering::Relaxed);
        assert!(!timed(&hook, Plane::Key, 119));
        assert!(
            !timed(&hook, Plane::Fill, 121),
            "the other plane never fires it"
        );
        assert!(
            timed(&hook, Plane::Key, 121),
            "120 was displaced: 121 blocks"
        );
        assert!(!timed(&hook, Plane::Key, 122), "once");
        assert!(
            timed(&other_lane, Plane::Key, 121),
            "the other lane blocks too"
        );
        assert!(!timed(&other_lane, Plane::Key, 122));
        assert_eq!(
            at.load(Ordering::Relaxed),
            120,
            "the slot is the pacer's to write"
        );
    }
}
