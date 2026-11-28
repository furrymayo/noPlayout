//! The pacer (PLAN §2.4a, §5.1, §5.3): the channel clock, paint selection from the active
//! ring, the one conversion per slot, and the hand-off to the per-plane lanes. Plus the 10 Hz
//! progress monitor (§5.4) and the paint-probe check (K2g, E-057).

use crate::fault::{Fault, Kind};
use crate::sink::{self, Converted, Counters, FrameSink, Lane, Plane, Snapshot};
use noplayout_frames::clock::{self, Rate};
use noplayout_frames::{PaintMeta, Reader};
use noplayout_proto::{DriveMode, Event, OutputStats};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Selection guard: a paint must be complete 1 ms before `T_k` (§5.3).
pub const GUARD_NS: u64 = 1_000_000;
/// Mode B: after a crossing skip, no repeat in the next 900 slots (§5.3).
pub const HYSTERESIS_SLOTS: u64 = 900;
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
    /// When [`ProbeJudge::check`] last ran, and how many windows a host stall restarted.
    last_check: Option<u64>,
    pub host_stalls: u64,
}

/// A gap between two once-per-slot checks this long is a stall of the whole host.
pub const HOST_STALL_NS: u64 = 100_000_000;

impl ProbeJudge {
    /// Probes up to `seq` (the ring's at activation) count as answered.
    pub fn new(seq: u64) -> Self {
        Self {
            answered: seq,
            reported: seq,
            oldest: None,
            armed: false,
            last_check: None,
            host_stalls: 0,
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
        // A gap between two checks longer than HOST_STALL_NS means this process did not run
        // either: the host stalled, not the GPU (CI macos-arm64: a PaintStall judged 209 ms
        // after it was due, the pacer itself late by 112 ms). Failing over to another renderer
        // on the same stalled host does not help, so the window restarts (ADR 0068).
        let host_stalled = self
            .last_check
            .is_some_and(|t| now_ns.saturating_sub(t) >= HOST_STALL_NS);
        self.last_check = Some(now_ns);
        if !self.armed || latest.0 <= self.answered {
            self.oldest = None;
            return None;
        }
        if host_stalled && let Some((seq, _)) = self.oldest {
            self.oldest = Some((seq, now_ns));
            self.host_stalls += 1;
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
    superseded_base: AtomicU64,
    overwrites_base: AtomicU64,
    superseded_now: AtomicU64,
    overwrites_now: AtomicU64,
}

impl Stats {
    pub fn snapshot(&self, c: &Counters) -> OutputStats {
        let r = |a: &AtomicU64| a.load(Ordering::Relaxed);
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
        }
    }
}

pub struct Pacer {
    pub control: Arc<Control>,
    pub stats: Arc<Stats>,
    /// Read by the oracle tests (§5.5: counters agree with the oracle).
    #[cfg_attr(not(test), allow(dead_code))]
    pub counters: Arc<Counters>,
    pub lanes: Vec<(Plane, Arc<Lane>)>,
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
    mode: DriveMode,
    probe: ProbeJudge,
}

/// Start the lanes, the pacer thread and the monitor thread. `events` carries `Up::Event`s.
pub fn start(
    cfg: Config,
    sinks: Vec<(Plane, Box<dyn FrameSink>)>,
    events: Sender<Event>,
) -> std::io::Result<Pacer> {
    let control = Arc::new(Control::default());
    let stats = Arc::new(Stats::default());
    let counters = Arc::new(Counters::default());
    let block_k = Arc::new(AtomicU64::new(u64::MAX));
    let mut lanes = Vec::new();
    let mut joins = Vec::new();
    for (plane, s) in sinks {
        let lane = Arc::new(Lane::default());
        let hook = match cfg.fault.map(|f| f.kind) {
            Some(Kind::Block(p, ms)) if p == plane => {
                Some(crate::fault::submit_hook(p, ms, block_k.clone()))
            }
            _ => None,
        };
        joins.push(lane.spawn(plane, s, hook)?);
        lanes.push((plane, lane));
    }
    let pacer = Pacer {
        control: control.clone(),
        stats: stats.clone(),
        counters: counters.clone(),
        lanes: lanes.clone(),
    };
    let ev = events.clone();
    let (st, ct, ln) = (stats.clone(), counters.clone(), lanes.clone());
    std::thread::Builder::new()
        .name("pacer".into())
        .spawn(move || {
            if !clock::elevate_current_thread() {
                eprintln!("noplayout-output: pacer runs at normal priority");
            }
            let sent = run(&cfg, &control, &st, &ct, &ln, &ev, &block_k);
            for (_, l) in &ln {
                l.stop();
            }
            for j in joins {
                match j.join() {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => eprintln!("noplayout-output: sink close: {e}"),
                    Err(_) => eprintln!("noplayout-output: sender thread panicked"),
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

/// The pacer loop. Returns the number of slots that carried a paint.
fn run(
    cfg: &Config,
    control: &Control,
    stats: &Stats,
    counters: &Arc<Counters>,
    lanes: &[(Plane, Arc<Lane>)],
    events: &Sender<Event>,
    block_k: &AtomicU64,
) -> u64 {
    let (rate, epoch) = (cfg.rate, cfg.epoch_mono_ns);
    let period = rate.period_ns();
    let planes = lanes.len() as u8;
    let mut active: Option<Active> = None;
    let mut pending = None;
    // Selected paints, newest first (the delay line for fault injection; else one entry).
    let mut history: VecDeque<(PaintMeta, Arc<Converted>)> = VecDeque::new();
    let mut delay: usize = if cfg.fault.is_some() { 1 } else { 0 };
    let mut last_seq = 0u64;
    let mut hysteresis_until = 0u64;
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
                    eprintln!("noplayout-output: reading ring {ring} (inc {inc}, mode {mode:?})");
                    active = Some(Active {
                        reader,
                        inc,
                        mode,
                        probe: ProbeJudge::new(probe),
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
        if let Some(a) = active.as_mut() {
            let mut slot = a.reader.take_newest(tk.saturating_sub(GUARD_NS));
            if slot.is_none() && a.mode == DriveMode::B && k < hysteresis_until {
                // Inside the hysteresis window a paint up to 1 ms late is taken (§5.3).
                slot = a.reader.take_newest(tk);
            }
            if let Some(s) = slot {
                let m = s.meta;
                let conv = sink::convert(s.pixels(), m.width, m.height, m.stride);
                drop(s);
                if a.mode == DriveMode::B && last_seq > 0 && m.paint_seq >= last_seq + 2 {
                    hysteresis_until = k + HYSTERESIS_SLOTS;
                }
                last_seq = m.paint_seq;
                stats.last_paint_seq.store(m.paint_seq, Ordering::Relaxed);
                a.probe.paint(m.painted_at_ns, a.reader.probe());
                last_painted_at = m.painted_at_ns;
                history.push_front((m, Arc::new(conv)));
                fresh = true;
            }
            stats
                .superseded_now
                .store(a.reader.superseded(), Ordering::Relaxed);
            stats
                .overwrites_now
                .store(a.reader.overwrites(), Ordering::Relaxed);
            // K2g (E-057): the oldest unanswered probe outstanding 250 ms.
            let (oldest, now) = (a.probe.oldest, cfg.clock.now());
            if let Some(pseq) = a.probe.check(now, a.reader.probe()) {
                // What the judge saw, for a stall nobody injected (CI hosts, R25).
                let (latest, _) = a.reader.probe();
                eprintln!(
                    "noplayout-output: PaintStall inc {} probe {pseq}: oldest unanswered {:?} \
                     ({} ms ago), latest probe {latest}, last paint {} ms ago, \
                     slots skipped {}, pacer late max {} ms, host stalls skipped {}",
                    a.inc,
                    oldest.map(|(s, _)| s),
                    oldest.map_or(0, |(_, t)| now.saturating_sub(t) / 1_000_000),
                    now.saturating_sub(last_painted_at) / 1_000_000,
                    stats.slots_skipped.load(Ordering::Relaxed),
                    stats.late_max_ns.load(Ordering::Relaxed) / 1_000_000,
                    a.probe.host_stalls,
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
                Some(prev) => history.push_front(prev),
                None => {
                    k += 1;
                    continue; // nothing painted yet
                }
            }
            stats.held.fetch_add(1, Ordering::Relaxed);
        }
        history.truncate(8);

        let mut tc = clock::tc_k(cfg.u0_100ns, k, rate);
        let mut pick = history.get(delay).or(history.back()).cloned();
        if let Some(f) = cfg.fault.filter(|f| f.at == sent) {
            eprintln!("noplayout-output: fault-inject {:?} at slot {k}", f.kind);
            match f.kind {
                Kind::Repeat => delay += 1,
                Kind::Skip => delay = delay.saturating_sub(1),
                Kind::Backwards => delay += 3,
                Kind::TcBump => {
                    tc += i64::try_from((u64::from(rate.den) * 10_000_000) / u64::from(rate.num))
                        .unwrap_or(0);
                }
                Kind::KeyPrev | Kind::Tear => {}
                Kind::Block(..) => block_k.store(k, Ordering::Relaxed),
            }
            pick = history.get(delay).or(history.back()).cloned();
            if let Some((m, conv)) = pick.clone() {
                let spliced = match f.kind {
                    Kind::KeyPrev => history.get(delay + 1).map(|(_, prev)| Converted {
                        fill: conv.fill.clone(),
                        key: prev.key.clone(),
                    }),
                    Kind::Tear => {
                        delay
                            .checked_sub(1)
                            .and_then(|d| history.get(d))
                            .map(|(_, next)| {
                                let half = conv.fill.len() / 2;
                                let mut fill = conv.fill.clone();
                                fill[half..].copy_from_slice(&next.fill[half..]);
                                let khalf = conv.key.len() / 2;
                                let mut key = conv.key.clone();
                                key[khalf..].copy_from_slice(&next.key[khalf..]);
                                Converted { fill, key }
                            })
                    }
                    _ => None,
                };
                if let Some(c) = spliced {
                    pick = Some((m, Arc::new(c)));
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
            planes,
            counters.clone(),
        ));
        for (_, lane) in lanes {
            lane.offer(snap.clone(), counters);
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

/// 10 Hz progress monitor (§5.4) and the 1 Hz stats report.
fn monitor(
    control: &Control,
    stats: &Stats,
    counters: &Counters,
    lanes: &[(Plane, Arc<Lane>)],
    events: &Sender<Event>,
) {
    let mut reported: Vec<(bool, bool)> = vec![(false, false); lanes.len()];
    // The `in_flight_since` of the submit each lane last raised `SenderStall` for.
    let mut stalled_at: Vec<u64> = vec![0; lanes.len()];
    let mut tick = 0u64;
    while !control.stop.load(Ordering::Relaxed) {
        std::thread::sleep(MONITOR_TICK);
        let now = clock::mono_ns();
        for (i, (plane, lane)) in lanes.iter().enumerate() {
            // A slow submit that finished between samples (an overslept tick on a loaded
            // host): report it once, after the fact, with its real duration.
            let done = lane
                .slow_done
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take();
            if let Some((since, took)) = done
                && since != stalled_at[i]
            {
                stalled_at[i] = since;
                let _ = events.send(Event::SenderStall {
                    plane: plane.label().into(),
                    in_flight_ms: took / 1_000_000,
                });
            }
            let since = lane.in_flight_since.load(Ordering::Acquire);
            let age = if since == 0 {
                0
            } else {
                now.saturating_sub(since)
            };
            let (slow, stuck) = &mut reported[i];
            if age == 0 {
                (*slow, *stuck) = (false, false);
                continue;
            }
            let ms = age / 1_000_000;
            if age >= SENDER_STUCK_NS && !*stuck {
                *stuck = true;
                let _ = events.send(Event::SenderStuck {
                    plane: plane.label().into(),
                    in_flight_ms: ms,
                });
            } else if age >= SENDER_SLOW_NS && !*slow {
                *slow = true;
                stalled_at[i] = since;
                let _ = events.send(Event::SenderStall {
                    plane: plane.label().into(),
                    in_flight_ms: ms,
                });
            }
        }
        tick += 1;
        if tick.is_multiple_of(STATS_EVERY) {
            let _ = events.send(Event::OutputStats(stats.snapshot(counters)));
        }
    }
}
