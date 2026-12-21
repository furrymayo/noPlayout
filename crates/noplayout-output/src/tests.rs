use super::*;
use crate::fault::{Fault, Kind};
use crate::sink::{Converted, Counters, DUMP_ROW, Lane, Snapshot};
use noplayout_frames::{PaintMeta, Writer};
use noplayout_proto::DriveMode;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

#[test]
fn options_from_args_and_env() {
    let args: Vec<String> = ["--channel", "1", "--rate", "50", "--dump-crop", "0,0,8,8"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let env = |k: &str| match k {
        "NOPLAYOUT_DUMP_PAINTS" => Some("d".to_owned()),
        "NOPLAYOUT_DUMP_FRAMES" => Some("12".to_owned()),
        "NOPLAYOUT_DUMP_CROP" => Some("1,2,3,4;5,6,7,8".to_owned()),
        _ => None,
    };
    let o = parse_options(&args, env).unwrap();
    assert_eq!(o.channel, "1");
    assert_eq!(o.rate, Rate { num: 50, den: 1 });
    assert_eq!(o.dump, Some(PathBuf::from("d")));
    assert_eq!(o.frames, Some(12));
    assert_eq!(o.crop, vec![[1, 2, 3, 4], [5, 6, 7, 8], [0, 0, 8, 8]]);
    assert_eq!(parse_rate("60000/1001").unwrap(), Rate::P5994);
    assert!(parse_rate("0/1").is_err());
    assert!(parse_options(&[], |_| None).is_err());
    let args: Vec<String> = ["--channel", "1", "--phase-ns", "1000", "--generation", "2"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let o = parse_options(&args, |_| None).unwrap();
    assert_eq!((o.phase_ns, o.generation), (Some(1000), 2));
}

/// ADR 0111: the output resolves `NOPLAYOUT_RATE` / `NOPLAYOUT_SIZE` through the engine's
/// parser: rate junk is ignored (warned), a supported size is accepted and an unsupported size is
/// refused, as the engine refuses to start on it.
#[test]
fn options_take_the_format_env_through_the_shared_parser() {
    let args: Vec<String> = ["--channel", "1"].iter().map(|s| s.to_string()).collect();
    let env = |rate: Option<&'static str>, size: Option<&'static str>| {
        move |k: &str| match k {
            "NOPLAYOUT_RATE" => rate.map(str::to_owned),
            "NOPLAYOUT_SIZE" => size.map(str::to_owned),
            _ => None,
        }
    };
    let o = parse_options(&args, env(Some("50"), Some("3840x2160"))).unwrap();
    assert_eq!(o.rate, Rate { num: 50, den: 1 });
    let o = parse_options(&args, env(Some("junk"), None)).unwrap();
    assert_eq!(o.rate, Rate::P5994);
    let err = parse_options(&args, env(None, Some("1280x720"))).unwrap_err();
    assert!(err.contains("NOPLAYOUT_SIZE"), "{err}");
    // `--rate` still wins over the environment.
    let args: Vec<String> = ["--channel", "1", "--rate", "25"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let o = parse_options(&args, env(Some("50"), None)).unwrap();
    assert_eq!(o.rate, Rate { num: 25, den: 1 });
}

#[test]
fn a_respawn_epoch_keeps_the_old_slot_phase() {
    let r = Rate::P5994;
    let t = |k: u128| (k * 1001 * 1_000_000_000 / 60000) as u64;
    assert_eq!(aligned(5_000, 4_000, r), 5_000);
    assert_eq!(aligned(5_000, 5_000, r), 5_000);
    assert_eq!(aligned(5_000, 5_001, r), 5_000 + t(1));
    assert_eq!(aligned(5_000, 5_000 + t(1000), r), 5_000 + t(1000));
    assert_eq!(aligned(5_000, 5_000 + t(1000) + 1, r), 5_000 + t(1001));
    assert_eq!(
        aligned(0, 50_000_000_000, Rate { num: 50, den: 1 }),
        50_000_000_000
    );
}

#[test]
fn convert_unpremultiplies_and_extracts_key() {
    // BGRA premultiplied: opaque red, half-transparent white, fully transparent.
    let src = [0, 0, 255, 255, 128, 128, 128, 128, 9, 9, 9, 0];
    let c = sink::convert(&src, 3, 1, 12);
    assert_eq!(c.key, Some(vec![255, 128, 0]));
    assert_eq!(&c.fill[0..4], &[0, 0, 255, 255]);
    assert_eq!(&c.fill[4..8], &[255, 255, 255, 255]);
    assert_eq!(&c.fill[8..12], &[0, 0, 0, 255]);
}

fn unique(tag: &str) -> String {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos();
    format!("npo{tag}{:x}", n ^ std::process::id())
}

type Row = (u64, i64, u64, bool, u8, u8);

#[derive(Clone, Default)]
struct Record(Arc<Mutex<Vec<Row>>>);

impl FrameSink for Record {
    fn submit(&mut self, plane: Plane, s: &Snapshot) -> std::io::Result<()> {
        if plane == Plane::Key {
            let fill = s.plane(DUMP_ROW, Plane::Fill)[0];
            let key = s.plane(DUMP_ROW, Plane::Key)[1];
            self.0
                .lock()
                .unwrap()
                .push((s.k, s.tc_100ns, s.paint_seq, s.held, fill, key));
        }
        Ok(())
    }
}

/// A writer that publishes a paint every millisecond, named by a per-paint value v, so
/// FILL and KEY both identify the paint.
fn painter(name: &str, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    let mut w = Writer::create(name, 7, 8, 8).unwrap();
    std::thread::spawn(move || {
        let mut n: u64 = 0;
        while !stop.load(Ordering::Relaxed) {
            n += 1;
            if let Some(mut s) = w.begin() {
                let v = 50 + (n % 200) as u8;
                for px in s.pixels()[..8 * 8 * 4].chunks_mut(4) {
                    px.copy_from_slice(&[0, 0, 0, v]);
                }
                // Pixel 0 opaque with blue = v (FILL names the paint); the rest alpha = v
                // (KEY names it).
                s.pixels()[..4].copy_from_slice(&[v, 0, 0, 255]);
                s.publish(clock::mono_ns(), 8, 8, 32);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    })
}

fn run_pacer(fault: Option<Fault>, frames: u64) -> (Vec<Row>, Vec<Event>) {
    let name = unique("p");
    let stop = Arc::new(AtomicBool::new(false));
    let paint = painter(&name, stop.clone());
    let rec = Record::default();
    let (tx, rx) = mpsc::channel();
    let p = pacer::start(
        pacer::Config {
            rate: Rate::P50,
            epoch_mono_ns: clock::mono_ns(),
            u0_100ns: 1_000,
            frames: Some(frames),
            start_after: None,
            fault,
            clock: Arc::new(pacer::RealClock),
        },
        vec![
            (Plane::Fill, Box::new(NullSink) as Box<dyn FrameSink>),
            (Plane::Key, Box::new(rec.clone())),
        ],
        tx,
    )
    .unwrap();
    *p.control.activate.lock().unwrap() = Some((name.clone(), 7, DriveMode::B));
    let mut events = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::DumpComplete { frames: f }) => {
                assert_eq!(f, frames);
                break;
            }
            Ok(e) => events.push(e),
            Err(_) => assert!(std::time::Instant::now() < deadline, "pacer did not finish"),
        }
    }
    p.control.stop.store(true, Ordering::Relaxed);
    stop.store(true, Ordering::Relaxed);
    paint.join().unwrap();
    let _ = noplayout_frames::shm::unlink(&name);
    let v = rec.0.lock().unwrap().clone();
    (v, events)
}

/// The lockstep test clock for the fault-injection checks (t_c2d058d4): virtual time; before
/// each slot every lane has finished the previous one, then the paints due by then are
/// published, one distinct paint per slot at `T_k − P/2` (named like [`painter`]'s). Nothing
/// depends on the host's scheduling: no slot is held, skipped or displaced unless the test asks.
/// Time stands still until [`Lockstep::arm`], so sent slot `s` ≥ 1 airs paint `s` through the
/// one-slot fault delay line. Paints in `skip` are never published (that slot holds).
struct Lockstep {
    now: Mutex<u64>,
    epoch: u64,
    writer: Mutex<(Writer, u64)>,
    skip: Vec<u64>,
    lanes: std::sync::OnceLock<Vec<(Plane, Arc<Lane>)>>,
    armed: AtomicBool,
}

const LOCKSTEP_RATE: Rate = Rate::P50;

impl Lockstep {
    fn arm(&self, lanes: Vec<(Plane, Arc<Lane>)>) {
        let _ = self.lanes.set(lanes);
        self.armed.store(true, Ordering::Release);
    }
}

impl pacer::Clock for Lockstep {
    fn now(&self) -> u64 {
        *self.now.lock().unwrap()
    }
    fn wait_until(&self, t: u64) -> u64 {
        // Bounded only against a hung test: a slow host just takes longer.
        let until = std::time::Instant::now() + Duration::from_secs(20);
        let idle = || {
            self.armed.load(Ordering::Acquire)
                && self
                    .lanes
                    .get()
                    .is_some_and(|l| l.iter().all(|(_, l)| l.is_idle()))
        };
        while std::time::Instant::now() < until && !idle() {
            std::thread::sleep(Duration::from_micros(200));
        }
        let lead = LOCKSTEP_RATE.period_ns() / 2;
        let mut g = self.writer.lock().unwrap();
        let (w, next) = &mut *g;
        while clock::t_k(self.epoch, *next, LOCKSTEP_RATE) - lead <= t {
            let n = *next;
            *next += 1;
            if self.skip.contains(&n) {
                continue;
            }
            let at = clock::t_k(self.epoch, n, LOCKSTEP_RATE) - lead;
            if let Some(mut s) = w.begin() {
                let v = 50 + (n % 200) as u8;
                for px in s.pixels()[..8 * 8 * 4].chunks_mut(4) {
                    px.copy_from_slice(&[0, 0, 0, v]);
                }
                s.pixels()[..4].copy_from_slice(&[v, 0, 0, 255]);
                s.publish(at, 8, 8, 32);
            }
        }
        *self.now.lock().unwrap() = t;
        0
    }
}

/// [`run_pacer`] on the [`Lockstep`] clock, mode A.
fn run_lockstep(fault: Option<Fault>, frames: u64, skip: &[u64]) -> (Vec<Row>, Vec<Event>) {
    let name = unique("l");
    let epoch = 1_000_000_000_000u64;
    let clk = Arc::new(Lockstep {
        now: Mutex::new(epoch),
        epoch,
        writer: Mutex::new((Writer::create(&name, 7, 8, 8).unwrap(), 1)),
        skip: skip.to_vec(),
        lanes: std::sync::OnceLock::new(),
        armed: AtomicBool::new(false),
    });
    let rec = Record::default();
    let (tx, rx) = mpsc::channel();
    let p = pacer::start(
        pacer::Config {
            rate: LOCKSTEP_RATE,
            epoch_mono_ns: epoch,
            u0_100ns: 1_000,
            frames: Some(frames),
            start_after: None,
            fault,
            clock: clk.clone(),
        },
        vec![
            (Plane::Fill, Box::new(NullSink) as Box<dyn FrameSink>),
            (Plane::Key, Box::new(rec.clone())),
        ],
        tx,
    )
    .unwrap();
    *p.control.activate.lock().unwrap() = Some((name.clone(), 7, DriveMode::A));
    clk.arm(pacer::lane_pairs(&p));
    let mut events = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::DumpComplete { frames: f }) => {
                assert_eq!(f, frames);
                break;
            }
            Ok(e) => events.push(e),
            Err(_) => assert!(std::time::Instant::now() < deadline, "pacer did not finish"),
        }
    }
    p.control.stop.store(true, Ordering::Relaxed);
    let _ = noplayout_frames::shm::unlink(&name);
    let v = rec.0.lock().unwrap().clone();
    (v, events)
}

#[test]
fn pacer_sends_newest_paint_each_slot_with_tc_from_k() {
    let (v, _) = run_pacer(None, 40);
    assert_eq!(v.len(), 40);
    let period_100ns = 200_000; // 50 fps
    for w in v.windows(2) {
        let ((k0, tc0, s0, ..), (k1, tc1, s1, ..)) = (w[0], w[1]);
        assert!(k1 > k0);
        assert_eq!(tc1 - tc0, (k1 - k0) as i64 * period_100ns);
        assert!(s1 >= s0, "paint went backwards: {s0} -> {s1}");
    }
    for &(_, _, _, _, fill, key) in &v {
        assert_eq!(fill, key, "FILL and KEY come from the same paint");
    }
    // A paint every ms against a 20 ms slot: (almost) every slot carries a newer paint.
    let fresh = v.iter().filter(|r| !r.3).count();
    assert!(fresh >= 35, "only {fresh} of 40 slots were fresh");
}

#[test]
fn fault_repeat_and_key_prev_and_tc_bump() {
    // On the lockstep clock (t_c2d058d4): every slot carries its own paint, so the faulty
    // slot's neighbours differ whatever the host's scheduling, and each check below states
    // that precondition first. Rows: sent slot s airs paint s (the one-slot delay line; rows
    // 0 and 1 both air paint 1).
    let (v, _) = run_lockstep(
        Some(Fault {
            kind: Kind::Repeat,
            at: 10,
        }),
        20,
        &[],
    );
    assert_eq!(v.len(), 20);
    assert_ne!(v[9].2, v[8].2, "precondition: slot 9 airs a new paint");
    assert!(v.iter().all(|r| !r.3), "precondition: no slot held: {v:?}");
    let repeats: Vec<usize> = (2..v.len()).filter(|&i| v[i].2 == v[i - 1].2).collect();
    assert_eq!(repeats, vec![10], "exactly the injected repeat: {v:?}");

    let (v, _) = run_lockstep(
        Some(Fault {
            kind: Kind::KeyPrev,
            at: 10,
        }),
        20,
        &[],
    );
    assert_eq!(v.len(), 20);
    assert_ne!(
        v[9].4, v[10].4,
        "precondition: the previous slot's paint differs: {v:?}"
    );
    let mixed: Vec<usize> = (0..v.len()).filter(|&i| v[i].4 != v[i].5).collect();
    assert_eq!(
        mixed,
        vec![10],
        "exactly one slot pairs FILL with another paint's KEY: {v:?}"
    );
    assert_eq!(v[10].5, v[9].4, "KEY is the previous slot's paint");

    let (v, _) = run_lockstep(
        Some(Fault {
            kind: Kind::TcBump,
            at: 10,
        }),
        20,
        &[],
    );
    assert_eq!(v.len(), 20);
    assert!(
        v.windows(2).all(|w| w[1].0 == w[0].0 + 1),
        "precondition: consecutive slots: {v:?}"
    );
    let bumped: Vec<(usize, i64)> = v
        .iter()
        .enumerate()
        .map(|(i, r)| (i, r.1 - (1_000 + r.0 as i64 * 200_000)))
        .filter(|(_, d)| *d != 0)
        .collect();
    assert_eq!(
        bumped,
        vec![(10, 200_000)],
        "exactly the fault slot's tc is a period ahead"
    );
}

/// Injection 4 with nothing to splice says so on stderr instead of airing a silent clean frame
/// (t_c2d058d4). The line is written straight to stderr, so the run happens in a child copy of
/// this test binary and the parent reads the child's stderr.
#[test]
fn key_prev_with_no_distinct_older_paint_says_fault_not_applied() {
    if std::env::var_os("NOPLAYOUT_TEST_NOT_APPLIED_CHILD").is_some() {
        // Sent slots 0 and 1 both air paint 1 (time stands still until the clock is armed):
        // at slot 1 the delay line holds no older paint that differs.
        let (v, _) = run_lockstep(
            Some(Fault {
                kind: Kind::KeyPrev,
                at: 1,
            }),
            6,
            &[],
        );
        assert_eq!(
            v[0].4, v[1].4,
            "precondition: slots 0 and 1 air one paint: {v:?}"
        );
        assert!(v.iter().all(|r| r.4 == r.5), "nothing was spliced: {v:?}");
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::key_prev_with_no_distinct_older_paint_says_fault_not_applied",
            "--nocapture",
            "--test-threads",
            "1",
        ])
        .env("NOPLAYOUT_TEST_NOT_APPLIED_CHILD", "1")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "child failed:\n{stdout}\n{err}");
    assert!(
        stdout.contains("running 1 test"),
        "the child ran the case:\n{stdout}"
    );
    let lines: Vec<&str> = err
        .lines()
        .filter(|l| l.contains("fault not applied"))
        .collect();
    assert_eq!(lines.len(), 1, "one loud line:\n{err}");
    assert!(
        lines[0].contains("KeyPrev fault not applied at slot"),
        "{}",
        lines[0]
    );
}

/// Injection 4 on a held slot (t_c2d058d4 root cause 2): the slot before the fault held its
/// paint, so the delay line carries that paint twice. KEY must come from the newest *distinct*
/// older paint; a splice of the held paint with itself would air a clean frame.
#[test]
fn key_prev_after_a_held_slot_takes_the_previous_distinct_paint() {
    // Paint 10 is never published: sent slot 9 holds paint 9, and slot 10 airs paint 9 again.
    let (v, _) = run_lockstep(
        Some(Fault {
            kind: Kind::KeyPrev,
            at: 10,
        }),
        20,
        &[10],
    );
    assert_eq!(v.len(), 20);
    assert!(v[9].3, "precondition: slot 9 is a hold: {v:?}");
    assert_eq!(
        v[10].4, v[9].4,
        "precondition: slots 9 and 10 air the same paint: {v:?}"
    );
    assert_ne!(
        v[9].4, v[8].4,
        "precondition: slot 8's paint differs: {v:?}"
    );
    let mixed: Vec<usize> = (0..v.len()).filter(|&i| v[i].4 != v[i].5).collect();
    assert_eq!(mixed, vec![10], "the injection landed: {v:?}");
    assert_eq!(v[10].5, v[8].4, "KEY is the newest distinct older paint");
}

#[test]
fn blocked_sender_is_slow_not_the_clock() {
    let (v, events) = run_pacer(
        Some(Fault {
            kind: Kind::Block(Plane::Key, 600),
            at: 5,
        }),
        40,
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::SenderStall { plane, .. } if plane == "key")),
        "SenderStall raised: {events:?}"
    );
    // The pacer kept its clock while the plane was blocked: no other plane's event, and the
    // blocked plane carried on afterwards. (How many slots it missed depends on the host's
    // scheduling, so the newest-wins accounting is checked deterministically below.)
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::SenderStall { plane, .. } if plane == "fill"))
    );
    assert!(v.last().unwrap().0 - v[0].0 >= 39);
}

/// C1 (ADR 0070 §4): a file system that takes 300 ms per file (Windows CI's real-time scan
/// on file create/close) must not hold the sender in `submit`, which the 250 ms stall
/// detector reads as a stalled NDI sender. The files still all land, in order.
#[test]
fn a_slow_dump_file_system_does_not_stall_the_sender() {
    let dir = std::env::temp_dir().join(format!("np-dump-slow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    struct Rm(std::path::PathBuf);
    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _rm = Rm(dir.clone());
    let counters = Arc::new(Counters::default());
    let px = pacer::single_row(Converted {
        fill: vec![7; 4],
        key: Some(vec![9]),
    });
    let mut sink =
        crate::sink::DumpSink::create_with(&dir, Plane::Fill, vec![], Duration::from_millis(300))
            .unwrap();
    let mut longest = Duration::ZERO;
    for k in 0..4 {
        let meta = PaintMeta {
            inc: 1,
            paint_seq: k + 1,
            painted_at_ns: 0,
            width: 1,
            height: 1,
            stride: 4,
        };
        let s = Snapshot::new(k, 0, meta, false, px.clone(), 1, counters.clone());
        let t = std::time::Instant::now();
        sink.submit(Plane::Fill, &s).unwrap();
        longest = longest.max(t.elapsed());
    }
    assert!(
        longest < Duration::from_millis(100),
        "submit waited on the file system: {longest:?}"
    );
    sink.finish().unwrap();
    for k in 0..4u64 {
        let raw = std::fs::read(dir.join(format!("fill/{k:08}.raw"))).unwrap();
        assert_eq!(raw, vec![7; 4]);
    }
    let index = std::fs::read_to_string(dir.join("fill.jsonl")).unwrap();
    let ks: Vec<u64> = index
        .lines()
        .map(|l| {
            let rest = l.strip_prefix("{\"k\":").unwrap();
            rest[..rest.find(',').unwrap()].parse().unwrap()
        })
        .collect();
    assert_eq!(ks, vec![0, 1, 2, 3]);
}

#[test]
fn newest_wins_and_partial_pairs_are_counted() {
    let counters = Arc::new(Counters::default());
    let lane = Lane::default();
    let meta = PaintMeta {
        inc: 1,
        paint_seq: 1,
        painted_at_ns: 0,
        width: 1,
        height: 1,
        stride: 4,
    };
    let px = pacer::single_row(Converted {
        fill: vec![0; 4],
        key: Some(vec![0]),
    });
    for k in 0..3 {
        let s = Arc::new(Snapshot::new(
            k,
            0,
            meta,
            false,
            px.clone(),
            2,
            counters.clone(),
        ));
        lane.offer(s, &counters);
    }
    // Two displaced from this plane only (the other plane "sent" them): two partial pairs.
    assert_eq!(counters.submit_blocked.load(Ordering::Relaxed), 2);
    assert_eq!(counters.pair_partial.load(Ordering::Relaxed), 2);
    assert_eq!(lane.displaced.load(Ordering::Relaxed), 2);
}

/// A send call that holds the lane's thread while later slots arrive is a blocked send: the
/// lane counts what it displaced during that one `submit` (the line it logs carries the
/// duration, lane, slot and that count) and carries on with the newest slot afterwards.
#[test]
fn a_blocked_send_is_counted_against_the_submit_that_held_the_lane() {
    struct Slow {
        first: Arc<AtomicBool>,
        sent: Arc<Mutex<Vec<u64>>>,
    }
    impl FrameSink for Slow {
        fn submit(&mut self, _plane: Plane, s: &Snapshot) -> std::io::Result<()> {
            if self.first.swap(false, Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(120));
            }
            self.sent.lock().unwrap().push(s.k);
            Ok(())
        }
    }
    let counters = Arc::new(Counters::default());
    let lane = Arc::new(Lane::new("ndi-fill-test"));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let first = Arc::new(AtomicBool::new(true));
    let h = lane
        .spawn(
            Plane::Fill,
            Box::new(Slow {
                first: first.clone(),
                sent: sent.clone(),
            }),
            None,
        )
        .unwrap();
    let meta = PaintMeta {
        inc: 1,
        paint_seq: 1,
        painted_at_ns: 0,
        width: 1,
        height: 1,
        stride: 4,
    };
    let px = pacer::single_row(Converted {
        fill: vec![0; 4],
        key: Some(vec![0]),
    });
    let snap = |k| {
        Arc::new(Snapshot::new(
            k,
            0,
            meta,
            false,
            px.clone(),
            1,
            counters.clone(),
        ))
    };
    lane.offer(snap(0), &counters);
    // Wait until the sender is inside the slow submit, then offer three more slots: the first
    // two are displaced by the next, the third waits.
    while first.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(1));
    }
    std::thread::sleep(Duration::from_millis(5));
    for k in 1..=3 {
        lane.offer(snap(k), &counters);
    }
    let t = std::time::Instant::now();
    while sent.lock().unwrap().len() < 2 && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(2));
    }
    lane.stop();
    h.join().unwrap().unwrap();
    assert_eq!(*sent.lock().unwrap(), vec![0, 3]);
    assert_eq!(lane.displaced.load(Ordering::Relaxed), 2);
    assert_eq!(counters.submit_blocked.load(Ordering::Relaxed), 2);
    assert_eq!(lane.displaced_in_submit.load(Ordering::Relaxed), 2);
    assert_eq!(lane.displaced_waiting.load(Ordering::Relaxed), 0);
    assert_eq!(
        crate::sink::blocked_send_line("ndi-fill-test", Plane::Fill, 0, 123_400_000, 2),
        "noplayout-output: blocked send: lane ndi-fill-test plane fill slot 0 took 123.4 ms, 2 frames displaced"
    );
}

/// Slots displaced while the lane's thread is NOT in `submit` (it has not run since its last
/// one: a late wake) are counted apart from a blocked send, so a run's counters say whether the
/// SDK held the sender or the sender did not get the CPU (S1b run 4, 1080p59.94 B: 3 displaced,
/// no blocked-send line). Here the thread does not exist yet when three slots arrive.
#[test]
fn slots_displaced_before_the_lane_takes_are_a_late_wake_not_a_blocked_send() {
    struct Fast(Arc<Mutex<Vec<u64>>>);
    impl FrameSink for Fast {
        fn submit(&mut self, _plane: Plane, s: &Snapshot) -> std::io::Result<()> {
            self.0.lock().unwrap().push(s.k);
            Ok(())
        }
    }
    let counters = Arc::new(Counters::default());
    let lane = Arc::new(Lane::new("ndi-fill-test"));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let meta = PaintMeta {
        inc: 1,
        paint_seq: 1,
        painted_at_ns: 0,
        width: 1,
        height: 1,
        stride: 4,
    };
    let px = pacer::single_row(Converted {
        fill: vec![0; 4],
        key: Some(vec![0]),
    });
    for k in 0..3 {
        lane.offer(
            Arc::new(Snapshot::new(
                k,
                0,
                meta,
                false,
                px.clone(),
                1,
                counters.clone(),
            )),
            &counters,
        );
    }
    let h = lane
        .spawn(Plane::Fill, Box::new(Fast(sent.clone())), None)
        .unwrap();
    let t = std::time::Instant::now();
    while sent.lock().unwrap().is_empty() && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(2));
    }
    lane.stop();
    h.join().unwrap().unwrap();
    assert_eq!(*sent.lock().unwrap(), vec![2]);
    assert_eq!(lane.displaced.load(Ordering::Relaxed), 2);
    assert_eq!(counters.submit_blocked.load(Ordering::Relaxed), 2);
    assert_eq!(lane.displaced_waiting.load(Ordering::Relaxed), 2);
    assert_eq!(lane.displaced_in_submit.load(Ordering::Relaxed), 0);
    assert_eq!(
        crate::sink::late_wake_line("ndi-fill-test", Plane::Fill, 2, 51_200_000, 2),
        "noplayout-output: late lane wake: lane ndi-fill-test plane fill slot 2 waited 51.2 ms, 2 frames displaced before take"
    );
}

/// The test clocks pace on [`Lane::is_idle`]: it must not read idle between the thread's
/// `take` and its `submit` (the dequeued snapshot is in neither the queue nor `submit` yet),
/// or a virtual clock could advance before that slot's job exists (t_bc254e09 review R1).
#[test]
fn a_lane_is_not_idle_between_take_and_submit() {
    struct Fast(Arc<Mutex<Vec<u64>>>);
    impl FrameSink for Fast {
        fn submit(&mut self, _plane: Plane, s: &Snapshot) -> std::io::Result<()> {
            self.0.lock().unwrap().push(s.k);
            Ok(())
        }
    }
    let counters = Arc::new(Counters::default());
    let meta = PaintMeta {
        inc: 1,
        paint_seq: 1,
        painted_at_ns: 0,
        width: 1,
        height: 1,
        stride: 4,
    };
    let px = pacer::single_row(Converted {
        fill: vec![0; 4],
        key: Some(vec![0]),
    });
    let snap = |k| {
        Arc::new(Snapshot::new(
            k,
            0,
            meta,
            false,
            px.clone(),
            1,
            counters.clone(),
        ))
    };
    // The gap itself: taken by hand, as the sender thread does, and not yet submitted.
    let lane = Lane::new("ndi-fill-test");
    assert!(lane.is_idle());
    lane.offer(snap(0), &counters);
    assert!(!lane.is_idle(), "queued");
    assert!(matches!(
        lane.take(Duration::ZERO),
        crate::sink::Take::Snap(_)
    ));
    assert!(!lane.is_idle(), "taken, submit not yet returned");
    // The sender thread clears it once `submit` has returned.
    let lane = Arc::new(Lane::new("ndi-fill-test"));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let h = lane
        .spawn(Plane::Fill, Box::new(Fast(sent.clone())), None)
        .unwrap();
    lane.offer(snap(1), &counters);
    let t = std::time::Instant::now();
    while !lane.is_idle() && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(lane.is_idle(), "submit returned");
    assert_eq!(*sent.lock().unwrap(), vec![1]);
    lane.stop();
    h.join().unwrap().unwrap();
}

const MS: u64 = 1_000_000;

/// The renderer re-probes every 100 ms while paints are stopped (E-057). The stall is due 250 ms
/// after the first unanswered probe; timed from the latest probe it never was (S7a's K2g run).
#[test]
fn paint_stall_is_timed_from_the_oldest_unanswered_probe() {
    let mut j = pacer::ProbeJudge::new(0);
    // Not armed before the first paint: a probe waiting on page load is no stall.
    assert_eq!(j.check(5000 * MS, (1, 0)), None);
    j.paint(900 * MS, (0, 0));
    let mut reported = Vec::new();
    // Probes at 1000, 1100, 1200, … ms; the output checks every 16 ms; no paint at all.
    for t in (1000..1600).step_by(16) {
        let seq = (t - 1000) / 100 + 1;
        let latest = (seq, (1000 + (seq - 1) * 100) * MS);
        if let Some(s) = j.check(t * MS, latest) {
            reported.push((t, s));
        }
    }
    // Due 250 ms after the first probe (1000 ms): the first check at or after 1250 is 1256, when
    // the latest probe is seq 3. A continuing stall is reported again 250 ms after that report:
    // the first check at or after 1506 is 1512 (seq 6).
    assert_eq!(reported, vec![(1256, 3), (1512, 6)]);
}

#[test]
fn an_answered_probe_is_never_a_stall_and_a_static_scene_stays_quiet() {
    let mut j = pacer::ProbeJudge::new(0);
    // Each probe answered by a paint 5 ms later (a static scene's invalidate), for 10 s.
    for i in 0..100u64 {
        let req = (1000 + i * 100) * MS;
        assert_eq!(j.check(req + MS, (i + 1, req)), None);
        j.paint(req + 5 * MS, (i + 1, req));
        assert_eq!(j.check(req + 300 * MS, (i + 1, req)), None);
    }
    // A paint older than the probe does not answer it.
    let mut j = pacer::ProbeJudge::new(0);
    j.paint(500 * MS, (0, 0));
    j.check(1000 * MS, (1, 1000 * MS));
    j.paint(999 * MS, (1, 1000 * MS));
    assert_eq!(j.check(1250 * MS, (1, 1000 * MS)), Some(1));
    // Probes from before the activation count as answered.
    let mut j = pacer::ProbeJudge::new(7);
    assert_eq!(j.check(5000 * MS, (7, 0)), None);
}

/// A slow host: each probe's paint is painted 60 ms after the probe but reaches the output
/// 120 ms after it, after the next re-probe. Paints flow, so no stall (CI, macos-arm64).
#[test]
fn a_paint_landing_after_the_next_reprobe_still_answers_the_older_probes() {
    let mut j = pacer::ProbeJudge::new(0);
    j.paint(900 * MS, (0, 0));
    let probe_at = |seq: u64| (1000 + (seq - 1) * 100) * MS;
    for t in (1000..4000u64).step_by(4) {
        let seq = (t - 1000) / 100 + 1;
        let latest = (seq, probe_at(seq));
        // The paint for probe seq-1 arrives at its probe + 120 ms (this probe + 20 ms).
        if seq >= 2 && t == (1000 + (seq - 1) * 100) + 20 {
            j.paint(probe_at(seq - 1) + 60 * MS, latest);
        }
        assert_eq!(j.check(t * MS, latest), None, "false stall at {t} ms");
    }
    // Then the paints stop: due 250 ms after the first probe left unanswered.
    let mut fired = None;
    for t in (4000..4600u64).step_by(4) {
        let seq = (t - 1000) / 100 + 1;
        if let Some(s) = j.check(t * MS, (seq, probe_at(seq))) {
            fired = Some((t, s));
            break;
        }
    }
    let (t, _) = fired.expect("a real stall must still fire");
    assert!((4150..=4300).contains(&t), "fired at {t} ms");
}
