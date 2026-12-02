//! The eight injected faults of PLAN §5.5 **at an NDI receiver** (M2 task 7): the real pacer,
//! ring and lanes with `NdiSink` on the real runtime, and the receiver-side oracle
//! (`noplayout_oracle::receiver`, a grafton receiver in this process) judging pixels and
//! timecodes. The source is the dump tests' deterministic painter, paced in real time so the
//! SDK and the receiver see the channel's rate (ADR 0094). Without a runtime every test prints
//! `skipped: NDI runtime not found (searched …)` and returns.
//!
//! Arrival gaps are the one receiver check measured on the wall clock: a loaded host can stall
//! the receiver thread past two periods on a clean run, so a stray `arrivalGaps` is printed and
//! set aside, never counted as the fault's detector (and never as a pass). The alpha round
//! trip is asserted by the clean runs (M2 mini, NDI 6.3.2.0: white reads back 254.33 on BGRX
//! and 252.33 on BGRA, so the re-premultiplied ramp misses 1 LSB by up to 1.6 / 2.7 LSB; the
//! threshold is not widened here, STATUS.md) and set aside in the fault cases only.

use super::*;
use crate::fault::{Fault, Kind};
use crate::ndi_sink::NdiState;
use crate::oracle_tests::Virtual;
use crate::sink::Lane;
use noplayout_ndi::{Grafton, skipped_line};
use noplayout_oracle::analyze::{Mode, Spec};
use noplayout_oracle::receiver::{self, Layout, Options, ReceiverReport};
use noplayout_proto::{DriveMode, FillType, NdiConfig, NdiLayout};
use std::time::Instant;

const FRAMES: usize = 295;
const WARMUP: usize = 120;

fn runtime_present() -> bool {
    match Grafton::new().detect_runtime() {
        Ok(_) => true,
        Err(m) => {
            println!("{}", skipped_line(&m));
            false
        }
    }
}

struct Run {
    report: ReceiverReport,
    events: Vec<Event>,
    stats: noplayout_proto::OutputStats,
}

/// One run: the pacer sends the painter's slots through `NdiSink` lanes named `name` until the
/// receiver has judged `FRAMES` frames after its warm-up.
fn ndi_run(tag: &str, layout: NdiLayout, fault: Option<Fault>, freeze_at: Option<u64>) -> Run {
    let ring = format!("npn{tag}{:x}", std::process::id());
    let name = format!("NOPLAYOUT oracle {tag} {}", std::process::id());
    let epoch = clock::mono_ns();
    let virt = Virtual::new(&ring, epoch, fault, freeze_at, true);
    let (tx, rx) = mpsc::channel();
    let p = pacer::start(
        pacer::Config {
            rate: Rate::P5994,
            epoch_mono_ns: epoch,
            u0_100ns: 17_000_000_000_000_000,
            frames: None,
            start_after: None,
            fault,
            clock: virt.clone(),
        },
        Vec::new(),
        tx,
    )
    .unwrap();
    let mut ndi = NdiState::new(
        Arc::new(Grafton::new()),
        Rate::P5994,
        p.lanes.clone(),
        p.fixed.clone(),
        p.stats.clone(),
        fault,
        p.block_k.clone(),
    );
    let mut events = vec![ndi.detect()];
    // The dump row (FillKey + Unshaped) for the two-plane cases, the M2 default for Fill+Alpha.
    events.extend(ndi.configure(Some(NdiConfig {
        name: name.clone(),
        layout,
        fill_type: FillType::Unshaped,
    })));
    let lanes: Vec<(Plane, Arc<Lane>)> = p
        .lanes
        .get()
        .iter()
        .map(|e| (e.plane, e.lane.clone()))
        .collect();
    assert!(!lanes.is_empty(), "{tag}: no NDI lane started: {events:?}");
    virt.set_lanes(lanes);

    let o_layout = match layout {
        NdiLayout::FillAlpha => Layout::FillAlpha,
        NdiLayout::FillKey => Layout::FillKey,
    };
    let mut opts = Options::new(
        Spec {
            mode: Mode::A,
            num: 60000,
            den: 1001,
            warmup: WARMUP,
            first_air: false,
        },
        &name,
        o_layout,
    );
    opts.frames = FRAMES;
    // The senders run the Unshaped row (set above); the oracle judges the declared type.
    opts.fill = receiver::Fill::Unshaped;
    opts.width = crate::oracle_tests::W;
    opts.height = crate::oracle_tests::H;
    opts.find_timeout = Duration::from_secs(20);
    opts.lead_in_timeout = Duration::from_secs(30);
    opts.frame_timeout = Duration::from_secs(5);
    let rx_thread = std::thread::spawn(move || receiver::run(&opts));

    // Send nothing until every sender reports the receiver (M2-D3's 1 Hz poll), so the fault
    // slot is inside what the receiver judges.
    let t0 = Instant::now();
    loop {
        let st = p.stats.snapshot(&p.counters);
        if !st.ndi.is_empty() && st.ndi.iter().all(|s| s.receivers >= 1) {
            break;
        }
        if t0.elapsed() > Duration::from_secs(20) {
            eprintln!(
                "{tag}: senders report no receiver after 20 s ({:?}); sending anyway",
                st.ndi
            );
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    *p.control.activate.lock().unwrap() = Some((ring.clone(), 3, DriveMode::A));

    let deadline = Instant::now() + Duration::from_secs(90);
    let report = loop {
        if rx_thread.is_finished() {
            break rx_thread.join().unwrap();
        }
        events.extend(rx.try_iter());
        assert!(
            Instant::now() < deadline,
            "{tag}: the receiver did not finish"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    p.control.stop.store(true, Ordering::Relaxed);
    let stats = p.stats.snapshot(&p.counters);
    ndi.stop();
    p.lanes.stop_all();
    events.extend(rx.try_iter());
    let _ = noplayout_frames::shm::unlink(&ring);
    let report = match report {
        Ok(r) => r,
        Err(e) => panic!("{tag}: receiver: {e}"),
    };
    println!("{tag}: {report:?}");
    Run {
        report,
        events,
        stats,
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

/// The failures, sorted, with a host-timing `arrivalGaps` set aside (printed).
fn failures(tag: &str, r: &ReceiverReport) -> Vec<String> {
    let mut f: Vec<String> = r.report.failures.clone();
    if let Some(i) = f.iter().position(|x| x == "arrivalGaps") {
        eprintln!(
            "{tag}: arrival gaps on this host (fill {} max {:.1} ms, key {} max {:.1} ms): a host-timing finding, not this case's detector",
            r.receiver.arrival_gaps,
            r.receiver.max_arrival_gap_ms,
            r.receiver.key_arrival_gaps,
            r.receiver.key_max_arrival_gap_ms
        );
        f.remove(i);
    }
    f.sort_unstable();
    f
}

/// [`failures`] for a fault case: the alpha round trip is a property of the codec on this
/// runtime (the clean runs measure and assert it, STATUS.md "alpha round trip"), the same in
/// every run, never an injection's detector; it is printed and set aside here only.
// TODO(M2): this layer judges the round trip absolutely; the differential rule (D-036, ADR
// 0103) needs a `send-ref` reference run, which the end-to-end test and the kit make. See
// STATUS.md "Alpha round trip through SpeedHQ".
fn fault_failures(tag: &str, r: &ReceiverReport) -> Vec<String> {
    let mut f = failures(tag, r);
    if let Some(i) = f.iter().position(|x| x == "alphaRoundTrip") {
        eprintln!(
            "{tag}: alpha round trip {} errors of {} cells, max {:.3} LSB: the codec's offset, measured by the clean runs; not this case's detector",
            r.receiver.alpha_round_trip_errors,
            r.receiver.alpha_round_trip_checked,
            r.receiver.alpha_round_trip_max_err
        );
        f.remove(i);
    }
    f
}

type Case = (
    &'static str,
    Option<Fault>,
    Option<u64>,
    &'static [&'static str],
);

/// Faults fire at slot 200 and the freeze at paint 250: past the receiver's 120-frame warm-up
/// (the dump tests use warm-up 5 and slot 50), inside the judged window.
const FAULT_AT: u64 = 200;
const FREEZE_AT: u64 = 250;

fn fault(kind: Kind) -> Option<Fault> {
    Some(Fault { kind, at: FAULT_AT })
}

#[test]
fn clean_runs_pass_the_mode_a_row_at_the_receiver() {
    if !runtime_present() {
        return;
    }
    let mut bad = Vec::new();
    for (tag, layout) in [
        ("clean-fk", NdiLayout::FillKey),
        ("clean-fa", NdiLayout::FillAlpha),
    ] {
        let Run {
            report: r,
            events,
            stats,
        } = ndi_run(tag, layout, None, None);
        let x = &r.receiver;
        eprintln!(
            "{tag}: failures {:?}; alpha round trip: {} errors of {} cells, max {:.3} LSB, by step {:?}; ramp errors {}",
            r.report.failures,
            x.alpha_round_trip_errors,
            x.alpha_round_trip_checked,
            x.alpha_round_trip_max_err,
            x.alpha_round_trip_by_step,
            r.report.ramp_errors
        );
        let mut check = |ok: bool, what: String| {
            if !ok {
                bad.push(format!("{tag}: {what}"));
            }
        };
        check(
            failures(tag, &r).is_empty(),
            format!("failures {:?}", r.report.failures),
        );
        check(
            r.report.frames == FRAMES,
            format!("{} frames judged", r.report.frames),
        );
        check(
            x.resolution_ok && x.frame_rate_ok && x.fourcc_ok,
            format!("geometry / rate / fourcc: {x:?}"),
        );
        check(
            x.fill_key_tc_mismatch == 0,
            format!("fillKeyTcMismatch {}", x.fill_key_tc_mismatch),
        );
        check(
            x.alpha_round_trip_errors == 0,
            format!(
                "alpha round trip: {} errors, max {:.3} LSB, by step {:?}",
                x.alpha_round_trip_errors, x.alpha_round_trip_max_err, x.alpha_round_trip_by_step
            ),
        );
        check(
            x.alpha_round_trip_checked >= FRAMES as u32 * 15,
            format!(
                "only {} round-trip cells checked",
                x.alpha_round_trip_checked
            ),
        );
        // The output's own counters agree with the oracle (§5.5).
        check(
            (stats.slots_skipped, stats.pair_partial) == (0, 0),
            format!("counters {stats:?}"),
        );
        check(stalls(&events).is_empty(), format!("stalls {events:?}"));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each injection fails the run at the receiver and trips its detector (the same sets as the
/// dump path, `oracle_tests`): injection 8 shows as the KEY plane missing frames (unpaired
/// FILL slots, a KEY timecode step) and `SenderStall` on the KEY sender only.
#[test]
fn every_injected_fault_fails_at_the_receiver() {
    if !runtime_present() {
        return;
    }
    let cases: [Case; 8] = [
        ("repeat", fault(Kind::Repeat), None, &["lagBand", "repeats"]),
        ("skip", fault(Kind::Skip), None, &["lagBand", "skips"]),
        (
            "back",
            fault(Kind::Backwards),
            None,
            &["backwards", "lagBand"],
        ),
        // The receiver also sees the KEY's `(n, tc)` with no FILL twin (`fillKeyTimecode`), a
        // detector the dump path does not have.
        (
            "keyprev",
            fault(Kind::KeyPrev),
            None,
            &["fillKeyTimecode", "keyMismatch"],
        ),
        ("tear", fault(Kind::Tear), None, &["tears"]),
        (
            "tcbump",
            fault(Kind::TcBump),
            None,
            &["keyMismatch", "keyTimecode", "timecode"],
        ),
        ("freeze", None, Some(FREEZE_AT), &["lagBand", "stepErrors"]),
        (
            "block",
            fault(Kind::Block(Plane::Key, 300)),
            None,
            &["keyTimecode", "unpaired"],
        ),
    ];
    let mut bad = Vec::new();
    for (tag, f, freeze, want) in cases {
        let Run {
            report: r,
            events,
            stats,
        } = ndi_run(tag, NdiLayout::FillKey, f, freeze);
        let mut check = |ok: bool, what: String| {
            if !ok {
                bad.push(format!("{tag}: {what}"));
            }
        };
        check(!r.report.pass, "the run passed".into());
        let got = fault_failures(tag, &r);
        if tag == "block" {
            // The 300 ms gap in KEY frames is also an arrival gap at the receiver, by design.
            check(
                r.receiver.key_arrival_gaps >= 1 && r.receiver.key_max_arrival_gap_ms >= 250.0,
                format!(
                    "KEY arrival gaps {} max {:.1} ms",
                    r.receiver.key_arrival_gaps, r.receiver.key_max_arrival_gap_ms
                ),
            );
            check(
                r.report.failures.iter().any(|x| x == "arrivalGaps"),
                format!("no arrivalGaps among {:?}", r.report.failures),
            );
        }
        check(got == want, format!("failures {got:?}, expected {want:?}"));
        if tag == "block" {
            // K5 events name the NDI source (ADR 0082), here `… KEY`; FILL never stalls.
            let st = stalls(&events);
            check(
                st.len() == 1 && st[0].ends_with(" KEY"),
                format!("stalls {st:?}"),
            );
            check(stats.pair_partial > 0, format!("pair_partial 0: {stats:?}"));
            check(
                (r.report.frames, r.report.timecode_errors, r.report.skips) == (FRAMES, 0, 0),
                format!(
                    "FILL affected: frames {}, timecode errors {}, skips {}",
                    r.report.frames, r.report.timecode_errors, r.report.skips
                ),
            );
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
