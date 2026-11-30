//! Paint selection (PLAN §5.3): which READY paint an output slot `k` airs, as a pure
//! function of the slot clock and the paints' arrival times, so it can be tested on
//! synthetic streams with no timers (`select_tests.rs`, ADR 0085, ADR 0086).
//!
//! The pacer calls [`Selector::cutoff`] at `T_k` with the ring's READY paints and then takes
//! the newest paint published at or before that cut-off (`Reader::take_newest`), holding the
//! previous paint if there is none.
//!
//! Timing assumptions, stated once:
//! - `painted_at_ns` is stamped by the renderer *after* its copy into the ring, right before
//!   the slot is published (ADR 0085), so a paint stamped at or before `T_k − GUARD` is READY
//!   when the pacer looks at `T_k`; the guard is the margin for the publish itself and for
//!   the pacer's own wake lateness below P/2.
//! - All stamps and `T_k` are on the machine-wide monotonic clock (PLAN §5.1).

use noplayout_frames::PaintMeta;
use noplayout_frames::clock::{self, Rate};
use noplayout_proto::DriveMode;

/// Selection guard: a paint must be complete 1 ms before `T_k` (§5.3).
pub const GUARD_NS: u64 = 1_000_000;
/// Mode B: after a crossing skip, no repeat in the next 900 slots (§5.3).
pub const HYSTERESIS_SLOTS: u64 = 900;

/// Per-slot selection state.
pub struct Selector {
    mode: DriveMode,
    rate: Rate,
    epoch_ns: u64,
    last_seq: u64,
    hysteresis_until: u64,
}

impl Selector {
    pub fn new(mode: DriveMode, rate: Rate, epoch_ns: u64) -> Self {
        Self {
            mode,
            rate,
            epoch_ns,
            last_seq: 0,
            hysteresis_until: 0,
        }
    }

    pub fn mode(&self) -> DriveMode {
        self.mode
    }

    /// The slot a paint belongs to by its arrival: the first slot whose guarded deadline
    /// `T_k − GUARD` is at or after `painted_at_ns`. Every paint belongs to exactly one slot
    /// (the windows `(T_{k−1} − GUARD, T_k − GUARD]` tile the timeline); a paint aired in a
    /// later slot than its own is *stale* (ADR 0085).
    pub fn slot_of(&self, painted_at_ns: u64) -> u64 {
        clock::k_at_or_after(self.epoch_ns, painted_at_ns + GUARD_NS, self.rate)
    }

    /// At slot `k` (deadline `tk`), with the ring's READY paints oldest first: the cut-off
    /// for `take_newest`. Mode A: `T_k − GUARD`. Mode B: the same, except inside the
    /// hysteresis window after a crossing skip, where a paint up to 1 ms late is taken so a
    /// crossing does not flutter between a repeat and a skip (§5.3).
    pub fn cutoff(&mut self, k: u64, tk: u64, ready: &[PaintMeta]) -> u64 {
        let guarded = tk.saturating_sub(GUARD_NS);
        if self.mode == DriveMode::B
            && k < self.hysteresis_until
            && !ready.iter().any(|m| m.painted_at_ns <= guarded)
        {
            return tk;
        }
        guarded
    }

    /// The pacer took `meta` for slot `k`.
    pub fn taken(&mut self, k: u64, meta: &PaintMeta) {
        if self.mode == DriveMode::B && self.last_seq > 0 && meta.paint_seq >= self.last_seq + 2 {
            self.hysteresis_until = k + HYSTERESIS_SLOTS;
        }
        self.last_seq = meta.paint_seq;
    }
}
