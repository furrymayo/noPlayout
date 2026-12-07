//! The receiver's run watchdog (ADR 0110 §3, post-merge review R8): when does a receive run end
//! `incomplete`, decided as a pure, clock-injected state machine so `run()` only reports.
//!
//! `Options::frame_timeout` promises a timeout **per plane**. The baseline kept one `last_any`
//! that either plane reset, so once a readable FILL had arrived, FILL could stop forever while
//! KEY streamed and the run never ended (the review's source-traced path). The rules now:
//!
//! - **Lead-in.** Until a required plane's first frame (FILL: its first *readable* frame, the
//!   page having loaded; KEY: any frame), `lead_in_timeout` applies from the start of the run.
//!   Exceeding it ends the run incomplete naming the plane(s) never seen. FILL's lead-in
//!   semantics are the existing ones (ADR 0094 §2, §4).
//! - **Steady state.** After a required plane's first frame, while it is not yet done, more
//!   than `frame_timeout` since *that plane's* last arrival ends the run incomplete naming the
//!   plane — FILL, KEY, or both. Frames of one plane never extend the other's timer.
//! - **Completion tail.** A plane that reached its frame target is `done` and no longer
//!   watched; the run is `complete` when every required plane is done. A not-done plane stays
//!   bounded by `frame_timeout` from its own last arrival, so completion is bounded too.
//! - **KEY is required** in the Separate Fill & Key layout only (`key_required`); a Fill+Alpha
//!   run watches FILL alone, and a stray KEY frame changes nothing for it.

use std::time::{Duration, Instant};

/// A required plane of the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    Fill,
    Key,
}

impl Plane {
    pub fn label(self) -> &'static str {
        match self {
            Plane::Fill => "FILL",
            Plane::Key => "KEY",
        }
    }
}

/// Why the run must end incomplete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stall {
    /// The lead-in timeout passed with these required planes never seen.
    LeadIn { missing: Vec<Plane> },
    /// These required planes, seen and not yet done, have had no frame for `frame_timeout`.
    Frame { planes: Vec<Plane> },
}

/// One plane's watch state.
#[derive(Debug, Clone, Copy)]
struct Watched {
    /// First (readable, for FILL) frame seen.
    seen: bool,
    /// Last frame of any kind for this plane.
    last: Option<Instant>,
    /// Reached its frame target: no longer watched.
    done: bool,
}

impl Watched {
    const NEW: Watched = Watched {
        seen: false,
        last: None,
        done: false,
    };
}

#[derive(Debug, Clone)]
pub struct Watchdog {
    started: Instant,
    key_required: bool,
    lead_in_timeout: Duration,
    frame_timeout: Duration,
    fill: Watched,
    key: Watched,
}

impl Watchdog {
    pub fn new(
        started: Instant,
        key_required: bool,
        lead_in_timeout: Duration,
        frame_timeout: Duration,
    ) -> Self {
        Watchdog {
            started,
            key_required,
            lead_in_timeout,
            frame_timeout,
            fill: Watched::NEW,
            key: Watched::NEW,
        }
    }

    fn required(&self) -> impl Iterator<Item = (Plane, &Watched)> {
        [(Plane::Fill, &self.fill), (Plane::Key, &self.key)]
            .into_iter()
            .filter(|(p, _)| *p == Plane::Fill || self.key_required)
    }

    fn watched_mut(&mut self, plane: Plane) -> &mut Watched {
        match plane {
            Plane::Fill => &mut self.fill,
            Plane::Key => &mut self.key,
        }
    }

    /// A frame of `plane` arrived at `now`; `readable` is whether a FILL frame decoded (a KEY
    /// frame is always "readable" here: its arrival is what the watchdog counts). An unreadable
    /// FILL frame still shows the plane is streaming (its timer restarts) but does not end the
    /// lead-in.
    pub fn observe(&mut self, plane: Plane, now: Instant, readable: bool) {
        let w = self.watched_mut(plane);
        w.last = Some(now);
        if plane == Plane::Key || readable {
            w.seen = true;
        }
    }

    /// `plane` reached its frame target and is no longer watched.
    pub fn mark_done(&mut self, plane: Plane) {
        self.watched_mut(plane).done = true;
    }

    /// Every required plane is done.
    pub fn complete(&self) -> bool {
        self.required().all(|(_, w)| w.done)
    }

    /// The decision at `now`: a steady-state stall of a seen, not-done plane first (it is the
    /// more specific finding), then the lead-in for planes never seen.
    pub fn check(&self, now: Instant) -> Option<Stall> {
        let stalled: Vec<Plane> = self
            .required()
            .filter(|(_, w)| w.seen && !w.done)
            .filter(|(_, w)| {
                w.last
                    .is_some_and(|l| now.saturating_duration_since(l) > self.frame_timeout)
            })
            .map(|(p, _)| p)
            .collect();
        if !stalled.is_empty() {
            return Some(Stall::Frame { planes: stalled });
        }
        let missing: Vec<Plane> = self
            .required()
            .filter(|(_, w)| !w.seen)
            .map(|(p, _)| p)
            .collect();
        if !missing.is_empty() && now.saturating_duration_since(self.started) > self.lead_in_timeout
        {
            return Some(Stall::LeadIn { missing });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAD_IN: Duration = Duration::from_secs(60);
    const FRAME: Duration = Duration::from_secs(10);
    const PERIOD: Duration = Duration::from_micros(16_683);
    const MS: Duration = Duration::from_millis(1);

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    /// Drive `wd` from `from_ms` to `to_ms` with a frame per period on each of `planes`,
    /// checking after every frame that nothing stalls; returns the last frame's time.
    fn stream(
        wd: &mut Watchdog,
        t0: Instant,
        planes: &[Plane],
        from_ms: u64,
        to_ms: u64,
    ) -> Instant {
        let mut t = at(t0, from_ms);
        let mut last = t;
        while t <= at(t0, to_ms) {
            for &p in planes {
                wd.observe(p, t, true);
            }
            assert_eq!(wd.check(t), None, "healthy at {:?}", t - t0);
            last = t;
            t += PERIOD;
        }
        last
    }

    #[test]
    fn healthy_both_planes_never_stall() {
        let t0 = Instant::now();
        let mut wd = Watchdog::new(t0, true, LEAD_IN, FRAME);
        let last = stream(&mut wd, t0, &[Plane::Fill, Plane::Key], 0, 30_000);
        assert_eq!(wd.check(last + FRAME), None, "still inside frame_timeout");
        assert!(!wd.complete());
    }

    #[test]
    fn fill_stall_while_key_continues_is_incomplete_naming_fill() {
        let t0 = Instant::now();
        let mut wd = Watchdog::new(t0, true, LEAD_IN, FRAME);
        let last_fill = stream(&mut wd, t0, &[Plane::Fill, Plane::Key], 0, 5_000);
        // FILL stops; KEY keeps streaming for a minute.
        let mut t = last_fill + PERIOD;
        let mut stalled = None;
        while t <= at(t0, 65_000) {
            wd.observe(Plane::Key, t, true);
            if let Some(s) = wd.check(t) {
                stalled = Some((t, s));
                break;
            }
            t += PERIOD;
        }
        let (when, stall) = stalled.expect("FILL silence must end the run while KEY streams");
        assert_eq!(
            stall,
            Stall::Frame {
                planes: vec![Plane::Fill]
            }
        );
        let since_last_fill = when - last_fill;
        assert!(
            since_last_fill > FRAME && since_last_fill < FRAME + Duration::from_millis(50),
            "stalled {since_last_fill:?} after the last FILL frame"
        );
    }

    #[test]
    fn key_stall_while_fill_continues_is_incomplete_naming_key() {
        let t0 = Instant::now();
        let mut wd = Watchdog::new(t0, true, LEAD_IN, FRAME);
        let last_key = stream(&mut wd, t0, &[Plane::Fill, Plane::Key], 0, 5_000);
        let mut t = last_key + PERIOD;
        let mut stalled = None;
        while t <= at(t0, 65_000) {
            wd.observe(Plane::Fill, t, true);
            if let Some(s) = wd.check(t) {
                stalled = Some((t, s));
                break;
            }
            t += PERIOD;
        }
        let (when, stall) = stalled.expect("KEY silence must end the run while FILL streams");
        assert_eq!(
            stall,
            Stall::Frame {
                planes: vec![Plane::Key]
            }
        );
        let since_last_key = when - last_key;
        assert!(since_last_key > FRAME && since_last_key < FRAME + Duration::from_millis(50));
    }

    #[test]
    fn both_planes_stalling_is_incomplete_naming_both() {
        let t0 = Instant::now();
        let mut wd = Watchdog::new(t0, true, LEAD_IN, FRAME);
        let last = stream(&mut wd, t0, &[Plane::Fill, Plane::Key], 0, 5_000);
        assert_eq!(wd.check(last + FRAME), None, "inside frame_timeout");
        assert_eq!(
            wd.check(last + FRAME + MS),
            Some(Stall::Frame {
                planes: vec![Plane::Fill, Plane::Key]
            })
        );
    }

    #[test]
    fn fill_alpha_watches_fill_only() {
        let t0 = Instant::now();
        let mut wd = Watchdog::new(t0, false, LEAD_IN, FRAME);
        let last = stream(&mut wd, t0, &[Plane::Fill], 0, 5_000);
        assert_eq!(
            wd.check(last + FRAME + MS),
            Some(Stall::Frame {
                planes: vec![Plane::Fill]
            })
        );
        // A stray KEY frame changes nothing for a Fill+Alpha run.
        let mut wd = Watchdog::new(t0, false, LEAD_IN, FRAME);
        let last = stream(&mut wd, t0, &[Plane::Fill], 0, 5_000);
        wd.observe(Plane::Key, last + FRAME - MS, true);
        assert_eq!(
            wd.check(last + FRAME + MS),
            Some(Stall::Frame {
                planes: vec![Plane::Fill]
            })
        );
    }

    #[test]
    fn lead_in_names_the_missing_planes() {
        let t0 = Instant::now();
        // Nothing readable at all: both missing (unreadable FILL frames are the page loading).
        let mut wd = Watchdog::new(t0, true, LEAD_IN, FRAME);
        for i in 0..3_600u64 {
            wd.observe(Plane::Fill, at(t0, i * 16), false);
        }
        assert_eq!(wd.check(at(t0, 60_000)), None);
        assert_eq!(
            wd.check(at(t0, 60_001)),
            Some(Stall::LeadIn {
                missing: vec![Plane::Fill, Plane::Key]
            })
        );
        // FILL readable, KEY never arrives: KEY missing at the lead-in timeout.
        let mut wd = Watchdog::new(t0, true, LEAD_IN, FRAME);
        stream(&mut wd, t0, &[Plane::Fill], 0, 59_990);
        assert_eq!(
            wd.check(at(t0, 60_001)),
            Some(Stall::LeadIn {
                missing: vec![Plane::Key]
            })
        );
        // KEY arrives, FILL never readable: FILL missing (the existing lead-in semantics).
        let mut wd = Watchdog::new(t0, true, LEAD_IN, FRAME);
        stream(&mut wd, t0, &[Plane::Key], 0, 59_990);
        assert_eq!(
            wd.check(at(t0, 60_001)),
            Some(Stall::LeadIn {
                missing: vec![Plane::Fill]
            })
        );
        // Fill+Alpha: only FILL can be missing.
        let wd = Watchdog::new(t0, false, LEAD_IN, FRAME);
        assert_eq!(
            wd.check(at(t0, 60_001)),
            Some(Stall::LeadIn {
                missing: vec![Plane::Fill]
            })
        );
    }

    #[test]
    fn completion_is_bounded_per_plane() {
        // FILL reaches its target at 10 s and is done; KEY finishes a few frames later: the
        // run completes, and nothing stalls in between.
        let t0 = Instant::now();
        let mut wd = Watchdog::new(t0, true, LEAD_IN, FRAME);
        stream(&mut wd, t0, &[Plane::Fill, Plane::Key], 0, 10_000);
        wd.mark_done(Plane::Fill);
        assert!(!wd.complete());
        wd.observe(Plane::Key, at(t0, 10_050), true);
        assert_eq!(wd.check(at(t0, 10_050)), None);
        wd.mark_done(Plane::Key);
        assert!(wd.complete());
        // A done plane is no longer watched: long after FILL's last frame, nothing stalls.
        assert_eq!(wd.check(at(t0, 40_000)), None);

        // FILL done, KEY never finishes: incomplete within frame_timeout of KEY's last frame,
        // naming KEY only (FILL is done, not stalled).
        let mut wd = Watchdog::new(t0, true, LEAD_IN, FRAME);
        stream(&mut wd, t0, &[Plane::Fill, Plane::Key], 0, 10_000);
        wd.mark_done(Plane::Fill);
        wd.observe(Plane::Key, at(t0, 10_200), true);
        assert_eq!(wd.check(at(t0, 20_200)), None);
        assert_eq!(
            wd.check(at(t0, 20_201)),
            Some(Stall::Frame {
                planes: vec![Plane::Key]
            })
        );
        assert!(!wd.complete());

        // Fill+Alpha: FILL done is complete.
        let mut wd = Watchdog::new(t0, false, LEAD_IN, FRAME);
        stream(&mut wd, t0, &[Plane::Fill], 0, 10_000);
        wd.mark_done(Plane::Fill);
        assert!(wd.complete());
    }
}
