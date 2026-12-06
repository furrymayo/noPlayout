//! Deterministic selector tests (ADR 0085, ADR 0086; brief D4): synthetic paint streams through
//! the real ring (`Writer`/`Reader`, so reclaim and supersede behave as on air) and the
//! [`Selector`], on a virtual slot clock with no timers. The aired sequence is judged with the
//! M1 oracle's analyzer (`noplayout_oracle::analyze`) exactly as a dump would be, plus the
//! pipeline invariants a dump cannot state: which begin-frame each aired paint came from.
//!
//! Content model: the frame-oracle fixture draws `(n, s)` per rAF callback. Mode A: begin-frame
//! `k` runs rAF with `n = k`, `s =` the begin-frame's issue time; mode B: paint `i` has `n = i`,
//! `s =` its source frame time. `painted_at` is the arrival in the ring (after the copy).

use crate::select::{GUARD_NS, Selector};
use noplayout_frames::clock::{self, Rate};
use noplayout_frames::{Reader, Writer};
use noplayout_oracle::analyze::{Mode, Observed, Report, Spec, analyze};
use noplayout_proto::DriveMode;

const EPOCH: u64 = 1_000_000_000_000;
const MS: u64 = 1_000_000;
const WARMUP: usize = 120;

/// One synthetic paint, in arrival order.
#[derive(Debug, Clone, Copy)]
struct Paint {
    n: u32,
    s_us: u64,
    arrival_ns: u64,
    /// Mode A: the slot whose begin-frame produced the content.
    bf_slot: Option<u64>,
}

/// What one output slot aired.
#[derive(Debug, Clone, Copy)]
struct Aired {
    k: u64,
    tc_100ns: i64,
    n: u32,
    s_us: u64,
    held: bool,
    /// The paint belongs to an earlier arrival window than this slot (ADR 0085).
    stale: bool,
    bf_slot: Option<u64>,
}

struct Sim {
    aired: Vec<Aired>,
    overwrites: u64,
}

fn unique(tag: &str) -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    format!(
        "nps{}{}{}",
        std::process::id() % 10_000,
        tag,
        N.fetch_add(1, Ordering::Relaxed)
    )
}

/// Run `slots` output slots over `paints` (sorted by arrival) with the real ring and the
/// selector. Before each `T_k` every paint that has arrived is published; the selector then
/// chooses as the pacer does.
fn simulate(mode: DriveMode, rate: Rate, mut paints: Vec<Paint>, slots: u64) -> Sim {
    // CEF delivers paints in order: a late burst cannot be overtaken by a fresher paint.
    for i in 1..paints.len() {
        paints[i].arrival_ns = paints[i].arrival_ns.max(paints[i - 1].arrival_ns);
    }
    let name = unique("r");
    let mut w = Writer::create(&name, 1, 2, 2).unwrap();
    let r = Reader::open(&name).unwrap();
    let mut sel = Selector::new(mode, rate, EPOCH);
    let mut published: Vec<Paint> = Vec::with_capacity(paints.len());
    let mut next = 0usize;
    let mut last: Option<Paint> = None;
    let mut aired = Vec::with_capacity(slots as usize);
    for k in 0..slots {
        let tk = clock::t_k(EPOCH, k, rate);
        while next < paints.len() && paints[next].arrival_ns <= tk {
            let p = paints[next];
            let mut s = w.begin().expect("the ring never runs out of slots");
            s.pixels()[..16].fill(p.n as u8);
            s.publish(p.arrival_ns, 2, 2, 8);
            published.push(p);
            next += 1;
        }
        let ready = r.peek_ready();
        let cutoff = sel.cutoff(k, tk, &ready);
        let tc = clock::tc_k(0, k, rate);
        let taken = r.take_newest(cutoff).map(|s| {
            sel.taken(k, &s.meta);
            (
                published[(s.meta.paint_seq - 1) as usize],
                sel.slot_of(s.meta.painted_at_ns) < k,
            )
        });
        match taken {
            Some((p, stale)) => {
                last = Some(p);
                aired.push(Aired {
                    k,
                    tc_100ns: tc,
                    n: p.n,
                    s_us: p.s_us,
                    held: false,
                    stale,
                    bf_slot: p.bf_slot,
                });
            }
            None => {
                if let Some(p) = last {
                    aired.push(Aired {
                        k,
                        tc_100ns: tc,
                        n: p.n,
                        s_us: p.s_us,
                        held: true,
                        stale: false,
                        bf_slot: p.bf_slot,
                    });
                }
            }
        }
    }
    let overwrites = w.overwrites();
    drop(r);
    drop(w);
    let _ = noplayout_frames::shm::unlink(&name);
    Sim { aired, overwrites }
}

/// The oracle's view of the aired slots: FILL and KEY from the same paint, every patch
/// readable (the decode path is M1's; what is judged here is selection).
fn judge(mode: Mode, rate: Rate, aired: &[Aired]) -> Report {
    let obs: Vec<Observed> = aired
        .iter()
        .map(|a| Observed {
            tc_100ns: a.tc_100ns,
            a: Some((a.n, a.s_us)),
            b: Some((a.n, a.s_us)),
            key: Some((Some(a.n), 0)),
        })
        .collect();
    let key_tcs: Vec<i64> = aired.iter().map(|a| a.tc_100ns).collect();
    analyze(
        &Spec {
            mode,
            num: rate.num,
            den: rate.den,
            warmup: WARMUP,
            first_air: false,
            width: None,
            height: None,
        },
        &obs,
        &key_tcs,
    )
}

fn repeats(aired: &[Aired]) -> usize {
    aired.iter().skip(WARMUP).filter(|a| a.held).count()
}

fn skips(aired: &[Aired]) -> usize {
    aired
        .windows(2)
        .skip(WARMUP)
        .filter(|w| w[1].n >= w[0].n + 2)
        .count()
}

/// Mode A: `k − bf_slot` of each fresh slot after warm-up (the pipeline depth as aired).
fn offsets(aired: &[Aired]) -> Vec<i64> {
    aired
        .iter()
        .skip(WARMUP)
        .filter(|a| !a.held)
        .map(|a| a.k as i64 - a.bf_slot.expect("mode A paint") as i64)
        .collect()
}

/// A small deterministic generator for jitter: uniform in `[−amplitude, amplitude]` ns.
struct Lcg(u64);

impl Lcg {
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 11
    }
    fn jitter(&mut self, amplitude_ns: u64) -> i64 {
        if amplitude_ns == 0 {
            return 0;
        }
        (self.next_u64() % (2 * amplitude_ns + 1)) as i64 - amplitude_ns as i64
    }
}

fn offset_ns(t: u64, d: i64) -> u64 {
    if d >= 0 {
        t + d as u64
    } else {
        t.saturating_sub((-d) as u64)
    }
}

/// Mode A source: begin-frame `k` is issued at `T_k − lead + issue_jitter(k)`; its paint
/// lands `latency(k)` later (`None`: that begin-frame produced no paint). With `pipelined`
/// (the compositor's main-thread high-latency mode, ADR 0085) the paint produced at
/// begin-frame `k` carries the content of begin-frame `k − 1` and lands after a draw only.
struct ModeA<F: Fn(u64) -> Option<u64>, J: Fn(u64) -> i64, P: Fn(u64) -> bool> {
    rate: Rate,
    lead_ns: u64,
    latency: F,
    issue_jitter: J,
    pipelined: P,
}

impl<F: Fn(u64) -> Option<u64>, J: Fn(u64) -> i64, P: Fn(u64) -> bool> ModeA<F, J, P> {
    /// `n` counts rAF callbacks, as the fixture's counter does. In the pipelined stretch the
    /// first begin-frame's deadline draw has no new content (no paint: the entry hold), each
    /// later begin-frame's paint carries the previous rAF, and the compositor leaves the
    /// stretch by skipping one BeginMainFrame (no rAF, no `n`) while it draws the pending
    /// commit, so the first low-latency frame after it shows `Δn = 1` with `Δs = 2P`.
    fn paints(&self, slots: u64) -> Vec<Paint> {
        let mut out = Vec::new();
        let issue_at = |k: u64| {
            offset_ns(
                clock::t_k(EPOCH, k, self.rate).saturating_sub(self.lead_ns),
                (self.issue_jitter)(k),
            )
        };
        let mut n = 0u32;
        // The rAF that ran most recently and has not been painted yet: (n, s_us, slot).
        let mut pending: Option<(u32, u64, u64)> = None;
        for k in 0..slots {
            let issue = issue_at(k);
            let Some(l) = (self.latency)(k) else { continue };
            let piped = (self.pipelined)(k);
            let exit = !piped && k > 0 && (self.pipelined)(k - 1);
            if exit {
                // Skipped BeginMainFrame: draw the pending commit only.
                if let Some((pn, ps, pk)) = pending.take() {
                    out.push(Paint {
                        n: pn,
                        s_us: ps,
                        arrival_ns: issue + l.min(2 * MS),
                        bf_slot: Some(pk),
                    });
                }
                continue;
            }
            // rAF k runs.
            let this = (n, issue / 1000, k);
            n += 1;
            if piped {
                if let Some((pn, ps, pk)) = pending.replace(this) {
                    out.push(Paint {
                        n: pn,
                        s_us: ps,
                        arrival_ns: issue + l.min(2 * MS),
                        bf_slot: Some(pk),
                    });
                }
            } else {
                pending = None;
                out.push(Paint {
                    n: this.0,
                    s_us: this.1,
                    arrival_ns: issue + l,
                    bf_slot: Some(k),
                });
            }
        }
        out
    }
}

fn mode_a(rate: Rate, slots: u64, latency: impl Fn(u64) -> Option<u64>) -> Vec<Paint> {
    ModeA {
        rate,
        lead_ns: rate.period_ns(),
        latency,
        issue_jitter: |_| 0,
        pipelined: |_| false,
    }
    .paints(slots)
}

/// Mode B source: a free-running source at `src_period_ns` whose frame `i` has time
/// `EPOCH + phase + i·P_src` and lands `latency + jitter` later.
fn mode_b(
    src_period_ns: u64,
    phase_ns: u64,
    latency_ns: u64,
    jitter_ns: u64,
    count: u64,
    present: impl Fn(u64) -> bool,
) -> Vec<Paint> {
    let mut rng = Lcg(0x5eed);
    (0..count)
        .filter(|&i| present(i))
        .map(|i| {
            let s = EPOCH + phase_ns + i * src_period_ns;
            Paint {
                n: i as u32,
                s_us: s / 1000,
                arrival_ns: offset_ns(s + latency_ns, rng.jitter(jitter_ns)),
                bf_slot: None,
            }
        })
        .collect()
}

const L_NORMAL: u64 = 4 * MS;

// ---- Mode A -----------------------------------------------------------------------------

/// The baseline: one paint per begin-frame, 4 ms after it; every slot airs its own
/// begin-frame's paint and the A row passes with a flat lag.
#[test]
fn mode_a_steady_state_airs_every_begin_frames_paint_in_its_own_slot() {
    let rate = Rate::P5994;
    let sim = simulate(
        DriveMode::A,
        rate,
        mode_a(rate, 2000, |_| Some(L_NORMAL)),
        2000,
    );
    let r = judge(Mode::A, rate, &sim.aired);
    assert!(r.pass, "{r:?}");
    assert_eq!((repeats(&sim.aired), skips(&sim.aired)), (0, 0));
    assert!(
        offsets(&sim.aired).iter().all(|&o| o == 0),
        "depth is one slot"
    );
    assert!(!sim.aired.iter().any(|a| a.stale));
    assert_eq!(sim.overwrites, 0);
}

/// One paint lands after its slot's guard: that slot holds, and the next slot airs the
/// next begin-frame's paint. One repeat, one skip, the depth back in the very next slot and
/// the late paint never aired (ADR 0085: a miss is a pair, never a lasting offset).
#[test]
fn mode_a_one_late_paint_is_one_hold_and_one_matched_catch_up() {
    let rate = Rate::P5994;
    let p = rate.period_ns();
    let paints = mode_a(rate, 2000, |k| {
        Some(if k == 500 { p + 2 * MS } else { L_NORMAL })
    });
    let sim = simulate(DriveMode::A, rate, paints, 2000);
    assert_eq!((repeats(&sim.aired), skips(&sim.aired)), (1, 1));
    assert_eq!(sim.aired[0].k, 0, "slot 0 aired, so index = slot");
    let ids: Vec<u32> = sim.aired[498..503].iter().map(|a| a.n).collect();
    assert_eq!(ids, vec![498, 499, 499, 501, 502]);
    assert!(
        offsets(&sim.aired).iter().all(|&o| o == 0),
        "no fresh slot is late"
    );
    assert!(!sim.aired.iter().any(|a| a.stale));
    // The oracle sees exactly the pair and the held slot's lag, nothing else.
    let r = judge(Mode::A, rate, &sim.aired);
    let mut f = r.failures.clone();
    f.sort();
    assert_eq!(f, vec!["lagBand", "repeats", "skips"], "{r:?}");
    assert!(r.lag_band_between_steps_ms < 0.01, "{r:?}");
}

/// A renderer stall: five begin-frames' paints land together just before `T_505`, then the
/// stream is normal. Five holds, one catch-up skip, the depth back in one slot; the ring
/// reclaimed the oldest READY paints under the burst and nothing stale aired.
#[test]
fn mode_a_a_burst_of_late_paints_catches_up_in_one_slot() {
    let rate = Rate::P5994;
    let p = rate.period_ns();
    let t505 = clock::t_k(EPOCH, 505, rate);
    let paints: Vec<Paint> = mode_a(rate, 2000, |_| Some(L_NORMAL))
        .into_iter()
        .map(|mut pt| {
            if (500..=504).contains(&pt.bf_slot.unwrap()) {
                pt.arrival_ns = t505 - 3 * MS;
            }
            pt
        })
        .collect();
    let sim = simulate(DriveMode::A, rate, paints, 2000);
    assert_eq!((repeats(&sim.aired), skips(&sim.aired)), (5, 1));
    let ids: Vec<u32> = sim.aired[499..507].iter().map(|a| a.n).collect();
    assert_eq!(ids, vec![499, 499, 499, 499, 499, 499, 505, 506]);
    assert!(offsets(&sim.aired).iter().all(|&o| o == 0));
    assert!(!sim.aired.iter().any(|a| a.stale));
    assert!(sim.overwrites >= 1, "the burst overflowed the 4-slot ring");
    assert_eq!(p, rate.period_ns());
}

/// A static scene paints nothing for 300 slots: the last paint is held (that is correct,
/// §5.3) and when paints resume they air at the steady depth at once.
#[test]
fn mode_a_static_scene_holds_the_last_paint_and_resumes_at_depth_one() {
    let rate = Rate::P50;
    let paints = mode_a(rate, 1000, |k| {
        if (400..700).contains(&k) {
            None
        } else {
            Some(L_NORMAL)
        }
    });
    let sim = simulate(DriveMode::A, rate, paints, 1000);
    assert_eq!(repeats(&sim.aired), 300);
    assert!(
        sim.aired[400..700]
            .iter()
            .all(|a| a.held && a.bf_slot == Some(399))
    );
    assert!(!sim.aired[700].held && sim.aired[700].bf_slot == Some(700));
    assert!(offsets(&sim.aired).iter().all(|&o| o == 0));
    assert!(!sim.aired.iter().any(|a| a.stale));
}

/// The ratchet the M2 mini showed, reproduced: the compositor enters main-thread
/// high-latency mode for a stretch, so each paint produced at begin-frame `k` carries
/// begin-frame `k − 1`'s content and lands inside slot `k`'s window. The entry is one hold,
/// the exit a lag step with Δn = 1 (no skip), and in between every fresh slot is one period
/// late. No output-side rule can tell these paints from on-time ones (same arrival window,
/// nothing stale), which is why the pin lives in the compositor (ADR 0085).
#[test]
fn mode_a_compositor_latency_mode_is_the_ratchet_and_is_invisible_to_arrival_times() {
    let rate = Rate::P5994;
    let paints = ModeA {
        rate,
        lead_ns: rate.period_ns(),
        latency: |_| Some(L_NORMAL),
        issue_jitter: |_| 0,
        pipelined: |k| (500..1500).contains(&k),
    }
    .paints(2500);
    let sim = simulate(DriveMode::A, rate, paints, 2500);
    let r = judge(Mode::A, rate, &sim.aired);
    assert!(!r.pass);
    // The mini's signature: an unpaired repeat, and the exit as a step error, not a skip.
    assert_eq!((r.repeats, r.skips, r.step_errors), (1, 0, 1), "{r:?}");
    assert!(
        (r.lag_band_ms - rate.period_ns() as f64 / 1e6).abs() < 0.05,
        "the band is one period: {r:?}"
    );
    assert!(
        r.lag_band_between_steps_ms < 0.01,
        "flat between steps: {r:?}"
    );
    assert_eq!(r.lag_steps_total, 2, "{:?}", r.lag_steps);
    let depth = |k: usize| sim.aired[k].k as i64 - sim.aired[k].bf_slot.unwrap() as i64;
    assert!(
        sim.aired[500].held,
        "entry: the slot with no new content holds"
    );
    assert!((200..500).all(|k| depth(k) == 0));
    assert!(
        (501..=1500).all(|k| depth(k) == 1),
        "one slot late for the stretch"
    );
    assert!((1501..2400).all(|k| depth(k) == 0));
    assert!(
        !sim.aired.iter().any(|a| a.stale),
        "every paint in its own window"
    );
}

// ---- Mode B -----------------------------------------------------------------------------

const P60: u64 = 1_000_000_000 / 60;
const P30: u64 = 1_000_000_000 / 30;

/// Where the B selector's fixed boundary would sit relative to a 50 Hz source: paints
/// landing exactly at `T_k − GUARD`.
fn at_the_old_boundary(rate: Rate, latency_ns: u64) -> u64 {
    (rate.period_ns() - GUARD_NS - latency_ns) % rate.period_ns()
}

/// 60 Hz into 59.94 with no jitter: the declared conversion, 1001 source frames per 1000
/// slots, so one Δn = 2 skip every 1000 slots, no repeats, and the B row passes.
#[test]
fn mode_b_60_to_5994_without_jitter_is_the_declared_conversion() {
    let rate = Rate::P5994;
    let slots = 4200;
    let paints = mode_b(P60, 7 * MS, 3 * MS, 0, slots + 10, |_| true);
    let sim = simulate(DriveMode::B, rate, paints, slots);
    let r = judge(Mode::B, rate, &sim.aired);
    assert!(r.pass, "{r:?}");
    assert_eq!(r.repeats, 0);
    assert!((4..=5).contains(&r.skips), "{:?}", r.skip_at);
    assert!(
        r.skip_at.windows(2).all(|w| w[1] - w[0] == 1000),
        "{:?}",
        r.skip_at
    );
}

/// The flap the mini showed at 59.94 (finding 4): the same conversion with ±2 ms of arrival
/// jitter. A boundary fixed at `T_k − GUARD` flips between hold and skip for the whole
/// crossing; the phase-locked boundary (ADR 0086) sits half a period from the paints and
/// gives the same clean conversion as without jitter.
#[test]
fn mode_b_60_to_5994_with_jitter_near_the_boundary_does_not_flap() {
    let rate = Rate::P5994;
    let slots = 4200;
    let paints = mode_b(P60, 7 * MS, 3 * MS, 2 * MS, slots + 10, |_| true);
    let sim = simulate(DriveMode::B, rate, paints, slots);
    let r = judge(Mode::B, rate, &sim.aired);
    assert_eq!(
        r.repeats, 0,
        "flap: {:?} skips at {:?}",
        r.failures, r.skip_at
    );
    assert!((4..=5).contains(&r.skips), "{:?}", r.skip_at);
    // The wrap slot moves with the estimator's noise (±0.4 ms ≈ ±24 slots), never near 900.
    assert!(
        r.skip_at
            .windows(2)
            .all(|w| (950..=1050).contains(&(w[1] - w[0]))),
        "{:?}",
        r.skip_at
    );
    assert!(r.pass, "{r:?}");
}

/// 50 Hz matched, the source phase sitting on the old boundary with ±1.5 ms jitter (the
/// mini's B 50 row: 425 repeats, 417 skips). Phase lock: nothing to convert, nothing flaps.
#[test]
fn mode_b_50_matched_with_paints_at_the_old_boundary_does_not_flap() {
    let rate = Rate::P50;
    let slots = 3000;
    let latency = 3 * MS;
    let paints = mode_b(
        rate.period_ns(),
        at_the_old_boundary(rate, latency),
        latency,
        1_500_000,
        slots + 10,
        |_| true,
    );
    let sim = simulate(DriveMode::B, rate, paints, slots);
    let r = judge(Mode::B, rate, &sim.aired);
    assert_eq!((r.repeats, r.skips), (0, 0), "flap: {r:?}");
    assert!(r.pass, "{r:?}");
}

/// 30 Hz into 29.97 with ±3 ms jitter: the same rule at half the rate.
#[test]
fn mode_b_30_to_2997_with_jitter_does_not_flap() {
    let rate = Rate::P2997;
    let slots = 3200;
    let paints = mode_b(P30, 11 * MS, 3 * MS, 3 * MS, slots + 10, |_| true);
    let sim = simulate(DriveMode::B, rate, paints, slots);
    let r = judge(Mode::B, rate, &sim.aired);
    assert_eq!(r.repeats, 0, "flap: {r:?}");
    assert!((3..=4).contains(&r.skips), "{:?}", r.skip_at);
    assert!(r.pass, "{r:?}");
}

/// A static stretch (no paints for 100 slots), after which the source resumes on a new
/// phase that happens to sit on the old boundary. The hold is correct; after the lock
/// re-acquires (a handful of paints) there is no flap for the rest of the run.
#[test]
fn mode_b_static_scene_then_a_new_phase_relocks_without_a_lasting_flap() {
    let rate = Rate::P50;
    let p = rate.period_ns();
    let slots = 3000u64;
    let latency = 3 * MS;
    // Frames 0..1000 at phase 7 ms; 1100.. at the old boundary (a different phase).
    let mut paints = mode_b(p, 7 * MS, latency, MS, 1000, |_| true);
    let shift = at_the_old_boundary(rate, latency) + p - 7 * MS;
    paints.extend(
        mode_b(p, 7 * MS, latency, MS, slots + 10, |i| i >= 1100)
            .into_iter()
            .map(|mut pt| {
                pt.arrival_ns += shift;
                pt.s_us += shift / 1000;
                pt
            }),
    );
    let sim = simulate(DriveMode::B, rate, paints, slots);
    let held_static = sim.aired[1000..1100].iter().filter(|a| a.held).count();
    assert!(
        held_static >= 99,
        "the static stretch is held: {held_static}"
    );
    let after = &sim.aired[1120..];
    let flaps = after.iter().filter(|a| a.held).count();
    assert_eq!(flaps, 0, "repeats after relock");
    assert_eq!(
        after.windows(2).filter(|w| w[1].n >= w[0].n + 2).count(),
        0,
        "skips after relock"
    );
}
