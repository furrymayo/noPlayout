//! Late-paint attribution (S1b / D-043 instrumentation). The pacer holds a slot when no paint
//! is READY at the cut-off; the kit's attribution then has to say whether the paint came late
//! (cause a), the pacer woke late (b) or the selector chose it (c). The counters alone could
//! not: `held` and `superseded` say that a paint missed and was freed later, not by how much.
//!
//! This module pairs every hold with the first paint taken after it and measures that paint's
//! publish time against the held slot's cut-off. Every paint READY at a later slot was
//! published after the held cut-off (had any been at or before it, that slot would have taken
//! it), so the oldest READY paint at the first taking slot is the one the hold waited for, and
//! `published − cutoff` is exactly how late it was. A lateness under one period is a late
//! paint for the held slot (the receiver sees a repeat then a Δn 2 skip when a fresher paint
//! superseded it, or a lag step when it aired stale); a lateness of a period or more means the
//! held slot's paint never came at all.
//!
//! The per-second minimum margin `cutoff − published` of the taken paints is the other half:
//! how close the paints run to the cut-off when nothing misses. A periodic dip in it (the
//! D-043 run 1 beat: 16.7 s = |60.00 − 59.94| Hz) names a host process on another clock.

use noplayout_frames::PaintMeta;
use std::fmt;
use std::io::Write;

/// Writes one stderr line in a single `write(2)`. The engine's children inherit its stderr
/// (the kit's `engine.log`), and the engine's own tracing lines land on the same file: an
/// `eprintln!` is several writes (one per formatted piece), so a tracing line written at the
/// same instant lands inside it. D-043 run 1 lost 180 of 689 pacer 1 Hz lines to that (the
/// supervisor logs `output stats` the moment the pacer prints its line). A pre-formatted
/// buffer with its newline goes out whole; the tracing line can only land before or after.
pub fn whole_line(line: String) {
    let mut buf = line.into_bytes();
    buf.push(b'\n');
    let stderr = std::io::stderr();
    let mut lock = stderr.lock();
    let _ = lock.write_all(&buf);
}

/// One resolved hold: the held slot(s), the cut-off they were judged at, and the paint that
/// arrived after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatePaint {
    /// The first held slot.
    pub held_k: u64,
    /// How many consecutive slots were held before a paint was taken.
    pub held_slots: u64,
    /// The held slot's cut-off, ns before its `T_k`.
    pub cutoff_before_tk_ns: u64,
    /// The oldest paint READY at the taking slot: the one the held slot waited for.
    pub seq: u64,
    /// Its publish time minus the held slot's cut-off (always positive).
    pub late_ns: u64,
    /// The slot that took a paint, and the paint it took.
    pub aired_k: u64,
    pub aired_seq: u64,
    /// Older READY paints freed at the taking slot (0 when the late paint itself aired).
    pub superseded: usize,
}

impl fmt::Display for LatePaint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "late paint: slot {} held x{} (cut-off {:.2} ms before T_k); next paint seq {} \
             published +{:.2} ms after that cut-off, aired at slot {} seq {}, {} superseded",
            self.held_k,
            self.held_slots,
            self.cutoff_before_tk_ns as f64 / 1e6,
            self.seq,
            self.late_ns as f64 / 1e6,
            self.aired_k,
            self.aired_seq,
            self.superseded,
        )
    }
}

/// Pairs holds with the paint that ends them.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct HoldTrace {
    /// `(first held k, its T_k, its cut-off)` while a hold is open.
    open: Option<(u64, u64, u64)>,
    held_slots: u64,
}

impl HoldTrace {
    /// Slot `k` (at `tk`, judged at `cutoff`) was held.
    pub fn hold(&mut self, k: u64, tk: u64, cutoff: u64) {
        if self.open.is_none() {
            self.open = Some((k, tk, cutoff));
            self.held_slots = 0;
        }
        self.held_slots += 1;
    }

    /// Slot `k` took `taken` out of `ready` (the READY paints before the take). Returns the
    /// resolved hold, if one was open.
    pub fn taken(&mut self, k: u64, ready: &[PaintMeta], taken: &PaintMeta) -> Option<LatePaint> {
        let (held_k, tk, cutoff) = self.open.take()?;
        let oldest = ready
            .iter()
            .filter(|m| m.painted_at_ns <= taken.painted_at_ns)
            .min_by_key(|m| (m.painted_at_ns, m.paint_seq))
            .copied()
            .unwrap_or(*taken);
        let superseded = ready
            .iter()
            .filter(|m| m.painted_at_ns <= taken.painted_at_ns && m.paint_seq != taken.paint_seq)
            .count();
        Some(LatePaint {
            held_k,
            held_slots: self.held_slots,
            cutoff_before_tk_ns: tk.saturating_sub(cutoff),
            seq: oldest.paint_seq,
            late_ns: oldest.painted_at_ns.saturating_sub(cutoff),
            aired_k: k,
            aired_seq: taken.paint_seq,
            superseded,
        })
    }

    /// A hold is open (no paint taken since).
    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: u64 = 16_683_333;
    const GUARD: u64 = 1_000_000;

    fn meta(seq: u64, at: u64) -> PaintMeta {
        PaintMeta {
            inc: 1,
            paint_seq: seq,
            painted_at_ns: at,
            width: 8,
            height: 8,
            stride: 32,
        }
    }

    fn tk(k: u64) -> u64 {
        1_000_000_000 + k * P
    }

    #[test]
    fn a_late_paint_superseded_at_the_next_slot_is_measured_against_the_held_cutoff() {
        // Paint 10 for slot 5 lands 2.5 ms after slot 5's cut-off; slot 6 finds it beside
        // paint 11 (on time) and airs 11: the D-043 run-1 shape (repeat, then a Δn 2 skip).
        let mut t = HoldTrace::default();
        let c5 = tk(5) - GUARD;
        t.hold(5, tk(5), c5);
        assert!(t.is_open());
        let late = meta(10, c5 + 2_500_000);
        let on_time = meta(11, tk(6) - GUARD - 11_000_000);
        let lp = t.taken(6, &[on_time, late], &on_time).unwrap();
        assert_eq!(lp.held_k, 5);
        assert_eq!(lp.held_slots, 1);
        assert_eq!(lp.cutoff_before_tk_ns, GUARD);
        assert_eq!(lp.seq, 10);
        assert_eq!(lp.late_ns, 2_500_000);
        assert_eq!((lp.aired_k, lp.aired_seq, lp.superseded), (6, 11, 1));
        assert!(!t.is_open());
        let s = lp.to_string();
        assert!(
            s.starts_with("late paint: slot 5 held x1 (cut-off 1.00 ms before T_k)"),
            "{s}"
        );
        assert!(
            s.contains("seq 10 published +2.50 ms after that cut-off"),
            "{s}"
        );
        assert!(s.contains("aired at slot 6 seq 11, 1 superseded"), "{s}");
    }

    #[test]
    fn a_late_paint_that_airs_stale_has_nothing_superseded() {
        // Only the late paint is READY at slot 6: it airs one slot late (a lag step).
        let mut t = HoldTrace::default();
        let c5 = tk(5) - GUARD;
        t.hold(5, tk(5), c5);
        let late = meta(10, c5 + 700_000);
        let lp = t.taken(6, &[late], &late).unwrap();
        assert_eq!(
            (lp.seq, lp.late_ns, lp.aired_seq, lp.superseded),
            (10, 700_000, 10, 0)
        );
    }

    #[test]
    fn consecutive_holds_are_one_event_timed_from_the_first_held_cutoff() {
        let mut t = HoldTrace::default();
        let c5 = tk(5) - GUARD;
        t.hold(5, tk(5), c5);
        t.hold(6, tk(6), tk(6) - GUARD);
        t.hold(7, tk(7), tk(7) - GUARD);
        let p = meta(10, c5 + 2 * P + 300_000);
        let lp = t.taken(8, &[p], &p).unwrap();
        assert_eq!((lp.held_k, lp.held_slots, lp.aired_k), (5, 3, 8));
        // Two periods and more after the held cut-off: that slot's paint never came.
        assert_eq!(lp.late_ns, 2 * P + 300_000);
    }

    #[test]
    fn a_take_with_no_open_hold_reports_nothing_and_the_trace_rearms() {
        let mut t = HoldTrace::default();
        let p = meta(1, tk(1) - 5_000_000);
        assert!(t.taken(1, &[p], &p).is_none());
        t.hold(2, tk(2), tk(2) - GUARD);
        let q = meta(2, tk(2) - GUARD + 100_000);
        assert_eq!(t.taken(3, &[q], &q).unwrap().late_ns, 100_000);
        assert!(t.taken(4, &[q], &q).is_none());
    }

    #[test]
    fn mode_b_cutoffs_are_reported_as_their_own_offset_before_tk() {
        // Mode B puts the cut-off half a period from the paints, not at T_k − 1 ms.
        let mut t = HoldTrace::default();
        let b = 8_341_666;
        t.hold(5, tk(5), tk(5) - b);
        let p = meta(10, tk(5) - b + 1_000);
        let lp = t.taken(6, &[p], &p).unwrap();
        assert_eq!(lp.cutoff_before_tk_ns, b);
        assert!(lp.to_string().contains("cut-off 8.34 ms before T_k"));
    }
}
