//! The pacer (PLAN §2.4a, §5.1, §5.3): the channel clock, paint selection from the active
//! ring, the one conversion per slot (per needed row, M2-D1), and the hand-off to the per-plane
//! lanes and the monitor tap. Plus the 10 Hz progress monitor (§5.4) and the paint-probe check
//! (K2g, E-057).

use crate::fault::{Fault, Kind};
use crate::late::{HoldTrace, whole_line};
use crate::ndi_sink::NdiReport;
use crate::select::Selector;
use crate::sink::{
    Converted, Counters, DUMP_ROW, FrameSink, Lane, LaneEntry, Lanes, Plane, Row, Rows, Snapshot,
};
use crate::tap::TapSlot;
use noplayout_frames::clock::{self, Rate};
use noplayout_frames::{PaintMeta, Reader};
use noplayout_proto::{DriveMode, Event, OutputStats};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// K2g: a probe outstanding this long with no newer paint is a `PaintStall` (§2.13.1).
pub const PROBE_STALL_NS: u64 = 250_000_000;

/// K2g's judge (E-057). The renderer re-probes every 100 ms while no paint arrives and each
/// probe overwrites the ring's `(probe_seq, requested_ns)`, so the stall is timed from the
/// *oldest* probe no paint has answered: timed from the latest one it could never reach 250 ms
/// (the S7a K2g injection found exactly that).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeJudge {
    answered: u64,
    reported: u64,
    /// The first unanswered probe seen: `(probe_seq, requested_ns)`.
    oldest: Option<(u64, u64)>,
    /// Judging starts at the first paint after activation: until then a probe waits on the
    /// page's first paint (page load), which is not a stall (S7a found it firing there).
    armed: bool,
}

impl ProbeJudge {
    /// Probes up to `seq` (the ring's at activation) count as answered.
    pub fn new(seq: u64) -> Self {
        Self {
            answered: seq,
            reported: seq,
            oldest: None,
            armed: false,
        }
    }

    /// A paint painted at `painted_at_ns` arrived; `latest` is the ring's probe. It answers
    /// every probe requested before it: on a slow host a probe's paint lands after the next
    /// re-probe, and keeping the oldest probe then fired K2g while paints flowed (CI on
    /// macos-arm64 runners, a static scene).
    pub fn paint(&mut self, painted_at_ns: u64, latest: (u64, u64)) {
        self.armed = true;
        if painted_at_ns > latest.1 {
            self.answered = latest.0;
            self.oldest = None;
        } else if self.oldest.is_some_and(|(_, since)| painted_at_ns > since) {
            // The older probes are answered; the latest (requested after this paint) is not.
            self.answered = latest.0.saturating_sub(1);
            self.oldest = Some(latest);
        }
    }

    /// Once per slot: the probe to report as a `PaintStall`, if one is due. A continuing stall
    /// is reported again every 250 ms.
    pub fn check(&mut self, now_ns: u64, latest: (u64, u64)) -> Option<u64> {
        if !self.armed || latest.0 <= self.answered {
            self.oldest = None;
            return None;
        }
        let (_, since) = *self.oldest.get_or_insert(latest);
        if latest.0 > self.reported && now_ns.saturating_sub(since) >= PROBE_STALL_NS {
            self.reported = latest.0;
            // The next window starts now, so a continuing stall is reported every 250 ms.
            self.oldest = Some((latest.0, now_ns));
            return Some(latest.0);
        }
        None
    }
}
/// K5 thresholds (§5.4).
pub const SENDER_SLOW_NS: u64 = 250_000_000;
pub const SENDER_STUCK_NS: u64 = 2_000_000_000;

pub struct Config {
    pub rate: Rate,
    pub epoch_mono_ns: u64,
    pub u0_100ns: i64,
    /// Stop after this many slots that carried a paint (`--frames N`).
    pub frames: Option<u64>,
    /// Dump only from when this file exists (`NOPLAYOUT_DUMP_AFTER`): lets a test driver capture
    /// a settled graphic. Slots before it are paced as usual but not offered to the sinks.
    pub start_after: Option<std::path::PathBuf>,
    pub fault: Option<Fault>,
    /// The pacer's time source: [`RealClock`] in the product; tests use a virtual one so the
    /// dump-path fault tests do not depend on the host's timer.
    pub clock: Arc<dyn Clock>,
}

/// What the pacer waits on.
pub trait Clock: Send + Sync {
    fn now(&self) -> u64;
    /// Wait until `deadline` on [`Clock::now`]; returns the lateness in ns.
    fn wait_until(&self, deadline: u64) -> u64;
}

/// The machine-wide monotonic clock with the precise wait (PLAN §5.1).
pub struct RealClock;

impl Clock for RealClock {
    fn now(&self) -> u64 {
        clock::mono_ns()
    }
    fn wait_until(&self, deadline: u64) -> u64 {
        clock::wait_until(deadline)
    }
}

/// What the control thread asks of the pacer.
#[derive(Default)]
pub struct Control {
    pub activate: Mutex<Option<(String, u64, DriveMode)>>,
    pub stop: AtomicBool,
}

#[derive(Default)]
pub struct Stats {
    pub slots: AtomicU64,
    pub held: AtomicU64,
    pub slots_skipped: AtomicU64,
    pub late_max_ns: AtomicU64,
    pub last_paint_seq: AtomicU64,
    pub active_inc: AtomicU64,
    /// Monitor tap frames sent, and dropped for want of a credit (M2-D6).
    pub monitor_sent: AtomicU64,
    pub monitor_dropped: AtomicU64,
    /// Selector diagnostics (ADR 0085, 0086), printed at 1 Hz, not in `OutputStats` (the
    /// proto is frozen in M2): paints aired after their own slot; mode B's locked arrival
    /// phase and cut-off offset in µs (`u64::MAX` = unlocked) and re-lock count; the
    /// thread policy the pacer got (`Elevated`, as a small code: 0 class, 1 time-constraint,
    /// 2 refused).
    pub stale: AtomicU64,
    pub lock_phase_us: AtomicU64,
    pub boundary_us: AtomicU64,
    pub relocks: AtomicU64,
    pub bursts: AtomicU64,
    pub policy_code: AtomicU64,
    /// Late-paint attribution (`crate::late`), printed at 1 Hz: the smallest `cutoff −
    /// published` of the paints taken this second (`u64::MAX` = none taken), holds resolved by
    /// a late paint so far, and `late paint:` lines held back this second past
    /// [`LATE_LINES_PER_SECOND`].
    pub margin_min_ns: AtomicU64,
    pub late_paints: AtomicU64,
    pub late_lines_this_second: AtomicU64,
    pub late_lines_suppressed: AtomicU64,
    superseded_base: AtomicU64,
    overwrites_base: AtomicU64,
    superseded_now: AtomicU64,
    overwrites_now: AtomicU64,
    /// One per configured NDI sender, in lane order (M2-D5).
    ndi: Mutex<Vec<NdiReport>>,
}

impl Stats {
    pub fn set_ndi_reports(&self, reports: Vec<NdiReport>) {
        *self.ndi.lock().unwrap_or_else(|p| p.into_inner()) = reports;
    }

    pub fn snapshot(&self, c: &Counters) -> OutputStats {
        let r = |a: &AtomicU64| a.load(Ordering::Relaxed);
        let now = clock::mono_ns();
        let ndi = self
            .ndi
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .map(|rep| rep.snapshot(now))
            .collect();
        OutputStats {
            slots: r(&self.slots),
            held: r(&self.held),
            superseded: r(&self.superseded_base) + r(&self.superseded_now),
            slots_skipped: r(&self.slots_skipped),
            submit_blocked: r(&c.submit_blocked),
            pair_partial: r(&c.pair_partial),
            ring_overwrites: r(&self.overwrites_base) + r(&self.overwrites_now),
            late_max_us: r(&self.late_max_ns) / 1000,
            last_paint_seq: r(&self.last_paint_seq),
            active_inc: r(&self.active_inc),
            ndi,
            monitor_sent: r(&self.monitor_sent),
            monitor_dropped: r(&self.monitor_dropped),
        }
    }
}

pub struct Pacer {
    pub control: Arc<Control>,
    pub stats: Arc<Stats>,
    /// Read by the oracle tests (§5.5: counters agree with the oracle).
    #[cfg_attr(not(test), allow(dead_code))]
    pub counters: Arc<Counters>,
    /// The live lane set: the fixed (dump/counting) lanes plus the NDI lanes of the moment.
    pub lanes: Arc<Lanes>,
    /// The fixed lanes `start` created, for `NdiState` to keep beside the NDI ones.
    pub fixed: Vec<LaneEntry>,
    pub tap: Arc<TapSlot>,
    /// Injection 8's one-shot slot, shared with any NDI lane's hook.
    pub block_k: Arc<AtomicU64>,
}

/// How often the monitor samples each lane. A 300 ms block (injection 8) is normally seen in
/// flight past [`SENDER_SLOW_NS`]; when a loaded host oversleeps a tick and misses it, the
/// sender's `slow_done` record still raises `SenderStall` on the next tick.
const MONITOR_TICK: Duration = Duration::from_millis(50);
/// `OutputStats` once a second.
const STATS_EVERY: u64 = 20;

struct Active {
    reader: Reader,
    inc: u64,
    probe: ProbeJudge,
    sel: Selector,
    trace: HoldTrace,
}

/// `late paint:` lines per second before the rest are counted as suppressed (a flapping
/// source could otherwise write 30 lines a second for as long as it flaps).
pub const LATE_LINES_PER_SECOND: u64 = 10;

/// Start the fixed lanes (M1's per-plane dump or counting sinks, on [`DUMP_ROW`]), the pacer
/// thread and the monitor thread. `events` carries `Up::Event`s.
pub fn start(
    cfg: Config,
    sinks: Vec<(Plane, Box<dyn FrameSink>)>,
    events: Sender<Event>,
) -> std::io::Result<Pacer> {
    let control = Arc::new(Control::default());
    let stats = Arc::new(Stats::default());
    stats.margin_min_ns.store(u64::MAX, Ordering::Relaxed);
    let counters = Arc::new(Counters::default());
    let block_k = Arc::new(AtomicU64::new(u64::MAX));
    let tap = Arc::new(TapSlot::default());
    let mut fixed = Vec::new();
    let mut joins = Vec::new();
    for (plane, s) in sinks {
        let lane = Arc::new(Lane::new(plane.label()));
        let hook = match cfg.fault.map(|f| f.kind) {
            Some(Kind::Block(p, ms)) if p == plane => {
                Some(crate::fault::submit_hook(p, ms, block_k.clone()))
            }
            _ => None,
        };
        joins.push(lane.spawn(plane, s, hook)?);
        fixed.push(LaneEntry {
            plane,
            row: DUMP_ROW,
            lane,
        });
    }
    let lanes = Arc::new(Lanes::default());
    lanes.set(fixed.clone());
    let pacer = Pacer {
        control: control.clone(),
        stats: stats.clone(),
        counters: counters.clone(),
        lanes: lanes.clone(),
        fixed,
        tap: tap.clone(),
        block_k: block_k.clone(),
    };
    let ev = events.clone();
    let (st, ct, ln, tp) = (stats.clone(), counters.clone(), lanes.clone(), tap.clone());
    std::thread::Builder::new()
        .name("pacer".into())
        .spawn(move || {
            // ADR 0087: the policy variant comes from the environment; the kit reads this
            // line from engine.log to attribute the row.
            let policy = clock::RtPolicy::from_env();
            let got = clock::elevate_timing_thread(
                policy,
                clock::TimingThread::Pacer,
                cfg.rate.period_ns(),
            );
            st.policy_code.store(
                match got {
                    clock::Elevated::Class => 0,
                    clock::Elevated::TimeConstraint { .. } => 1,
                    clock::Elevated::Refused => 2,
                },
                Ordering::Relaxed,
            );
            noplayout_proto::stderr_line!(
                "noplayout-output: pacer thread policy variant {} -> {got}",
                policy.name(),
            );
            let sent = run(&cfg, &control, &st, &ct, &ln, &tp, &ev, &block_k);
            ln.stop_all();
            tp.stop();
            for j in joins {
                match j.join() {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => {
                        noplayout_proto::stderr_line!("noplayout-output: sink close: {e}")
                    }
                    Err(_) => {
                        noplayout_proto::stderr_line!("noplayout-output: sender thread panicked")
                    }
                }
            }
            if cfg.frames.is_some() {
                let _ = ev.send(Event::DumpComplete { frames: sent });
            }
        })?;
    let (st, ct, ln, ctl) = (
        stats.clone(),
        counters.clone(),
        lanes.clone(),
        pacer.control.clone(),
    );
    std::thread::Builder::new()
        .name("monitor".into())
        .spawn(move || monitor(&ctl, &st, &ct, &ln, &events))?;
    Ok(pacer)
}

/// The rows the lanes (and the tap, when nothing else asks for pixels) need, in first-seen
/// order.
fn needed_rows(lanes: &[LaneEntry], tap: &TapSlot) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::with_capacity(2);
    for e in lanes {
        if !rows.contains(&e.row) {
            rows.push(e.row);
        }
    }
    if rows.is_empty() && tap.enabled() {
        rows.push(DUMP_ROW);
    }
    rows
}

/// Convert a paint once per needed row (M2-D1).
fn convert_rows(src: &[u8], m: &PaintMeta, rows: &[Row]) -> Rows {
    Arc::new(
        rows.iter()
            .map(|&(layout, ft)| {
                (
                    (layout, ft),
                    Arc::new(noplayout_pixels::convert(
                        src, m.width, m.height, m.stride, layout, ft,
                    )),
                )
            })
            .collect(),
    )
}

/// A held paint after the lane set changed: derive the rows it lacks from the ones it has
/// (exact for valid premultiplied input, `noplayout_pixels::derive`), so a static graphic keeps
/// the right pixels on a new sender without a fresh paint.
fn complete_rows(have: &Rows, rows: &[Row]) -> Rows {
    let mut out: Vec<(Row, Arc<Converted>)> = have.as_ref().clone();
    if let Some((from_row, from)) = have.first() {
        for &row in rows {
            if !out.iter().any(|(r, _)| *r == row) {
                out.push((
                    row,
                    Arc::new(noplayout_pixels::derive(from, *from_row, row)),
                ));
            }
        }
    }
    Arc::new(out)
}

/// The pacer loop. Returns the number of slots that carried a paint.
#[allow(clippy::too_many_arguments)]
fn run(
    cfg: &Config,
    control: &Control,
    stats: &Stats,
    counters: &Arc<Counters>,
    lanes: &Lanes,
    tap: &TapSlot,
    events: &Sender<Event>,
    block_k: &AtomicU64,
) -> u64 {
    let (rate, epoch) = (cfg.rate, cfg.epoch_mono_ns);
    let period = rate.period_ns();
    let mut active: Option<Active> = None;
    let mut pending = None;
    // Selected paints, newest first (the delay line for fault injection; else one entry).
    let mut history: VecDeque<(PaintMeta, Rows)> = VecDeque::new();
    let mut delay: usize = if cfg.fault.is_some() { 1 } else { 0 };
    let mut sent = 0u64;
    let mut last_painted_at = 0u64;
    let mut gate_open = false;
    let mut k = clock::k_at_or_after(epoch, cfg.clock.now() + period, rate);
    while !control.stop.load(Ordering::Relaxed) {
        let tk = clock::t_k(epoch, k, rate);
        let late = cfg.clock.wait_until(tk);
        stats.late_max_ns.fetch_max(late, Ordering::Relaxed);
        if late > period / 2 {
            // Never burst: drop this slot and any others already past (§5.3).
            let next = clock::k_at_or_after(epoch, cfg.clock.now(), rate).max(k + 1);
            stats.slots_skipped.fetch_add(next - k, Ordering::Relaxed);
            k = next;
            continue;
        }
        stats.slots.fetch_add(1, Ordering::Relaxed);
        let lane_set = lanes.get();
        let rows = needed_rows(&lane_set, tap);

        if let Some(req) = control
            .activate
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            // The renderer creates its ring when it gets `Configure`, which may be after the
            // engine's `Activate` reaches us: retry for up to 2 s.
            pending = Some((req, cfg.clock.now() + 2_000_000_000));
        }
        if let Some(((ring, inc, mode), until)) = pending.take() {
            match Reader::open(&ring) {
                Ok(reader) => {
                    if let Some(old) = active.take() {
                        stats
                            .superseded_base
                            .fetch_add(old.reader.superseded(), Ordering::Relaxed);
                        stats
                            .overwrites_base
                            .fetch_add(old.reader.overwrites(), Ordering::Relaxed);
                    }
                    let (probe, _) = reader.probe();
                    stats.active_inc.store(inc, Ordering::Relaxed);
                    noplayout_proto::stderr_line!(
                        "noplayout-output: reading ring {ring} (inc {inc}, mode {mode:?})"
                    );
                    active = Some(Active {
                        reader,
                        inc,
                        probe: ProbeJudge::new(probe),
                        sel: Selector::new(mode, rate, epoch),
                        trace: HoldTrace::default(),
                    });
                }
                Err(_) if cfg.clock.now() < until => {
                    pending = Some(((ring, inc, mode), until));
                }
                Err(e) => {
                    let _ = events.send(Event::ActivateFailed {
                        ring,
                        why: e.to_string(),
                    });
                }
            }
        }

        let mut fresh = false;
        // The held slot's judge, for the hold trace: set once a paint has aired (a hold
        // before the first paint is the page loading, not a late paint).
        let mut judged: Option<(u64, u64)> = None;
        if let Some(a) = active.as_mut() {
            // Selection (§5.3, ADR 0085/0086): the selector sets this slot's cut-off from the
            // slot clock and the READY paints' arrival times; the newest paint at or before
            // it airs, older ones are freed as superseded.
            let ready = a.reader.peek_ready();
            let cutoff = a.sel.cutoff(k, tk, &ready);
            let slot = a.reader.take_newest(cutoff);
            if let Some(s) = slot {
                let m = s.meta;
                a.sel.taken(k, &m);
                // Late-paint attribution (`crate::late`): the margin this paint had, and the
                // hold it ends, if any, measured against the held slot's cut-off.
                stats
                    .margin_min_ns
                    .fetch_min(cutoff.saturating_sub(m.painted_at_ns), Ordering::Relaxed);
                if let Some(lp) = a.trace.taken(k, &ready, &m) {
                    stats.late_paints.fetch_add(1, Ordering::Relaxed);
                    if stats.late_lines_this_second.fetch_add(1, Ordering::Relaxed)
                        < LATE_LINES_PER_SECOND
                    {
                        whole_line(format!("noplayout-output: {lp}"));
                    } else {
                        stats.late_lines_suppressed.fetch_add(1, Ordering::Relaxed);
                    }
                }
                // With no lane and no tap there is nothing to convert for; keep the dump row
                // so a held frame has pixels to derive from when a sender appears.
                let conv_rows = if rows.is_empty() {
                    vec![DUMP_ROW]
                } else {
                    rows.clone()
                };
                let conv = convert_rows(s.pixels(), &m, &conv_rows);
                drop(s);
                stats.last_paint_seq.store(m.paint_seq, Ordering::Relaxed);
                a.probe.paint(m.painted_at_ns, a.reader.probe());
                last_painted_at = m.painted_at_ns;
                history.push_front((m, conv));
                fresh = true;
            } else {
                judged = Some((tk, cutoff));
            }
            stats
                .superseded_now
                .store(a.reader.superseded(), Ordering::Relaxed);
            stats
                .overwrites_now
                .store(a.reader.overwrites(), Ordering::Relaxed);
            stats.stale.store(a.sel.stale(), Ordering::Relaxed);
            stats.relocks.store(a.sel.relocks(), Ordering::Relaxed);
            stats.bursts.store(a.sel.bursts(), Ordering::Relaxed);
            stats.lock_phase_us.store(
                a.sel.lock_ms().map_or(u64::MAX, |ms| (ms * 1000.0) as u64),
                Ordering::Relaxed,
            );
            stats
                .boundary_us
                .store(a.sel.boundary_ns() / 1000, Ordering::Relaxed);
            // K2g (E-057): the oldest unanswered probe outstanding 250 ms.
            let (oldest, now) = (a.probe.oldest, cfg.clock.now());
            if let Some(pseq) = a.probe.check(now, a.reader.probe()) {
                // What the judge saw, for a stall nobody injected (CI hosts, R25).
                let (latest, _) = a.reader.probe();
                noplayout_proto::stderr_line!(
                    "noplayout-output: PaintStall inc {} probe {pseq}: oldest unanswered {:?} \
                     ({} ms ago), latest probe {latest}, last paint {} ms ago, \
                     slots skipped {}, pacer late max {} ms",
                    a.inc,
                    oldest.map(|(s, _)| s),
                    oldest.map_or(0, |(_, t)| now.saturating_sub(t) / 1_000_000),
                    now.saturating_sub(last_painted_at) / 1_000_000,
                    stats.slots_skipped.load(Ordering::Relaxed),
                    stats.late_max_ns.load(Ordering::Relaxed) / 1_000_000,
                );
                let _ = events.send(Event::PaintStall {
                    inc: a.inc,
                    probe_seq: pseq,
                });
            }
        }
        if !fresh {
            // Hold: resend the previous paint with the new tc(k) (§5.3).
            match history.front().cloned() {
                Some((m, prev)) => {
                    // A lane set that changed since this paint was converted (M2-D2) gets
                    // its rows derived once, here.
                    let prev = if rows.iter().all(|r| prev.iter().any(|(s, _)| s == r)) {
                        prev
                    } else {
                        complete_rows(&prev, &rows)
                    };
                    history.push_front((m, prev));
                }
                None => {
                    k += 1;
                    continue; // nothing painted yet
                }
            }
            stats.held.fetch_add(1, Ordering::Relaxed);
            if let (Some(a), Some((tk, cutoff))) = (active.as_mut(), judged) {
                a.trace.hold(k, tk, cutoff);
            }
        }
        history.truncate(8);

        let mut tc = clock::tc_k(cfg.u0_100ns, k, rate);
        let mut pick = history.get(delay).or(history.back()).cloned();
        if let Some(f) = cfg.fault.filter(|f| f.at == sent) {
            noplayout_proto::stderr_line!(
                "noplayout-output: fault-inject {:?} at slot {k}",
                f.kind
            );
            match f.kind {
                Kind::Repeat => delay += 1,
                Kind::Skip => delay = delay.saturating_sub(1),
                Kind::Backwards => delay += 3,
                Kind::TcBump => {
                    // Exactly the next slot's timecode (`tc_k` floors, so `tc(k) + P` can miss
                    // `tc(k + 1)` by one 100 ns unit and the receiver's pairing by timecode
                    // would not collide): this frame then carries its neighbour's stamp,
                    // `timecode`/`keyTimecode` on the steps and `keyMismatch` on the pair.
                    tc = clock::tc_k(cfg.u0_100ns, k + 1, rate);
                }
                Kind::KeyPrev | Kind::Tear | Kind::ConfigureSleep(_) => {}
                Kind::Block(..) => block_k.store(k, Ordering::Relaxed),
            }
            pick = history.get(delay).or(history.back()).cloned();
            if let Some((m, conv)) = pick.clone() {
                let (spliced, loud) = inject_splice(f.kind, k, &history, delay, &m, &conv);
                for line in loud {
                    whole_line(line);
                }
                if let Some(c) = spliced {
                    pick = Some((m, c));
                }
            }
        }
        if let Some(p) = &cfg.start_after
            && !gate_open
        {
            gate_open = p.exists();
            if !gate_open {
                k += 1;
                continue;
            }
        }
        let Some((meta, conv)) = pick else {
            k += 1;
            continue;
        };
        let snap = Arc::new(Snapshot::new(
            k,
            tc,
            meta,
            !fresh,
            conv,
            lane_set.len() as u8,
            counters.clone(),
        ));
        for e in lane_set.iter() {
            e.lane.offer(snap.clone(), counters);
        }
        if tap.enabled() && sent.is_multiple_of(tap.every_n()) {
            tap.offer(snap.clone());
        }
        drop(snap);
        sent += 1;
        if cfg.frames.is_some_and(|n| sent >= n) {
            break;
        }
        k += 1;
    }
    sent
}

/// Injections 4 and 5 on the aired paint `(m, conv)` (`history[delay]`): the spliced rows, or
/// `None` with nothing to splice, plus the loud lines for whatever went out clean. The caller
/// writes the lines; a self-test fault must never air a silent clean frame.
fn inject_splice(
    kind: Kind,
    k: u64,
    history: &VecDeque<(PaintMeta, Rows)>,
    delay: usize,
    m: &PaintMeta,
    conv: &Rows,
) -> (Option<Rows>, Vec<String>) {
    let (source, side, f): (_, _, fn(&Converted, &Converted) -> Converted) = match kind {
        Kind::KeyPrev => (key_prev_source(history, delay, m), "older", key_prev),
        Kind::Tear => (tear_source(history, delay, m), "newer", tear),
        _ => return (None, Vec::new()),
    };
    let Some(other) = source else {
        let why = format!("no distinct {side} paint in the delay line; this slot went out clean");
        return (None, vec![not_applied_line(kind, k, m, &why)]);
    };
    let out = splice(conv, other, f);
    let loud = conv
        .iter()
        .zip(out.iter())
        .filter(|((_, c), (_, o))| c == o)
        .map(|((row, _), _)| {
            let why = format!("the splice left row {row:?} identical to the clean frame");
            not_applied_line(kind, k, m, &why)
        })
        .collect();
    (Some(out), loud)
}

/// Injection 4 on one row: this paint's FILL, the source paint's KEY.
fn key_prev(cur: &Converted, other: &Converted) -> Converted {
    Converted {
        fill: cur.fill.clone(),
        key: other.key.clone(),
    }
}

/// Injection 5 on one row: the lower half of FILL (and KEY) from the source paint.
fn tear(cur: &Converted, other: &Converted) -> Converted {
    let half = cur.fill.len() / 2;
    let mut fill = cur.fill.clone();
    fill[half..].copy_from_slice(&other.fill[half..]);
    let key = cur.key.as_ref().map(|k| {
        let khalf = k.len() / 2;
        let mut key = k.clone();
        if let Some(ok) = &other.key {
            key[khalf..].copy_from_slice(&ok[khalf..]);
        }
        key
    });
    Converted { fill, key }
}

/// Rows of `cur` with each row rebuilt from its own and `other`'s same-row pixels (fault
/// injections 4 and 5). A row `other` lacks (the lane set changed between the two paints,
/// review t_eb34df75) is first derived from `other`'s first row, exactly as a held paint's
/// are ([`complete_rows`]), so the fault reaches every row the aired paint carries. Only an
/// `other` with no rows at all leaves a row as is; [`inject_splice`] reports any row that
/// comes out unchanged.
fn splice(cur: &Rows, other: &Rows, f: impl Fn(&Converted, &Converted) -> Converted) -> Rows {
    Arc::new(
        cur.iter()
            .map(|(row, c)| {
                let o = match other.iter().find(|(r, _)| r == row) {
                    Some((_, o)) => f(c, o),
                    None => match other.first() {
                        Some((from_row, from)) => {
                            f(c, &noplayout_pixels::derive(from, *from_row, *row))
                        }
                        None => (**c).clone(),
                    },
                };
                (*row, Arc::new(o))
            })
            .collect(),
    )
}

/// Fault injections 4 and 5 need a *different* paint to splice in: on a held slot the delay
/// line carries the same paint twice (the hold re-pushes it), and a splice of a paint with
/// itself outputs a clean frame (t_c2d058d4: the KeyPrev self-test's miss on a loaded CI host).
fn same_paint(a: &PaintMeta, b: &PaintMeta) -> bool {
    (a.inc, a.paint_seq) == (b.inc, b.paint_seq)
}

/// Injection 4's KEY source: the newest paint older than the one aired (`history[delay]`, `m`)
/// that is a different paint, if the delay line still holds one.
fn key_prev_source<'h>(
    history: &'h VecDeque<(PaintMeta, Rows)>,
    delay: usize,
    m: &PaintMeta,
) -> Option<&'h Rows> {
    history
        .iter()
        .skip(delay + 1)
        .find(|(o, _)| !same_paint(o, m))
        .map(|(_, rows)| rows)
}

/// Injection 5's lower half: the oldest paint newer than the one aired (nearest the aired
/// slot) that is a different paint, if any.
fn tear_source<'h>(
    history: &'h VecDeque<(PaintMeta, Rows)>,
    delay: usize,
    m: &PaintMeta,
) -> Option<&'h Rows> {
    history
        .iter()
        .take(delay)
        .rev()
        .find(|(o, _)| !same_paint(o, m))
        .map(|(_, rows)| rows)
}

/// The loud line for an injection that aired a clean frame or row (nothing distinct to splice,
/// or a splice that changed nothing) instead of a silent one. The kit's must-fail rows
/// (`ndi_oracle`) look for `fault not applied`.
fn not_applied_line(kind: Kind, k: u64, m: &PaintMeta, why: &str) -> String {
    format!(
        "noplayout-output: fault-inject: {kind:?} fault not applied at slot {k}: {why} \
         (aired paint inc {} seq {})",
        m.inc, m.paint_seq
    )
}

/// 10 Hz progress monitor (§5.4) and the 1 Hz stats report.
fn monitor(
    control: &Control,
    stats: &Stats,
    counters: &Counters,
    lanes: &Lanes,
    events: &Sender<Event>,
) {
    let mut tick = 0u64;
    while !control.stop.load(Ordering::Relaxed) {
        std::thread::sleep(MONITOR_TICK);
        let now = clock::mono_ns();
        for e in lanes.get().iter() {
            let lane = &e.lane;
            let mut k5 = lane.k5.lock().unwrap_or_else(|p| p.into_inner());
            // A slow submit that finished between samples (an overslept tick on a loaded
            // host): report it once, after the fact, with its real duration.
            let done = lane
                .slow_done
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take();
            if let Some((since, took)) = done
                && since != k5.stalled_at
            {
                k5.stalled_at = since;
                let _ = events.send(Event::SenderStall {
                    plane: lane.label.clone(),
                    in_flight_ms: took / 1_000_000,
                });
            }
            let since = lane.in_flight_since.load(Ordering::Acquire);
            let age = if since == 0 {
                0
            } else {
                now.saturating_sub(since)
            };
            if age == 0 {
                (k5.slow_reported, k5.stuck_reported) = (false, false);
                continue;
            }
            let ms = age / 1_000_000;
            if age >= SENDER_STUCK_NS && !k5.stuck_reported {
                k5.stuck_reported = true;
                let _ = events.send(Event::SenderStuck {
                    plane: lane.label.clone(),
                    in_flight_ms: ms,
                });
            } else if age >= SENDER_SLOW_NS && !k5.slow_reported {
                k5.slow_reported = true;
                k5.stalled_at = since;
                let _ = events.send(Event::SenderStall {
                    plane: lane.label.clone(),
                    in_flight_ms: ms,
                });
            }
        }
        tick += 1;
        if tick.is_multiple_of(STATS_EVERY) {
            let _ = events.send(Event::OutputStats(stats.snapshot(counters)));
            // The selector's state beside the counters (ADR 0085/0086): the kit's engine.log
            // attributes each hold to a late paint, a late wake or a stale air, and shows
            // mode B's lock.
            let r = |a: &AtomicU64| a.load(Ordering::Relaxed);
            let lock = match r(&stats.lock_phase_us) {
                u64::MAX => "unlocked".to_owned(),
                us => format!("phase {:.2} ms", us as f64 / 1000.0),
            };
            // Per lane, the two halves of `submit_blocked`: displaced while the sender was in
            // the SDK (a blocked send) and displaced while it waited between submits (a late
            // lane wake); the kit's attribution reads which one a skip was.
            let displaced: Vec<String> = lanes
                .get()
                .iter()
                .map(|e| {
                    format!(
                        "{} {}/{}",
                        e.plane.label(),
                        r(&e.lane.displaced_in_submit),
                        r(&e.lane.displaced_waiting)
                    )
                })
                .collect();
            whole_line(format!(
                "noplayout-output: pacer 1 Hz: slots {} held {} skipped {} stale {} late max {} us \
                 | selector {lock} cut-off {:.2} ms before T_k, relocks {} bursts {} | policy {} \
                 | displaced in-submit/waiting {} | paint margin min {} this second, late paints {} \
                 (lines suppressed {})",
                r(&stats.slots),
                r(&stats.held),
                r(&stats.slots_skipped),
                r(&stats.stale),
                r(&stats.late_max_ns) / 1000,
                r(&stats.boundary_us) as f64 / 1000.0,
                r(&stats.relocks),
                r(&stats.bursts),
                match r(&stats.policy_code) {
                    0 => "class",
                    1 => "time-constraint",
                    _ => "refused",
                },
                displaced.join(", "),
                match stats.margin_min_ns.swap(u64::MAX, Ordering::Relaxed) {
                    u64::MAX => "n/a".to_owned(),
                    ns => format!("{:.2} ms", ns as f64 / 1e6),
                },
                r(&stats.late_paints),
                r(&stats.late_lines_suppressed),
            ));
            stats.late_lines_this_second.store(0, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
pub(crate) fn lane_pairs(p: &Pacer) -> Vec<(Plane, Arc<Lane>)> {
    p.lanes
        .get()
        .iter()
        .map(|e| (e.plane, e.lane.clone()))
        .collect()
}

#[cfg(test)]
pub(crate) fn single_row(c: Converted) -> Rows {
    Arc::new(vec![(DUMP_ROW, Arc::new(c))])
}

/// Injections 4 and 5's source paints (t_c2d058d4).
#[cfg(test)]
mod inject_tests {
    use super::*;

    fn meta(inc: u64, seq: u64) -> PaintMeta {
        PaintMeta {
            inc,
            paint_seq: seq,
            painted_at_ns: 0,
            width: 1,
            height: 1,
            stride: 4,
        }
    }

    /// A delay line, newest first, of paints named by seq (a held slot repeats its seq).
    fn line(seqs: &[u64]) -> VecDeque<(PaintMeta, Rows)> {
        seqs.iter()
            .map(|&s| {
                (
                    meta(1, s),
                    single_row(Converted {
                        fill: vec![s as u8; 4],
                        key: Some(vec![s as u8]),
                    }),
                )
            })
            .collect()
    }

    fn seq(r: Option<&Rows>) -> Option<u8> {
        r.map(|r| r[0].1.fill[0])
    }

    #[test]
    fn key_prev_takes_the_newest_distinct_older_paint() {
        // Aired: history[1].
        assert_eq!(
            seq(key_prev_source(&line(&[10, 9, 8, 7]), 1, &meta(1, 9))),
            Some(8)
        );
        // The previous slot held paint 9: skip the copy.
        assert_eq!(
            seq(key_prev_source(&line(&[10, 9, 9, 9, 7]), 1, &meta(1, 9))),
            Some(7)
        );
        // Nothing older is a different paint: not applied.
        assert_eq!(
            seq(key_prev_source(&line(&[10, 9, 9, 9]), 1, &meta(1, 9))),
            None
        );
        assert_eq!(seq(key_prev_source(&line(&[10, 9]), 1, &meta(1, 9))), None);
        // A deeper delay (after a repeat or backwards shift) looks past its own slot.
        assert_eq!(
            seq(key_prev_source(
                &line(&[12, 11, 10, 10, 9]),
                2,
                &meta(1, 10)
            )),
            Some(9)
        );
    }

    #[test]
    fn tear_takes_the_nearest_distinct_newer_paint() {
        assert_eq!(
            seq(tear_source(&line(&[10, 9, 8]), 1, &meta(1, 9))),
            Some(10)
        );
        // The newest slot held the aired paint: nothing newer differs, not applied.
        assert_eq!(seq(tear_source(&line(&[9, 9, 8]), 1, &meta(1, 9))), None);
        // Nearest the aired slot first, past a held copy.
        assert_eq!(
            seq(tear_source(&line(&[12, 11, 10, 10, 9]), 3, &meta(1, 10))),
            Some(11)
        );
        assert_eq!(seq(tear_source(&line(&[9, 8]), 0, &meta(1, 9))), None);
    }

    /// The same sequence number from a new ring incarnation is a different paint.
    #[test]
    fn a_new_incarnation_is_a_different_paint() {
        let mut h = line(&[10, 9, 9]);
        h[2].0.inc = 2;
        assert_eq!(seq(key_prev_source(&h, 1, &meta(1, 9))), Some(9));
    }

    #[test]
    fn the_not_applied_line_is_loud() {
        let l = not_applied_line(Kind::KeyPrev, 57, &meta(3, 172), "no distinct older paint");
        assert!(l.contains("fault not applied"), "{l}");
        assert!(
            l.contains("KeyPrev") && l.contains("slot 57") && l.contains("seq 172"),
            "{l}"
        );
    }

    // Review t_eb34df75: a lane set that changed between two paints (a FillKey sender
    // switching Unshaped → Shaped) leaves the splice source without the aired paint's newest
    // row. The fixed dump row is in both.
    const FIXED: Row = DUMP_ROW;
    const OLD: Row = (
        noplayout_pixels::Layout::FillAlpha,
        noplayout_pixels::FillType::Unshaped,
    );
    const NEW: Row = (
        noplayout_pixels::Layout::FillKey,
        noplayout_pixels::FillType::Shaped,
    );

    /// A 2×1 premultiplied paint (valid: every colour ≤ its alpha, 60·s), its alpha and its
    /// un-premultiplied colour distinct per seq, converted for `rows` as the pacer does.
    fn paint(s: u8, rows: &[Row]) -> (PaintMeta, Rows) {
        let a = 60 * s;
        let src = [20, 30, 10 * s + 5, a, s + 6, 9, 11, a - 1];
        let m = PaintMeta {
            width: 2,
            stride: 8,
            ..meta(1, u64::from(s))
        };
        (m, convert_rows(&src, &m, rows))
    }

    fn row(r: &Rows, want: Row) -> &Converted {
        &r.iter().find(|(x, _)| *x == want).expect("row present").1
    }

    /// The reviewer's probe: newest-first seqs 3, 2, 1, delay 1. Paint 2 airs with rows
    /// `[FIXED, NEW]`; paint 1, the KEY source, has only `[FIXED, OLD]`. Every aired row must
    /// carry paint 1's KEY, the new row included (derived exactly from paint 1), and nothing
    /// is reported as not applied.
    #[test]
    fn key_prev_reaches_a_row_the_older_paint_lacks() {
        let h: VecDeque<_> = [
            paint(3, &[FIXED, NEW]),
            paint(2, &[FIXED, NEW]),
            paint(1, &[FIXED, OLD]),
        ]
        .into();
        let (m, conv) = h[1].clone();
        assert!(
            !h[2].1.iter().any(|(r, _)| *r == NEW),
            "precondition: the source lacks the new row"
        );
        let (out, loud) = inject_splice(Kind::KeyPrev, 9, &h, 1, &m, &conv);
        let out = out.expect("a distinct older paint exists");
        assert!(loud.is_empty(), "{loud:?}");
        assert_eq!(out.len(), conv.len(), "the aired rows, no more");
        let src = paint(1, &[FIXED, NEW]).1;
        for &r in &[FIXED, NEW] {
            let (o, clean) = (row(&out, r), row(&conv, r));
            assert_eq!(o.fill, clean.fill, "{r:?}: FILL is the aired paint's");
            assert_ne!(o.key, clean.key, "{r:?}: KEY was faulted");
            assert_eq!(o.key, row(&src, r).key, "{r:?}: KEY is paint 1's");
        }
    }

    /// The same for injection 5: the newer paint (seq 3) lost the aired paint's row.
    #[test]
    fn tear_reaches_a_row_the_newer_paint_lacks() {
        let h: VecDeque<_> = [
            paint(3, &[FIXED, OLD]),
            paint(2, &[FIXED, NEW]),
            paint(1, &[FIXED, NEW]),
        ]
        .into();
        let (m, conv) = h[1].clone();
        let (out, loud) = inject_splice(Kind::Tear, 9, &h, 1, &m, &conv);
        let out = out.expect("a distinct newer paint exists");
        assert!(loud.is_empty(), "{loud:?}");
        let src = paint(3, &[FIXED, NEW]).1;
        for &r in &[FIXED, NEW] {
            let (o, clean, s) = (row(&out, r), row(&conv, r), row(&src, r));
            let half = clean.fill.len() / 2;
            assert_eq!(o.fill[..half], clean.fill[..half], "{r:?}: top half stays");
            assert_eq!(
                o.fill[half..],
                s.fill[half..],
                "{r:?}: bottom half is paint 3's"
            );
            assert_ne!(o.fill, clean.fill, "{r:?}: FILL was faulted");
        }
    }

    /// A row the splice cannot change (no KEY plane under injection 4; equal pixels from a
    /// distinct paint) is named in a loud line, never aired clean in silence.
    #[test]
    fn a_row_the_splice_leaves_clean_is_reported() {
        let h: VecDeque<_> = [paint(2, &[OLD, FIXED]), paint(1, &[OLD, FIXED])].into();
        let (m, conv) = h[0].clone();
        let (out, loud) = inject_splice(Kind::KeyPrev, 7, &h, 0, &m, &conv);
        assert!(out.is_some());
        assert_eq!(loud.len(), 1, "{loud:?}");
        let l = &loud[0];
        assert!(
            l.contains("KeyPrev fault not applied at slot 7") && l.contains(&format!("{OLD:?}")),
            "{l}"
        );
        assert!(!l.contains(&format!("{FIXED:?}")), "FIXED was faulted: {l}");

        // Two distinct paints with identical pixels: every row went out clean, each named.
        let (m3, rows3) = paint(2, &[FIXED, NEW]);
        let m3 = PaintMeta { paint_seq: 3, ..m3 };
        let h: VecDeque<_> = [(m3, rows3), paint(2, &[FIXED, NEW])].into();
        let (m, conv) = h[1].clone();
        let (_, loud) = inject_splice(Kind::Tear, 8, &h, 1, &m, &conv);
        assert_eq!(loud.len(), 2, "{loud:?}");
        assert!(
            loud.iter()
                .all(|l| l.contains("Tear fault not applied at slot 8"))
        );
    }
}
