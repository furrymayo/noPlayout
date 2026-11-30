//! Paint selection (PLAN §5.3): which READY paint an output slot `k` airs, as a pure
//! function of the slot clock and the paints' arrival times, so it can be tested on
//! synthetic streams with no timers (`select_tests.rs`, ADR 0085, ADR 0086).
//!
//! The pacer calls [`Selector::cutoff`] at `T_k` with the ring's READY paints and then takes
//! the newest paint published at or before that cut-off (`Reader::take_newest`), holding the
//! previous paint if there is none.
//!
//! **Mode A** (external begin-frames): the cut-off is `T_k − GUARD`. The windows
//! `(T_{k−1} − GUARD, T_k − GUARD]` tile the timeline, so every paint belongs to exactly one
//! slot by its arrival; the newest paint in slot `k`'s window airs in slot `k`. A paint that
//! lands in a later window airs there (it is the freshest content the renderer has); a paint
//! aired after its own window is counted as *stale* (only possible after the pacer itself
//! skipped a slot). What an arrival time cannot reveal is which begin-frame produced the
//! paint: that pin is the compositor's (ADR 0085).
//!
//! **Mode B** (free-running source): the source's paints land at a phase of their own relative
//! to the slot grid, with jitter. A cut-off fixed at `T_k − GUARD` flaps between a hold and a
//! skip whenever that phase drifts through it (S1a finding 4, the mini's B rows). The
//! selector therefore locks onto the arrival phase (a slow circular estimator over the recent
//! paints) and puts the cut-off half a source period away from it, never later than
//! `T_k − GUARD`. The cut-off offset `b_k` moves with the phase; at a 60 → 59.94 conversion
//! it sweeps through one period every 1000 slots and wraps once, and that wrap is the one
//! slot whose window holds two paints: the declared Δn = 2 skip, exactly one per 1000 slots.
//! Matched rates give a fixed cut-off far from the paints: no skip, no repeat. This subsumes
//! §5.3's post-skip hysteresis, which is removed (ADR 0086).
//!
//! Timing assumptions, stated once:
//! - `painted_at_ns` is stamped by the renderer *after* its copy into the ring, right before
//!   the slot is published (ADR 0085), so a paint stamped at or before `T_k − GUARD` is READY
//!   when the pacer looks at `T_k`; the guard is the margin for the publish itself and for
//!   the pacer's own wake lateness below P/2.
//! - All stamps and `T_k` are on the machine-wide monotonic clock (PLAN §5.1).
//! - Mode B's margin is half a source period minus the guard (7.3 ms at 59.94, 9 ms at 50,
//!   15.7 ms at 29.97) minus the estimator's lag behind a drifting phase (0.3 ms at the
//!   1000:1001 conversion); arrival jitter inside that margin cannot flap.

use noplayout_frames::PaintMeta;
use noplayout_frames::clock::{self, Rate};
use noplayout_proto::DriveMode;
use std::collections::VecDeque;

/// Selection guard: a paint must be complete 1 ms before `T_k` (§5.3).
pub const GUARD_NS: u64 = 1_000_000;
/// Mode B phase estimator: the lock moves 1/16 of the way to each new arrival.
const LOCK_SHIFT: u32 = 4;
/// Mode B wrap hysteresis, as a divisor of the period: the cut-off offset `b` drifts with
/// the phase inside `[GUARD, P + GUARD + P/8)` and wraps by one period only at an edge, so
/// estimator noise (sub-millisecond after the EWMA) cannot flip it back and forth across the
/// point where a plain modulo would jump. The price is up to P/8 of extra latency while `b`
/// sits past `P + GUARD`.
const WRAP_HYSTERESIS_DIV: u64 = 8;
/// Mode B phase estimator: the last deviations `(d, phase)` kept for the re-lock decision.
/// The lock snaps to a new phase only when all of them agree: they lie within a quarter
/// period of each other (coherent: a source that resumed or reloaded on a new phase, not
/// jitter and not an aperiodic source) and their median is more than a quarter period away.
const RECENT: usize = 4;
/// Mode B: this many new arrivals in one slot is a burst, not a periodic source (two happen
/// legitimately at a conversion's wrap slot).
const BURST: usize = 3;

/// Per-slot selection state.
pub struct Selector {
    mode: DriveMode,
    rate: Rate,
    epoch_ns: u64,
    period_ns: u64,
    /// Mode B: the arrival phase the lock holds, ns after a slot boundary; `None` until the
    /// first paint is seen.
    lock: Option<u64>,
    /// Mode B: the cut-off offset `b` before `T_k`, tracking the lock (see `boundary_ns`).
    boundary: u64,
    recent: VecDeque<(i64, u64)>,
    /// Mode B: the newest `paint_seq` already fed to the estimator.
    observed_seq: u64,
    prev_cutoff: u64,
    last_cutoff: u64,
    relocks: u64,
    bursts: u64,
    stale: u64,
}

impl Selector {
    pub fn new(mode: DriveMode, rate: Rate, epoch_ns: u64) -> Self {
        Self {
            mode,
            rate,
            epoch_ns,
            period_ns: rate.period_ns(),
            lock: None,
            boundary: GUARD_NS,
            recent: VecDeque::with_capacity(RECENT),
            observed_seq: 0,
            prev_cutoff: 0,
            last_cutoff: 0,
            relocks: 0,
            bursts: 0,
            stale: 0,
        }
    }

    /// The slot a paint belongs to by its arrival: the first slot whose guarded deadline
    /// `T_k − GUARD` is at or after `painted_at_ns`. Every paint belongs to exactly one slot
    /// (the windows `(T_{k−1} − GUARD, T_k − GUARD]` tile the timeline).
    pub fn slot_of(&self, painted_at_ns: u64) -> u64 {
        clock::k_at_or_after(self.epoch_ns, painted_at_ns + GUARD_NS, self.rate)
    }

    /// Arrival phase: ns after the last slot boundary at or before `at_ns`, in `[0, P)`.
    /// Exact against the slot grid (`T_k` from `k`, never a running modulus).
    fn phase_of(&self, at_ns: u64) -> u64 {
        if at_ns < self.epoch_ns {
            let before = (self.epoch_ns - at_ns) % self.period_ns;
            return (self.period_ns - before) % self.period_ns;
        }
        let next = clock::k_at_or_after(self.epoch_ns, at_ns + 1, self.rate);
        at_ns - clock::t_k(self.epoch_ns, next.saturating_sub(1), self.rate)
    }

    /// `r − phase` on the circle, in `[−P/2, P/2)`.
    fn circular_diff(&self, r: u64, phase: u64) -> i64 {
        let p = self.period_ns as i64;
        let mut d = r as i64 - phase as i64;
        if d >= p / 2 {
            d -= p;
        } else if d < -(p / 2) {
            d += p;
        }
        d
    }

    /// The minimal-latency cut-off offset for a locked `phase`:
    /// `GUARD + ((P/2 − GUARD − phase) mod P)`, in `[GUARD, P + GUARD)`, which puts the
    /// cut-off exactly half a period from the paints and never later than `T_k − GUARD`.
    fn ideal_boundary(&self, phase: u64) -> u64 {
        let p = self.period_ns as i64;
        let d = (p / 2 - GUARD_NS as i64 - phase as i64).rem_euclid(p);
        GUARD_NS + d as u64
    }

    /// Feed one arrival to the phase estimator: the first arrival sets the lock and the
    /// boundary; later ones return their deviation from the lock, remembered for the re-lock
    /// decision.
    fn feed(&mut self, painted_at_ns: u64) -> Option<i64> {
        let r = self.phase_of(painted_at_ns);
        let Some(phase) = self.lock else {
            self.lock = Some(r);
            self.boundary = self.ideal_boundary(r);
            return None;
        };
        let d = self.circular_diff(r, phase);
        if self.recent.len() == RECENT {
            self.recent.pop_front();
        }
        self.recent.push_back((d, r));
        Some(d)
    }

    /// Move the lock once per slot by the newest deviation `d`. The boundary follows the
    /// lock continuously: a phase that drifts later moves the cut-off earlier by the same
    /// amount, and it wraps by one period only at the edges of `[GUARD, P + GUARD + P/8)`
    /// (the hysteresis above). Each wrap is one slot whose window holds two paints (a skip,
    /// source faster than the output) or none (a hold, source slower): the declared
    /// conversion, once per crossing. One step per slot bounds the boundary's motion to
    /// P/32 a slot, so every window stays within P ± P/32 whatever the source does (an
    /// aperiodic or over-rate source wanders the lock, it cannot empty a window). A coherent
    /// jump of the recent deviations snaps the lock instead (a source that moved).
    fn adjust(&mut self, d: i64) {
        let Some(phase) = self.lock else { return };
        let p = self.period_ns as i64;
        if self.recent.len() == RECENT {
            let mut ds: Vec<(i64, u64)> = self.recent.iter().copied().collect();
            ds.sort_unstable_by_key(|x| x.0);
            let spread = ds[RECENT - 1].0 - ds[0].0;
            let (med, med_phase) = ds[RECENT / 2];
            if spread <= p / 4 && med.abs() > p / 4 {
                // The source moved (a static stretch, a reload): snap to the median arrival.
                self.lock = Some(med_phase);
                self.boundary = self.ideal_boundary(med_phase);
                self.recent.clear();
                self.relocks += 1;
                return;
            }
        }
        let step = d >> LOCK_SHIFT;
        self.lock = Some((phase as i64 + step).rem_euclid(p) as u64);
        let upper = p + GUARD_NS as i64 + p / WRAP_HYSTERESIS_DIV as i64;
        let mut b = self.boundary as i64 - step;
        if b >= upper {
            b -= p;
        } else if b < GUARD_NS as i64 {
            b += p;
        }
        self.boundary = b as u64;
    }

    /// One arrival, one step (the per-paint form the unit tests drive).
    #[cfg(test)]
    fn observe(&mut self, painted_at_ns: u64) {
        if let Some(d) = self.feed(painted_at_ns) {
            self.adjust(d);
        }
    }

    /// Mode B's cut-off offset `b` before `T_k` (see `observe`); before the first arrival,
    /// and in mode A, the guard alone.
    pub fn boundary_ns(&self) -> u64 {
        match (self.mode, self.lock) {
            (DriveMode::B, Some(_)) => self.boundary,
            _ => GUARD_NS,
        }
    }

    /// At slot `k` (deadline `tk`), with the ring's READY paints oldest first: the cut-off
    /// for `take_newest`. Never later than `T_k − GUARD`, and never earlier than the previous
    /// slot's cut-off (a re-lock may move `b` by more than the slot advanced; the clamp keeps
    /// the windows contiguous, so no paint is skipped over or offered to two slots).
    pub fn cutoff(&mut self, _k: u64, tk: u64, ready: &[PaintMeta]) -> u64 {
        let mut boundary = self.boundary_ns();
        if self.mode == DriveMode::B {
            let mut newest = None;
            let mut arrivals = 0usize;
            for m in ready {
                if m.paint_seq > self.observed_seq {
                    self.observed_seq = m.paint_seq;
                    arrivals += 1;
                    if let Some(d) = self.feed(m.painted_at_ns) {
                        newest = Some(d);
                    }
                }
            }
            if arrivals >= BURST {
                // Not one paint per period: a catch-up burst after a stall, or a source
                // painting faster than the output. The 4-slot ring keeps only the newest
                // few, so a locked window a period back may point at reclaimed paints;
                // take the newest complete paint instead (mode A's rule) and leave the lock
                // where it is.
                self.bursts += 1;
                boundary = GUARD_NS;
            } else if let Some(d) = newest {
                self.adjust(d);
                boundary = self.boundary_ns();
            }
        }
        let c = tk.saturating_sub(boundary).max(self.last_cutoff);
        self.prev_cutoff = self.last_cutoff;
        self.last_cutoff = c;
        c
    }

    /// The pacer took `meta` for slot `k`: count it as stale if it belonged to an earlier
    /// slot (mode A: its arrival window; mode B: the previous cut-off).
    pub fn taken(&mut self, k: u64, meta: &PaintMeta) {
        let stale = match self.mode {
            DriveMode::A => self.slot_of(meta.painted_at_ns) < k,
            DriveMode::B => self.prev_cutoff > 0 && meta.painted_at_ns <= self.prev_cutoff,
        };
        if stale {
            self.stale += 1;
        }
    }

    /// Mode B: the locked arrival phase in ms after a slot boundary, once locked.
    pub fn lock_ms(&self) -> Option<f64> {
        self.lock.map(|p| p as f64 / 1e6)
    }

    /// How often the lock snapped to a new phase.
    pub fn relocks(&self) -> u64 {
        self.relocks
    }

    /// Slots that saw a burst of arrivals and fell back to the guard rule.
    pub fn bursts(&self) -> u64 {
        self.bursts
    }

    /// Paints aired after their own slot.
    pub fn stale(&self) -> u64 {
        self.stale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPOCH: u64 = 1_000_000_000_000;

    #[test]
    fn phase_is_exact_against_the_slot_grid() {
        let s = Selector::new(DriveMode::B, Rate::P5994, EPOCH);
        let p = Rate::P5994.period_ns();
        assert_eq!(s.phase_of(EPOCH), 0);
        assert_eq!(s.phase_of(EPOCH + 5_000), 5_000);
        let t1000 = clock::t_k(EPOCH, 1000, Rate::P5994);
        assert_eq!(s.phase_of(t1000), 0);
        assert_eq!(s.phase_of(t1000 - 1), p - 1); // a 16_683_333 ns period
        assert_eq!(s.phase_of(t1000 + 7), 7);
        let t3 = clock::t_k(EPOCH, 3, Rate::P5994);
        assert_eq!(t3 - clock::t_k(EPOCH, 2, Rate::P5994), p + 1);
        assert_eq!(s.phase_of(t3 - 1), p); // a 16_683_334 ns period: the grid, not a modulus
        // Before the epoch (a respawned output process behind a running renderer).
        assert_eq!(s.phase_of(EPOCH - 1), p - 1);
    }

    #[test]
    fn boundary_sits_half_a_period_from_the_lock_and_never_inside_the_guard() {
        let mut s = Selector::new(DriveMode::B, Rate::P50, EPOCH);
        let p = Rate::P50.period_ns();
        assert_eq!(s.boundary_ns(), GUARD_NS, "unlocked: mode A's rule");
        s.observe(EPOCH + 3_000_000);
        assert_eq!(
            s.boundary_ns(),
            p / 2 - 3_000_000,
            "cut-off 10 ms after the paints"
        );
        // Paints landing 9.5 ms after a boundary: the cut-off is 0.5 ms *before* the previous
        // slot's deadline (b > P), still half a period from the paints and before T_k − GUARD.
        let mut s = Selector::new(DriveMode::B, Rate::P50, EPOCH);
        s.observe(EPOCH + 9_500_000);
        assert_eq!(s.boundary_ns(), p + 500_000);
        // Paints landing 15 ms after a boundary: the cut-off 5 ms after the previous T.
        let mut s = Selector::new(DriveMode::B, Rate::P50, EPOCH);
        s.observe(EPOCH + 15_000_000);
        assert_eq!(s.boundary_ns(), p - 5_000_000);
        // Paints landing 9 ms after a boundary: exactly the guard.
        let mut s = Selector::new(DriveMode::B, Rate::P50, EPOCH);
        s.observe(EPOCH + 9_000_000);
        assert_eq!(s.boundary_ns(), GUARD_NS);
        // Mode A ignores the lock.
        let mut s = Selector::new(DriveMode::A, Rate::P50, EPOCH);
        s.observe(EPOCH + 3_000_000);
        assert_eq!(s.boundary_ns(), GUARD_NS);
    }

    #[test]
    fn lock_slews_on_small_deviations_and_snaps_on_a_moved_source() {
        let mut s = Selector::new(DriveMode::B, Rate::P50, EPOCH);
        let p = Rate::P50.period_ns();
        for i in 0..64u64 {
            s.observe(EPOCH + i * p + 4_000_000 + if i % 2 == 0 { 320_000 } else { 0 });
        }
        let lock = s.lock.unwrap();
        assert!((4_000_000..=4_320_000).contains(&lock), "{lock}");
        assert_eq!(s.relocks(), 0);
        // Source resumes 11 ms later in phase: three such arrivals slew, the fourth snaps.
        for i in 64..68u64 {
            s.observe(EPOCH + i * p + 15_000_000);
        }
        assert_eq!(s.relocks(), 1);
        assert_eq!(s.lock, Some(15_000_000));
        // A single outlier does not move the lock by more than a sixteenth of itself.
        s.observe(EPOCH + 68 * p + 5_000_000);
        assert_eq!(s.relocks(), 1);
        assert_eq!(s.lock, Some(15_000_000 - 10_000_000 / 16));
    }

    #[test]
    fn cutoff_never_decreases_across_a_relock() {
        let mut s = Selector::new(DriveMode::B, Rate::P5994, EPOCH);
        let rate = Rate::P5994;
        let p = rate.period_ns();
        let mut prev = 0;
        for k in 1..3000u64 {
            let tk = clock::t_k(EPOCH, k, rate);
            // The source jumps phase by 8 ms every 500 slots (a 5 ms jump, just over P/4,
            // slews instead: by the fourth arrival the lock has moved enough to stay).
            let phase = (k / 500 * 8_000_000) % p;
            let m = PaintMeta {
                inc: 1,
                paint_seq: k,
                painted_at_ns: tk - p + phase,
                width: 1,
                height: 1,
                stride: 4,
            };
            let c = s.cutoff(k, tk, &[m]);
            assert!(c >= prev && c <= tk - GUARD_NS, "k {k}: {prev} -> {c}");
            prev = c;
        }
        assert!(s.relocks() >= 4, "{}", s.relocks());
    }

    /// A phase drifting through the wrap point moves the boundary by one period exactly
    /// once; noise around that point does not move it back.
    #[test]
    fn boundary_wraps_once_with_hysteresis() {
        let mut s = Selector::new(DriveMode::B, Rate::P50, EPOCH);
        let p = Rate::P50.period_ns();
        // Lock just below the wrap point (phase 8.9 ms → ideal b = 1.1 ms).
        s.observe(EPOCH + 8_900_000);
        assert_eq!(s.boundary_ns(), 1_100_000);
        // Drift later by 0.2 ms over many paints with ±0.3 ms noise: the ideal b crosses the
        // guard; the tracked b wraps up by one period once and then stays.
        let mut wraps = 0;
        let mut prev = s.boundary_ns();
        for i in 1..400u64 {
            let noise = if i % 2 == 0 { 300_000 } else { 0 };
            let drift = (i * 1_000).min(400_000);
            s.observe(EPOCH + i * p + 8_900_000 + drift + noise);
            let b = s.boundary_ns();
            if b.abs_diff(prev) > p / 2 {
                wraps += 1;
            }
            prev = b;
        }
        assert_eq!(wraps, 1);
        assert!(s.boundary_ns() > p, "{}", s.boundary_ns());
        assert_eq!(s.relocks(), 0);
    }
}
