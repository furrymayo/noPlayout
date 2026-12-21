//! The eight injected faults of PLAN §5.5 on the M1 paint-dump path: the real pacer, ring,
//! lanes and `DumpSink`, then the oracle reading the dump's pixels and timecodes. The source
//! is a synthetic painter drawing the frame-oracle patches (the reference encoder), one paint
//! per slot at `T_k − P/2`, on a virtual clock so the result does not depend on the host's
//! timer. (The real-CEF run of the fixture is spike S1a.)

use super::*;
use crate::fault::{Fault, Kind};
use crate::sink::Lane;
use noplayout_frames::Writer;
use noplayout_oracle::analyze::{Mode, Spec, analyze};
use noplayout_oracle::layout;
use noplayout_proto::DriveMode;
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub(super) const W: u32 = 640;
pub(super) const H: u32 = 480;

pub(super) struct Painter {
    w: Writer,
    next: u64,
    epoch: u64,
    /// Injection 7: freeze the time base for 10 paints from this one.
    freeze_at: Option<u64>,
    frozen_s: u64,
}

/// The test clock: virtual (the dump tests, as fast as the sinks allow) or paced in real time
/// (the NDI receiver tests, so the SDK and the receiver see frames at the channel's rate)
/// while the painter stays deterministic either way: one paint per slot at `T_k − P/2`,
/// published before the pacer wakes.
pub(super) struct Virtual {
    now: Mutex<u64>,
    painter: Mutex<Painter>,
    lanes: OnceLock<Vec<(Plane, Arc<Lane>)>>,
    /// Only the Block injection leaves a lane in `submit`; otherwise always wait for the sinks
    /// (a slow runner's disk must not turn into a dropped slot).
    block: Option<Plane>,
    /// The one `submit` (its `in_flight_since`) the Block injection holds; no other is exempt.
    blocked_submit: Mutex<Option<u64>>,
    /// Real pacing: `(virtual epoch, real instant it maps to)`.
    pace: Option<(u64, Instant)>,
    epoch: u64,
    /// The pacer's injection-8 slot ([`pacer::Pacer::block_k`]), for [`HoldBlocked`].
    block_k: OnceLock<Arc<AtomicU64>>,
    /// Each dump sink's unwritten jobs ([`DumpSink::pending_jobs`]): each slot waits for 0.
    dumps: Mutex<Vec<(Plane, Arc<AtomicU64>)>>,
}

/// How long a slot waits for the lanes and dump writers before giving up on them: generous, as
/// a hosted runner's disk can hold a file create past 1 s, and the writer-stall test pauses
/// [`crate::sink::WRITER_STALL_FILL_WAIT`] plus its stall; only a hung sink should reach this.
const SINK_WAIT: Duration = Duration::from_secs(20);

/// How many slots past its own the blocked submit is held ([`HoldBlocked`]).
pub(super) const BLOCK_HOLD_SLOTS: u64 = 4;
/// KEY slots a held block provably loses: the pacer has offered slots k+1 … k+HOLD−1 by the
/// time the clock reaches k+HOLD, and each but the last was displaced by the next.
pub(super) const BLOCK_LANDED_MIN: u64 = BLOCK_HOLD_SLOTS - 2;

/// Injection 8, landed deterministically (t_c2d058d4). The `Virtual` clock exempts the blocked
/// submit only after 100 ms in flight, so a pacer the host did not run for the rest of the
/// 300 ms block offered no later slot and the block displaced nothing: a clean dump the oracle
/// rightly passed (CI macos-arm64). This wraps the blocked plane's sink: the real
/// `submit_hook` still sleeps its 300 ms first (the stall detector's input), then the first
/// submit at or after the fault slot does not return until the virtual clock has advanced
/// [`BLOCK_HOLD_SLOTS`] slots past it, so the plane loses at least [`BLOCK_LANDED_MIN`]
/// slots however the host schedules the pacer.
pub(super) struct HoldBlocked {
    inner: Box<dyn FrameSink>,
    virt: Arc<Virtual>,
    done: bool,
}

impl FrameSink for HoldBlocked {
    fn submit(&mut self, plane: Plane, s: &crate::sink::Snapshot) -> std::io::Result<()> {
        let r = self.inner.submit(plane, s);
        let at = self
            .virt
            .block_k
            .get()
            .map_or(u64::MAX, |a| a.load(Ordering::Relaxed));
        if !self.done && at != u64::MAX && s.k >= at {
            self.done = true;
            self.virt.hold_until_slot(s.k + BLOCK_HOLD_SLOTS);
        }
        r
    }
    fn idle(&mut self) {
        self.inner.idle();
    }
    fn finish(&mut self) -> std::io::Result<()> {
        self.inner.finish()
    }
}

impl Virtual {
    /// A clock whose painter writes `ring` (created here, `W`×`H`, 3 slots).
    pub(super) fn new(
        ring: &str,
        epoch: u64,
        fault: Option<Fault>,
        freeze_at: Option<u64>,
        real_pace: bool,
    ) -> Arc<Virtual> {
        Arc::new(Virtual {
            now: Mutex::new(epoch),
            painter: Mutex::new(Painter {
                w: Writer::create(ring, 3, W, H).unwrap(),
                next: 1,
                epoch,
                freeze_at,
                frozen_s: 0,
            }),
            lanes: OnceLock::new(),
            block: match fault {
                Some(Fault {
                    kind: Kind::Block(p, _),
                    ..
                }) => Some(p),
                _ => None,
            },
            blocked_submit: Mutex::new(None),
            pace: real_pace.then(|| (epoch, Instant::now())),
            epoch,
            block_k: OnceLock::new(),
            dumps: Mutex::new(Vec::new()),
        })
    }

    /// Have each slot wait for `plane`'s dump writer to finish every job queued so far
    /// ([`DumpSink::pending_jobs`]).
    pub(super) fn drain_dump(&self, plane: Plane, pending: Arc<AtomicU64>) {
        self.dumps.lock().unwrap().push((plane, pending));
    }

    /// The lanes whose sinks each slot waits for (set once the pacer and its lanes exist), and
    /// the pacer's injection-8 slot.
    pub(super) fn set_lanes(&self, lanes: Vec<(Plane, Arc<Lane>)>, block_k: Arc<AtomicU64>) {
        let _ = self.lanes.set(lanes);
        let _ = self.block_k.set(block_k);
    }

    /// `sink` for `plane`, wrapped in [`HoldBlocked`] when this run blocks that plane.
    pub(super) fn wrap(
        self: &Arc<Self>,
        plane: Plane,
        sink: Box<dyn FrameSink>,
    ) -> Box<dyn FrameSink> {
        if self.block == Some(plane) {
            Box::new(HoldBlocked {
                inner: sink,
                virt: self.clone(),
                done: false,
            })
        } else {
            sink
        }
    }

    /// Return once the pacer has reached slot `k` (bounded only against a hung test).
    fn hold_until_slot(&self, k: u64) {
        let t = clock::t_k(self.epoch, k, Rate::P5994);
        let until = Instant::now() + Duration::from_secs(20);
        while pacer::Clock::now(self) < t && Instant::now() < until {
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}

impl pacer::Clock for Virtual {
    fn now(&self) -> u64 {
        *self.now.lock().unwrap()
    }
    fn wait_until(&self, t: u64) -> u64 {
        // Let the sinks finish the previous slot: every lane's `submit` has returned (a lane in
        // `submit` for 100 ms is the one injection 8 blocks, and is left alone), then every
        // dump writer has written every job queued so far. Without the second, the virtual
        // pacer outruns the disk: the dump queue fills and one slow file create blocks the
        // next `submit` of both planes, read as a `SenderStall` (t_1b194f86, t_b2316526).
        // The writer drains on its own thread, so a held injection-8 submit is not waited on
        // here and its plane's writer still empties.
        if let Some(lanes) = self.lanes.get() {
            let until = Instant::now() + SINK_WAIT;
            loop {
                let submitted = lanes.iter().all(|(plane, l)| {
                    let since = l.in_flight_since.load(Ordering::Acquire);
                    l.is_idle()
                        || (self.block == Some(*plane)
                            && since != 0
                            && clock::mono_ns() - since > 100_000_000
                            && *self.blocked_submit.lock().unwrap().get_or_insert(since) == since)
                });
                // After the lanes: a returned `submit` has already counted its job.
                let behind = self.dumps.lock().unwrap().iter().find_map(|(plane, n)| {
                    let n = n.load(Ordering::Acquire);
                    (n != 0).then_some((*plane, n))
                });
                if submitted && behind.is_none() {
                    break;
                }
                if Instant::now() >= until {
                    // A lane still in `submit` is a real dropped slot then; a writer that has
                    // not written a queued file in this long is hung.
                    if let Some((plane, n)) = behind {
                        panic!(
                            "virtual clock: the {} dump writer still has {n} unwritten job(s) \
                             after {} s",
                            plane.label(),
                            SINK_WAIT.as_secs()
                        );
                    }
                    break;
                }
                std::thread::sleep(Duration::from_micros(200));
            }
        }
        match self.pace {
            Some((epoch, origin)) => {
                let deadline = origin + Duration::from_nanos(t.saturating_sub(epoch));
                let now = Instant::now();
                if deadline > now {
                    std::thread::sleep(deadline - now);
                }
            }
            None => std::thread::sleep(Duration::from_millis(2)),
        }
        let rate = Rate::P5994;
        let lead = rate.period_ns() / 2;
        let mut p = self.painter.lock().unwrap();
        while clock::t_k(p.epoch, p.next, rate) - lead <= t {
            let at = clock::t_k(p.epoch, p.next, rate) - lead;
            let mut s_us = at / 1000;
            match p.freeze_at {
                Some(f) if p.next == f => p.frozen_s = s_us,
                Some(f) if p.next > f && p.next < f + 10 => s_us = p.frozen_s,
                _ => {}
            }
            let n = p.next as u32;
            if let Some(mut slot) = p.w.begin() {
                layout::paint(&mut slot.pixels()[..(W * H * 4) as usize], W, H, n, s_us, n);
                slot.publish(at, W, H, W * 4);
            }
            p.next += 1;
        }
        *self.now.lock().unwrap() = t;
        0
    }
}

/// One dump run: the oracle's report, the output process's events and its final counters.
struct Run {
    report: noplayout_oracle::analyze::Report,
    events: Vec<Event>,
    stats: noplayout_proto::OutputStats,
    /// KEY submits that took at least `SENDER_SLOW_NS`, as the KEY lane timed them.
    key_slow_submits: u64,
}

fn dump_run(tag: &str, fault: Option<Fault>, freeze_at: Option<u64>) -> Run {
    dump_run_with(tag, fault, freeze_at, None)
}

/// A one-time writer stall on both planes' dump sinks: `(file, stall)` as in
/// [`DumpSink::create_stalling`].
type WriterStall = Option<(u64, Duration)>;

/// [`dump_run`] whose dump writers, both planes, stall once (`writer_stall`). Asserts the
/// stall landed on both before returning.
fn dump_run_with(
    tag: &str,
    fault: Option<Fault>,
    freeze_at: Option<u64>,
    writer_stall: WriterStall,
) -> Run {
    let ring = format!("npt{tag}{:x}", std::process::id());
    let dir = std::env::temp_dir().join(format!("np-oracle-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let epoch = 1_000_000_000_000u64;
    let virt = Virtual::new(&ring, epoch, fault, freeze_at, false);
    let crops = layout::crops(W, H);
    let sinks: Vec<(Plane, Box<dyn FrameSink>)> = [Plane::Fill, Plane::Key]
        .into_iter()
        .map(|p| {
            let s = match writer_stall {
                None => DumpSink::create(&dir, p, crops.clone()),
                Some((file, stall)) => {
                    DumpSink::create_stalling(&dir, p, crops.clone(), file, stall)
                }
            }
            .unwrap();
            virt.drain_dump(p, s.pending_jobs());
            (p, virt.wrap(p, Box::new(s)))
        })
        .collect();
    let frames = 300;
    let (tx, rx) = mpsc::channel();
    let p = pacer::start(
        pacer::Config {
            rate: Rate::P5994,
            epoch_mono_ns: epoch,
            u0_100ns: 0,
            frames: Some(frames),
            start_after: None,
            fault,
            clock: virt.clone(),
        },
        sinks,
        tx,
    )
    .unwrap();
    virt.set_lanes(pacer::lane_pairs(&p), p.block_k.clone());
    let key_lane = pacer::lane_pairs(&p)
        .into_iter()
        .find_map(|(plane, l)| (plane == Plane::Key).then_some(l))
        .expect("a KEY lane");
    *p.control.activate.lock().unwrap() = Some((ring.clone(), 3, DriveMode::A));
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut events = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::DumpComplete { .. }) => break,
            Ok(e) => events.push(e),
            Err(_) => assert!(Instant::now() < deadline, "{tag}: pacer did not finish"),
        }
    }
    p.control.stop.store(true, Ordering::Relaxed);
    let stats = p.stats.snapshot(&p.counters);
    events.extend(rx.try_iter());
    let _ = noplayout_frames::shm::unlink(&ring);
    if writer_stall.is_some() {
        // First, that the injection landed: each plane's writer took its stall.
        for p in [Plane::Fill, Plane::Key] {
            assert!(
                DumpSink::take_writer_stall(&dir, p),
                "{tag}: the {} writer stall did not land",
                p.label()
            );
        }
    }
    let (obs, key_tcs) = noplayout_oracle::dump::read(&dir).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let spec = Spec {
        mode: Mode::A,
        num: 60000,
        den: 1001,
        warmup: 5,
        first_air: false,
        width: None,
        height: None,
    };
    Run {
        report: analyze(&spec, &obs, &key_tcs),
        events,
        stats,
        // Final: `DumpComplete` is sent after the lane threads have joined.
        key_slow_submits: key_lane.slow_submits.load(Ordering::Relaxed),
    }
}

/// Runs a plane must leave unstalled get this many tries (see [`dump_run_quiet`]).
const HOST_ATTEMPTS: usize = 3;

/// [`dump_run`] for a run whose `quiet` planes must raise no sender stall. Stalls are measured
/// on the wall clock while the dump sink writes every slot to disk, so a loaded host stalls
/// a plane past 250 ms on its own (seen in CI on windows, and on a loaded dev Mac: both planes
/// at once in a clean run). Such a run is re-run, up to [`HOST_ATTEMPTS`] in all; a fault that
/// really stalls a quiet plane does so every time and still fails (ADR 0066 §7). Each re-run
/// is printed.
fn dump_run_quiet(tag: &str, fault: Option<Fault>, freeze_at: Option<u64>, quiet: &[&str]) -> Run {
    dump_run_quiet_with(tag, fault, freeze_at, None, quiet)
}

/// [`dump_run_quiet`] with a one-time writer stall on both planes (see [`dump_run_with`]).
fn dump_run_quiet_with(
    tag: &str,
    fault: Option<Fault>,
    freeze_at: Option<u64>,
    writer_stall: WriterStall,
    quiet: &[&str],
) -> Run {
    let mut attempt = 1;
    loop {
        let run = dump_run_with(tag, fault, freeze_at, writer_stall);
        let s = stalls(&run.events);
        if attempt == HOST_ATTEMPTS || !s.iter().any(|p| quiet.contains(p)) {
            return run;
        }
        eprintln!("{tag}: host stall on {s:?} (attempt {attempt}/{HOST_ATTEMPTS}); re-running");
        attempt += 1;
    }
}

fn stalls(events: &[Event]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::SenderStall { plane, .. } | Event::SenderStuck { plane, .. } => {
                Some(plane.as_str())
            }
            _ => None,
        })
        .collect()
}

fn failures(r: &noplayout_oracle::analyze::Report) -> Vec<&str> {
    let mut f: Vec<&str> = r.failures.iter().map(String::as_str).collect();
    f.sort_unstable();
    f
}

type Case = (
    &'static str,
    Option<Fault>,
    Option<u64>,
    &'static [&'static str],
);

fn fault(kind: Kind) -> Option<Fault> {
    Some(Fault { kind, at: 50 })
}

#[test]
fn clean_dump_passes_the_mode_a_row() {
    let Run {
        report: r,
        events,
        stats,
        ..
    } = dump_run_quiet("clean", None, None, &["fill", "key"]);
    assert!(r.pass, "{r:?}");
    assert_eq!(r.frames, 295);
    // The output's own counters agree with the oracle: no skipped slot, no half-sent pair.
    assert_eq!(
        (stats.slots_skipped, stats.pair_partial),
        (0, 0),
        "{stats:?}"
    );
    assert_eq!(stats.slots, 300, "{stats:?}");
    assert!(stalls(&events).is_empty(), "{events:?}");
}

/// The clean row with both planes' dump writers pausing 600 ms on one file mid-run while the
/// dump queue is full, as a Windows runner's file system does (t_1b194f86: both planes
/// `SenderStall` 254–286 ms on all three attempts). The dump queue is there to absorb a slow
/// disk (ADR 0070 §4), so the clean expectation holds unchanged: the row passes and neither
/// plane reports a stall.
///
/// The pause waits for the queue to fill ([`DumpSink::create_stalling`]): on Windows CI the
/// writer trails the debug-build pacer and the queue is already full, but where it keeps up
/// (macOS here) the queue would first soak up 0.2–0.5 s of a fixed pause, more on a loaded
/// host (a fixed 1.5 s pause passed 2 of 7 runs at load 30), and the repro would depend on
/// the host's speed.
///
/// The fix is the harness's: the `Virtual` clock waits for both dump writers to finish every
/// queued file before the next slot (t_b2316526), as a real-time pacer gives the writer a
/// whole period per slot. The queue then never fills, so the pause starts after
/// [`crate::sink::WRITER_STALL_FILL_WAIT`] and delays the virtual clock, not a `submit`.
///
/// What this row does and does not cover: the dump oracle runs check pixels, timecode and the
/// sender-fault detectors on a logical clock that waits for the writer, so they no longer say
/// anything about DumpSink's throughput or its queue absorbing a slow disk in real time; this
/// row passing is not evidence that the 16-slot queue absorbs a 600 ms pause. That backpressure
/// stays the product's (ADR 0070 §4) and is outside these rows (t_bc254e09 review R3).
#[test]
fn clean_dump_absorbs_a_one_file_writer_stall_on_both_planes() {
    let Run {
        report: r,
        events,
        stats,
        ..
    } = dump_run_quiet_with(
        "wstall",
        None,
        None,
        Some((100, Duration::from_millis(600))),
        &["fill", "key"],
    );
    assert!(r.pass, "{r:?}");
    assert_eq!(r.frames, 295);
    assert_eq!(
        (stats.slots_skipped, stats.pair_partial),
        (0, 0),
        "{stats:?}"
    );
    assert_eq!(stats.slots, 300, "{stats:?}");
    assert!(stalls(&events).is_empty(), "{events:?}");
}

/// Each injection fails the run and trips its detector. Where a permanent one-slot shift in
/// latency is the injection's nature (repeat, skip, backwards), the lag band trips too, as
/// §5.5 lists for repeat. A bumped `tc` shows on both planes, and the receiver, pairing KEY to
/// FILL by timecode, then pairs one FILL with the next slot's KEY (`keyMismatch`).
#[test]
fn every_injected_fault_fails_with_its_detector() {
    let cases: [Case; 8] = [
        ("repeat", fault(Kind::Repeat), None, &["lagBand", "repeats"]),
        ("skip", fault(Kind::Skip), None, &["lagBand", "skips"]),
        (
            "back",
            fault(Kind::Backwards),
            None,
            &["backwards", "lagBand"],
        ),
        ("keyprev", fault(Kind::KeyPrev), None, &["keyMismatch"]),
        ("tear", fault(Kind::Tear), None, &["tears"]),
        (
            "tcbump",
            fault(Kind::TcBump),
            None,
            &["keyMismatch", "keyTimecode", "timecode"],
        ),
        ("freeze", None, Some(100), &["lagBand", "stepErrors"]),
        (
            "block",
            fault(Kind::Block(Plane::Key, 300)),
            None,
            &["keyTimecode", "unpaired"],
        ),
    ];
    for (tag, f, freeze, want) in cases {
        let Run {
            report: r,
            events,
            stats,
            key_slow_submits,
        } = if tag == "block" {
            dump_run_quiet(tag, f, freeze, &["fill"])
        } else {
            dump_run(tag, f, freeze)
        };
        if tag == "block" {
            // First, that the injection landed (t_c2d058d4): KEY lost slots, as the output
            // counted them. A failure here is the harness's, before the oracle is asked.
            assert!(
                stats.pair_partial >= BLOCK_LANDED_MIN,
                "block: injection did not land: KEY lost {} slots (pair_partial), expected at \
                 least {BLOCK_LANDED_MIN}: {stats:?}",
                stats.pair_partial
            );
            // … and on the stall detector's input: the blocked KEY submit was in flight past
            // `SENDER_SLOW_NS` as the KEY lane timed it.
            assert!(
                key_slow_submits >= 1,
                "block: no KEY submit took {} ms: {events:?}",
                pacer::SENDER_SLOW_NS / 1_000_000
            );
        }
        assert!(!r.pass, "{tag} must fail: {r:?}");
        assert_eq!(failures(&r), want, "{tag}: {r:?}");
        if tag == "block" {
            // Injection 8's intended detector (§5.5): the sender progress monitor, on KEY only
            // (ADR 0066 §7). The monitor reports each KEY submit in flight past
            // `SENDER_SLOW_NS`, once. The dump sink writes every slot on the wall clock, so a
            // loaded host can add a slow KEY submit of its own, which the monitor rightly
            // reports too (CI windows, t_96bf439a: KEY 289 ms at the block, then 276 ms some
            // 3 s later). So: at least one stall, every one on KEY, and never more `SenderStall`
            // reports than KEY submits that were slow (one report per slow submit, not two).
            let s = stalls(&events);
            assert!(
                !s.is_empty() && s.iter().all(|p| *p == "key"),
                "stall on KEY only: {events:?}"
            );
            let key_stall_reports = events
                .iter()
                .filter(|e| matches!(e, Event::SenderStall { plane, .. } if plane == "key"))
                .count() as u64;
            assert!(
                key_stall_reports <= key_slow_submits,
                "{key_stall_reports} KEY SenderStall reports for {key_slow_submits} slow KEY \
                 submits: {events:?}"
            );
            // The oracle counted exactly the KEY slots the output lost (§5.5).
            assert_eq!(r.unpaired as u64, stats.pair_partial, "{r:?} {stats:?}");
            // FILL is unaffected: every FILL slot delivered with one-period timecode steps.
            assert_eq!((r.frames, r.timecode_errors, r.skips), (295, 0, 0), "{r:?}");
            assert_eq!(stats.slots_skipped, 0, "{stats:?}");
        }
    }
}
