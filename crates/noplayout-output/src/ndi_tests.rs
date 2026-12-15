//! The NDI side of the output process on the fake sender (M2-D2…D4) and the monitor tap on a
//! local listener (M2-D6). Nothing here claims NDI works; the real runtime is exercised by
//! `noplayout-ndi`'s loopback test and part C's receiver-side oracle.

use super::*;
use crate::ndi_sink::NdiState;
use crate::sink::{Converted, Counters, Snapshot};
use noplayout_frames::{PaintMeta, Writer};
use noplayout_ndi::fake::FakeApi;
use noplayout_ndi::parse_metadata;
use noplayout_proto::{
    DriveMode, FillType, MonitorConfig, MonitorDown, MonitorUp, NdiConfig, NdiLayout, NdiRuntime,
    OutputConfig, SenderKind, SenderState,
};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::time::Instant;

fn unique(tag: &str) -> String {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos();
    // Tests start within the clock's resolution of each other: a counter keeps names apart.
    let c = N.fetch_add(1, Ordering::Relaxed);
    format!("npn{tag}{:x}{c:x}", n ^ std::process::id())
}

/// A writer that publishes an 8×8 paint every millisecond; pixel `(x, y)` has alpha `v` and
/// blue `v/2` (premultiplied), `v` naming the paint.
fn painter(name: &str, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    let mut w = Writer::create(name, 7, 8, 8).unwrap();
    std::thread::spawn(move || {
        let mut n: u64 = 0;
        while !stop.load(Ordering::Relaxed) {
            n += 1;
            if let Some(mut s) = w.begin() {
                let v = 50 + (n % 200) as u8;
                for px in s.pixels()[..8 * 8 * 4].as_chunks_mut::<4>().0 {
                    px.copy_from_slice(&[v / 2, 0, 0, v]);
                }
                s.publish(clock::mono_ns(), 8, 8, 32);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    })
}

struct Rig {
    pacer: pacer::Pacer,
    ndi: NdiState,
    api: FakeApi,
    events: Receiver<Event>,
    ring: String,
    stop: Arc<AtomicBool>,
    paint: Option<std::thread::JoinHandle<()>>,
}

impl Rig {
    fn start(api: FakeApi, fault: Option<crate::fault::Fault>) -> Self {
        Self::start_with(api, fault, true)
    }

    /// `fixed`: with M1's two counting lanes (as the product runs without a dump), or with
    /// none (NDI lanes only).
    fn start_with(api: FakeApi, fault: Option<crate::fault::Fault>, fixed: bool) -> Self {
        let ring = unique("r");
        let stop = Arc::new(AtomicBool::new(false));
        let paint = painter(&ring, stop.clone());
        let (tx, rx) = mpsc::channel();
        let pacer = pacer::start(
            pacer::Config {
                rate: Rate::P50,
                epoch_mono_ns: clock::mono_ns(),
                u0_100ns: 1_000,
                frames: None,
                start_after: None,
                fault,
                clock: Arc::new(pacer::RealClock),
            },
            if fixed {
                vec![
                    (Plane::Fill, Box::new(NullSink) as Box<dyn FrameSink>),
                    (Plane::Key, Box::new(NullSink)),
                ]
            } else {
                Vec::new()
            },
            tx,
        )
        .unwrap();
        let ndi = NdiState::new(
            Arc::new(api.clone()),
            Rate::P50,
            pacer.lanes.clone(),
            pacer.fixed.clone(),
            pacer.stats.clone(),
            fault,
            pacer.block_k.clone(),
        );
        *pacer.control.activate.lock().unwrap() = Some((ring.clone(), 7, DriveMode::B));
        Rig {
            pacer,
            ndi,
            api,
            events: rx,
            ring,
            stop,
            paint: Some(paint),
        }
    }

    fn drain(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    fn stats(&self) -> noplayout_proto::OutputStats {
        self.pacer.stats.snapshot(&self.pacer.counters)
    }

    /// Wait until `pred` holds on the fake's frame log, or fail after `within`.
    fn wait_for(&self, within: Duration, what: &str, pred: impl Fn(&FakeApi) -> bool) {
        wait_until(within, what, || pred(&self.api));
    }
}

/// Poll `pred` every 5 ms until it holds, or fail after `within`. Every real-clock expectation
/// in this file waits this way rather than sleeping a fixed time and reading once: a loaded host
/// (a fully parallel `cargo test --workspace`) only takes longer to show the same condition,
/// while a real failure still fails at the deadline. Frame-log waits use 20 s: a headless
/// macOS shell paces 10–15 slots/s (the rest skipped), so 40 frames take 3–4 s there before
/// any load (AGENTS.md: a sub-80 ms miss in such a shell is not a code failure).
fn wait_until(within: Duration, what: &str, mut pred: impl FnMut() -> bool) {
    let deadline = Instant::now() + within;
    while !pred() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The `(FILL, KEY)` frames that share a slot `k` (§5.4 pairing).
fn pairs<'a>(
    fill: &'a [noplayout_ndi::Frame],
    key: &'a [noplayout_ndi::Frame],
) -> Vec<(&'a noplayout_ndi::Frame, &'a noplayout_ndi::Frame)> {
    fill.iter()
        .filter_map(|f| {
            let k = parse_metadata(&f.metadata).unwrap().0;
            key.iter()
                .find(|kf| parse_metadata(&kf.metadata).unwrap().0 == k)
                .map(|kf| (f, kf))
        })
        .collect()
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.pacer.control.stop.store(true, Ordering::Relaxed);
        self.ndi.stop();
        self.pacer.lanes.stop_all();
        self.stop.store(true, Ordering::Relaxed);
        if let Some(p) = self.paint.take() {
            p.join().unwrap();
        }
        let _ = noplayout_frames::shm::unlink(&self.ring);
    }
}

fn cfg(name: &str, layout: NdiLayout) -> NdiConfig {
    NdiConfig {
        name: name.into(),
        layout,
        fill_type: layout.default_fill_type(),
    }
}

/// The Slow row's detail with fixed inputs (ADR 0101): whole milliseconds, the start as Unix
/// milliseconds behind the `@` marker, and a clock before 1970 degrading to 0 rather than
/// panicking.
#[test]
fn slow_detail_is_the_duration_and_the_utc_start_marker() {
    use crate::ndi_sink::slow_detail;
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = UNIX_EPOCH + Duration::from_millis(1_764_512_345_678);
    assert_eq!(
        slow_detail(312_900_000, now),
        "A frame took 312 ms to send at @1764512345365"
    );
    assert_eq!(
        slow_detail(250_000_000, now),
        "A frame took 250 ms to send at @1764512345428"
    );
    assert_eq!(
        slow_detail(1_000, UNIX_EPOCH),
        "A frame took 0 ms to send at @0"
    );
    let _: SystemTime = now;
}

#[test]
fn fill_key_senders_pair_frames_by_timecode_and_paint() {
    let started = Instant::now();
    let mut rig = Rig::start(FakeApi::found(), None);
    let found = rig.ndi.detect();
    assert!(matches!(
        found,
        Event::NdiRuntime(NdiRuntime::Found { ref version }) if version.contains("fake")
    ));
    let events = rig
        .ndi
        .configure(Some(cfg("NOPLAYOUT Test", NdiLayout::FillKey)));
    assert!(
        events.is_empty(),
        "runtime already found: no second detection"
    );
    assert_eq!(
        *rig.api.log.created.lock().unwrap(),
        vec!["NOPLAYOUT Test FILL", "NOPLAYOUT Test KEY"]
    );
    rig.wait_for(Duration::from_secs(20), "40 KEY frames", |api| {
        api.log.frames_for("NOPLAYOUT Test KEY").len() >= 40
    });
    // The FILL lane is its own thread and may trail KEY by a few slots on a loaded host: wait
    // for the pairs the two logs share to reach the bound rather than reading the logs once.
    rig.wait_for(Duration::from_secs(20), "30 paired slots", |api| {
        let fill = api.log.frames_for("NOPLAYOUT Test FILL");
        let key = api.log.frames_for("NOPLAYOUT Test KEY");
        pairs(&fill, &key).len() >= 30
    });
    let fill = rig.api.log.frames_for("NOPLAYOUT Test FILL");
    let key = rig.api.log.frames_for("NOPLAYOUT Test KEY");
    // Both planes carry BGRX 8×8 at the channel rate, with tc(k) and the metadata.
    for f in fill.iter().chain(&key) {
        assert_eq!((f.width, f.height), (8, 8));
        assert_eq!(f.format, noplayout_ndi::PixelFormat::Bgrx);
        assert_eq!((f.rate_num, f.rate_den), (50, 1));
        assert_eq!(f.data.len(), 8 * 8 * 4);
        let (k, inc, _paint) = parse_metadata(&f.metadata).expect("metadata");
        assert_eq!(inc, 7);
        assert_eq!(
            f.timecode_100ns,
            1_000 + k as i64 * 200_000,
            "tc(k) at 50 fps"
        );
    }
    // Pairing (§5.4): the same k on FILL and KEY carries the same paint and the same tc.
    let paired = pairs(&fill, &key);
    for (f, kf) in &paired {
        let (_, _, paint) = parse_metadata(&f.metadata).unwrap();
        assert_eq!(parse_metadata(&kf.metadata).unwrap().2, paint, "same paint");
        assert_eq!(kf.timecode_100ns, f.timecode_100ns, "same tc");
        // Shaped FILL (D-010 default): B = v/2 unchanged, X = 255; KEY = alpha expanded.
        let v = kf.data[0];
        assert_eq!(&kf.data[..4], &[v, v, v, 255], "KEY R=G=B=A X=255");
        assert_eq!(f.data[0], v / 2, "FILL blue is the premultiplied value");
        assert_eq!(f.data[3], 255, "FILL X = 255");
    }
    assert!(paired.len() >= 30, "{} paired slots", paired.len());
    // Stats: two senders, Waiting with 0 receivers, submitted counts; Sending once a receiver
    // appears (polled at most once a second). A submit that a loaded host holds past 250 ms
    // reads `Slow` for that moment, so the row is waited for, not read once.
    let st = rig.stats();
    assert_eq!(st.ndi.len(), 2);
    assert_eq!(st.ndi[0].name, "NOPLAYOUT Test FILL");
    assert_eq!(st.ndi[0].kind, SenderKind::Fill);
    assert_eq!(st.ndi[1].kind, SenderKind::Key);
    wait_until(
        Duration::from_secs(10),
        "both senders Waiting with 30 submits",
        || {
            let st = rig.stats();
            st.ndi
                .iter()
                .all(|s| s.state == SenderState::Waiting && s.submitted >= 30)
        },
    );
    rig.api.log.receivers.store(2, Ordering::Relaxed);
    wait_until(
        Duration::from_secs(10),
        "senders reporting receivers",
        || {
            rig.stats()
                .ndi
                .iter()
                .all(|s| s.state == SenderState::Sending && s.receivers == 2)
        },
    );
    // Two senders, each polling at most once a second (after a submit or on the idle timeout).
    let budget = 2 * (started.elapsed().as_secs() + 2);
    let polls = rig.api.log.polls.load(Ordering::Relaxed);
    assert!(
        polls <= budget,
        "polled {polls} times in {:?}",
        started.elapsed()
    );
    let _ = rig.drain();
}

#[test]
fn fill_alpha_is_one_bgra_sender_with_straight_colour() {
    let mut rig = Rig::start(FakeApi::found(), None);
    let mut events = rig
        .ndi
        .configure(Some(cfg("NOPLAYOUT A", NdiLayout::FillAlpha)));
    assert!(matches!(
        events.pop(),
        Some(Event::NdiRuntime(NdiRuntime::Found { .. }))
    ));
    assert_eq!(*rig.api.log.created.lock().unwrap(), vec!["NOPLAYOUT A"]);
    rig.wait_for(Duration::from_secs(20), "20 frames", |api| {
        api.log.frames_for("NOPLAYOUT A").len() >= 20
    });
    for f in rig.api.log.frames_for("NOPLAYOUT A") {
        assert_eq!(f.format, noplayout_ndi::PixelFormat::Bgra);
        let a = f.data[3];
        // Unshaped (default for Fill+Alpha): blue = the LUT of (a/2, a), alpha as rendered.
        let b = f.data[0];
        assert!(a >= 50, "alpha {a}");
        assert_eq!(
            b,
            noplayout_pixels::unpremultiply_ref(a / 2, a),
            "straight blue for alpha {a}"
        );
    }
    let st = rig.stats();
    assert_eq!(st.ndi.len(), 1);
    assert_eq!(st.ndi[0].kind, SenderKind::FillAlpha);
    // The dump/counting lanes kept running beside the NDI lane: 3 lanes offered each slot.
    assert_eq!(rig.pacer.lanes.get().len(), 3);
}

#[test]
fn a_changed_config_replaces_the_senders_and_off_removes_them() {
    let mut rig = Rig::start(FakeApi::found(), None);
    rig.ndi
        .configure(Some(cfg("NOPLAYOUT One", NdiLayout::FillAlpha)));
    rig.wait_for(Duration::from_secs(20), "frames on One", |api| {
        !api.log.frames_for("NOPLAYOUT One").is_empty()
    });
    // Idempotent: the same config creates nothing new.
    rig.ndi
        .configure(Some(cfg("NOPLAYOUT One", NdiLayout::FillAlpha)));
    assert_eq!(rig.api.log.created.lock().unwrap().len(), 1);
    // A new name replaces the sender; the old one is dropped.
    rig.ndi
        .configure(Some(cfg("NOPLAYOUT Two", NdiLayout::FillKey)));
    rig.wait_for(Duration::from_secs(20), "frames on Two KEY", |api| {
        api.log.frames_for("NOPLAYOUT Two KEY").len() >= 5
    });
    rig.wait_for(Duration::from_secs(20), "One dropped", |api| {
        api.log
            .dropped
            .lock()
            .unwrap()
            .contains(&"NOPLAYOUT One".to_string())
    });
    assert_eq!(
        *rig.api.log.created.lock().unwrap(),
        vec!["NOPLAYOUT One", "NOPLAYOUT Two FILL", "NOPLAYOUT Two KEY"]
    );
    let st = rig.stats();
    assert_eq!(
        st.ndi.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        vec!["NOPLAYOUT Two FILL", "NOPLAYOUT Two KEY"]
    );
    // Shaped fill on Two, a FillAlpha Unshaped paint held? No: paints flow, so each slot is
    // converted for the new row from the source.
    let f = rig.api.log.frames_for("NOPLAYOUT Two FILL").pop().unwrap();
    assert_eq!(f.data[3], 255);
    // NDI off: no NDI lanes, no sender rows, the fixed lanes stay.
    rig.ndi.configure(None);
    rig.wait_for(Duration::from_secs(20), "Two dropped", |api| {
        api.log.dropped.lock().unwrap().len() == 3
    });
    assert_eq!(rig.pacer.lanes.get().len(), 2);
    assert!(rig.stats().ndi.is_empty());
    // Pacing never stopped through all of it.
    let before = rig.stats().slots;
    wait_until(Duration::from_secs(10), "a slot after NDI off", || {
        rig.stats().slots > before
    });
}

/// "Check again" on a healthy runtime keeps the live senders (kit `RUN-BENCH` on `m1-159`:
/// `ctl ndi-check` after start re-created both senders while their names were still registered,
/// the SDK refused the second `NDIlib_send_create`, and the output went off NDI with both rows
/// in `error`). The fake refuses a live duplicate name the same way, so this test fails on the
/// old create-then-drop order. A same-name replacement that is wanted (a changed fill type) drops
/// the old sender before creating the new one.
#[test]
fn configure_off_does_not_ack_success_before_a_stuck_sender_has_dropped() {
    let api = FakeApi::found();
    api.log.block_ms.store(2500, Ordering::Relaxed);
    let mut rig = Rig::start(api, None);
    rig.ndi.configure(Some(cfg("Held", NdiLayout::FillAlpha)));
    wait_until(Duration::from_secs(5), "sender inside submit", || {
        rig.stats().ndi.iter().any(|s| s.state == SenderState::Slow)
    });
    let events = configure_output(
        &mut rig.ndi,
        &rig.pacer.tap,
        OutputConfig {
            ndi: None,
            monitor: MonitorConfig::default(),
        },
    );
    assert!(
        !rig.api
            .log
            .dropped
            .lock()
            .unwrap()
            .contains(&"Held".to_string())
    );
    assert!(
        matches!(
            events.last(),
            Some(Event::OutputConfigured {
                ok: false,
                why: Some(_),
                ..
            })
        ),
        "{events:?}"
    );
    rig.api.log.block_ms.store(0, Ordering::Relaxed);
    wait_until(Duration::from_secs(5), "old sender dropped", || {
        rig.api
            .log
            .dropped
            .lock()
            .unwrap()
            .contains(&"Held".to_string())
    });
}

#[test]
fn configure_output_ack_is_after_sender_create_drop_and_reports_failures() {
    let mut rig = Rig::start(FakeApi::found(), None);
    let config = OutputConfig {
        ndi: Some(cfg("Ack", NdiLayout::FillAlpha)),
        monitor: MonitorConfig::default(),
    };
    let events = configure_output(&mut rig.ndi, &rig.pacer.tap, config.clone());
    assert!(
        matches!(events.last(), Some(Event::OutputConfigured { config: c, ok: true, why: None }) if c == &config)
    );
    assert_eq!(*rig.api.log.created.lock().unwrap(), vec!["Ack"]);
    let off = OutputConfig {
        ndi: None,
        monitor: MonitorConfig::default(),
    };
    let events = configure_output(&mut rig.ndi, &rig.pacer.tap, off.clone());
    assert!(matches!(
        events.last(),
        Some(Event::OutputConfigured { ok: true, .. })
    ));
    assert_eq!(*rig.api.log.dropped.lock().unwrap(), vec!["Ack"]);
    let mut missing = Rig::start(FakeApi::absent(), None);
    let events = configure_output(&mut missing.ndi, &missing.pacer.tap, config);
    assert!(
        matches!(events.last(), Some(Event::OutputConfigured { ok: false, why: Some(why), .. }) if why.contains("NDI Runtime"))
    );
}

#[test]
fn check_again_on_a_healthy_runtime_keeps_the_senders() {
    let mut rig = Rig::start(FakeApi::found(), None);
    rig.ndi
        .configure(Some(cfg("NOPLAYOUT Main", NdiLayout::FillKey)));
    rig.wait_for(Duration::from_secs(20), "frames on Main KEY", |api| {
        api.log.frames_for("NOPLAYOUT Main KEY").len() >= 3
    });
    let lanes_before = rig.pacer.lanes.get();
    for _ in 0..3 {
        let events = rig.ndi.check_again();
        assert!(matches!(
            events.as_slice(),
            [Event::NdiRuntime(NdiRuntime::Found { .. })]
        ));
    }
    // Nothing created, nothing dropped, the same lanes, both rows still sending.
    assert_eq!(
        *rig.api.log.created.lock().unwrap(),
        vec!["NOPLAYOUT Main FILL", "NOPLAYOUT Main KEY"]
    );
    assert!(rig.api.log.dropped.lock().unwrap().is_empty());
    let lanes_after = rig.pacer.lanes.get();
    assert_eq!(lanes_before.len(), lanes_after.len());
    for (b, a) in lanes_before.iter().zip(lanes_after.iter()) {
        assert!(
            Arc::ptr_eq(&b.lane, &a.lane),
            "lane replaced by check again"
        );
    }
    let n = rig.api.log.frames_for("NOPLAYOUT Main KEY").len();
    rig.wait_for(Duration::from_secs(20), "KEY still sending", |api| {
        api.log.frames_for("NOPLAYOUT Main KEY").len() > n + 2
    });
    let st = rig.stats();
    assert_eq!(st.ndi.len(), 2);
    assert!(
        st.ndi.iter().all(|s| s.state != SenderState::Error),
        "{st:?}"
    );
    // A wanted same-name replacement (fill type changes, names do not): the old senders are
    // dropped first, so the new ones create — no error row.
    let mut shaped = cfg("NOPLAYOUT Main", NdiLayout::FillKey);
    shaped.fill_type = match shaped.fill_type {
        FillType::Shaped => FillType::Unshaped,
        FillType::Unshaped => FillType::Shaped,
    };
    rig.ndi.configure(Some(shaped));
    assert_eq!(
        *rig.api.log.created.lock().unwrap(),
        vec![
            "NOPLAYOUT Main FILL",
            "NOPLAYOUT Main KEY",
            "NOPLAYOUT Main FILL",
            "NOPLAYOUT Main KEY"
        ]
    );
    assert_eq!(rig.api.log.dropped.lock().unwrap().len(), 2);
    let st = rig.stats();
    assert!(
        st.ndi.iter().all(|s| s.state != SenderState::Error),
        "{st:?}"
    );
    let n = rig.api.log.frames_for("NOPLAYOUT Main FILL").len();
    rig.wait_for(
        Duration::from_secs(20),
        "FILL sending after replace",
        |api| api.log.frames_for("NOPLAYOUT Main FILL").len() > n + 2,
    );
}

#[test]
fn a_held_paint_is_derived_for_a_new_sender_row() {
    // A static graphic: one paint, then the sender set changes to a different row.
    let ring = unique("h");
    let mut w = Writer::create(&ring, 3, 4, 2).unwrap();
    {
        let mut s = w.begin().unwrap();
        for px in s.pixels()[..4 * 2 * 4].as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[64, 32, 16, 128]);
        }
        s.publish(clock::mono_ns(), 4, 2, 16);
    }
    let api = FakeApi::found();
    let (tx, rx) = mpsc::channel();
    let pacer = pacer::start(
        pacer::Config {
            rate: Rate::P50,
            epoch_mono_ns: clock::mono_ns(),
            u0_100ns: 0,
            frames: None,
            start_after: None,
            fault: None,
            clock: Arc::new(pacer::RealClock),
        },
        vec![],
        tx,
    )
    .unwrap();
    let mut ndi = NdiState::new(
        Arc::new(api.clone()),
        Rate::P50,
        pacer.lanes.clone(),
        pacer.fixed.clone(),
        pacer.stats.clone(),
        None,
        pacer.block_k.clone(),
    );
    ndi.configure(Some(NdiConfig {
        name: "S".into(),
        layout: NdiLayout::FillKey,
        fill_type: FillType::Shaped,
    }));
    *pacer.control.activate.lock().unwrap() = Some((ring.clone(), 3, DriveMode::B));
    let deadline = Instant::now() + Duration::from_secs(5);
    while api.log.frames_for("S FILL").len() < 3 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let f = api.log.frames_for("S FILL").pop().unwrap();
    assert_eq!(&f.data[..4], &[64, 32, 16, 255], "shaped FILL");
    // Switch to Fill+Alpha Unshaped while the only paint is held: the row is derived.
    ndi.configure(Some(NdiConfig {
        name: "T".into(),
        layout: NdiLayout::FillAlpha,
        fill_type: FillType::Unshaped,
    }));
    let deadline = Instant::now() + Duration::from_secs(5);
    while api.log.frames_for("T").len() < 3 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let f = api.log.frames_for("T").pop().unwrap();
    assert_eq!(
        &f.data[..4],
        &[128, 64, 32, 128],
        "straight BGRA derived from the held paint"
    );
    assert!(f.metadata.contains("paint=\"1\""));
    pacer.control.stop.store(true, Ordering::Relaxed);
    ndi.stop();
    pacer.lanes.stop_all();
    let _ = rx.try_iter().count();
    let _ = noplayout_frames::shm::unlink(&ring);
}

#[test]
fn missing_runtime_reports_error_rows_and_check_again_starts_the_senders() {
    let mut rig = Rig::start(FakeApi::absent(), None);
    let ev = rig.ndi.detect();
    let Event::NdiRuntime(NdiRuntime::Missing {
        searched,
        detail,
        install_url,
    }) = ev
    else {
        panic!("expected Missing: {ev:?}");
    };
    assert_eq!(searched.len(), 1);
    assert_eq!(detail, "NDI Runtime not installed");
    assert_eq!(install_url, noplayout_ndi::INSTALL_URL);
    // Configuring NDI detects again (still missing) and reports Error rows with the detail.
    let events = rig
        .ndi
        .configure(Some(cfg("NOPLAYOUT M", NdiLayout::FillKey)));
    assert!(matches!(
        events.as_slice(),
        [Event::NdiRuntime(NdiRuntime::Missing { .. })]
    ));
    let st = rig.stats();
    assert_eq!(st.ndi.len(), 2);
    for s in &st.ndi {
        assert_eq!(s.state, SenderState::Error);
        assert_eq!(s.detail.as_deref(), Some("NDI Runtime not installed"));
        assert_eq!(s.receivers, 0);
    }
    assert!(rig.api.log.created.lock().unwrap().is_empty());
    // The output process keeps pacing (and its fixed lanes keep submitting). Slots skipped by
    // a coalescing host timer count as the clock advancing.
    let before = rig.stats();
    wait_until(Duration::from_secs(10), "pacing to continue", || {
        let after = rig.stats();
        after.slots + after.slots_skipped > before.slots + before.slots_skipped
    });
    assert_eq!(rig.pacer.lanes.get().len(), 2, "only the fixed lanes");
    // "Check again" after the install: Found, and the configured senders start.
    rig.api.install();
    let events = rig.ndi.check_again();
    assert!(matches!(
        events.as_slice(),
        [Event::NdiRuntime(NdiRuntime::Found { .. })]
    ));
    assert_eq!(rig.api.detections.load(Ordering::Relaxed), 3);
    rig.wait_for(Duration::from_secs(20), "frames after Check again", |api| {
        api.log.frames_for("NOPLAYOUT M KEY").len() >= 3
    });
    let st = rig.stats();
    assert!(
        st.ndi.iter().all(|s| s.state == SenderState::Waiting),
        "{st:?}"
    );
}

#[test]
fn a_refused_sender_name_is_an_error_row_while_the_other_sends() {
    let mut rig = Rig::start(FakeApi::found(), None);
    rig.ndi.configure(Some(cfg("REFUSE", NdiLayout::FillKey)));
    // The fake refuses any name containing REFUSE: both are refused here…
    let st = rig.stats();
    assert!(st.ndi.iter().all(|s| s.state == SenderState::Error));
    assert!(st.ndi[0].detail.as_deref().unwrap().contains("refuses"));
    // …and a good name beside a bad one: FILL sends, KEY errors (Separate names).
    rig.ndi.configure(Some(NdiConfig {
        name: "OK".into(),
        layout: NdiLayout::FillKey,
        fill_type: FillType::Shaped,
    }));
    rig.wait_for(Duration::from_secs(20), "OK frames", |api| {
        api.log.frames_for("OK KEY").len() >= 2
    });
    assert_eq!(rig.stats().ndi.len(), 2);
}

/// K5 on an NDI lane (M2-D3, §5.4): a submit blocked 600 ms (SDK backpressure, stood in for by
/// the fake) raises `SenderStall` for that sender by name, counts `submit_blocked` on it, and
/// leaves the clock and the other plane alone.
#[test]
fn a_slow_ndi_submit_is_slow_not_the_clock() {
    let mut rig = Rig::start(FakeApi::found(), None);
    rig.ndi
        .configure(Some(cfg("NOPLAYOUT K", NdiLayout::FillKey)));
    rig.wait_for(Duration::from_secs(20), "first frames", |api| {
        api.log.frames_for("NOPLAYOUT K KEY").len() >= 5
    });
    let _ = rig.drain();
    let slots0 = rig.stats().slots;
    let skipped0 = rig.stats().slots_skipped;
    let blocked0 = rig.stats().submit_blocked;
    // Every submit of every fake sender sleeps 600 ms from now; one submit each is enough.
    // (A headless shell on this Mac coalesces timers and the pacer can skip whole runs of
    // slots, so the next submit is waited for rather than assumed.) The block stays on until
    // both rows read `Slow` *and* newest-wins has displaced a slot on a blocked lane: that is
    // the moment the displacement is observable, whatever the host's scheduling.
    let block_set_at = std::time::SystemTime::now();
    rig.api.log.block_ms.store(600, Ordering::Relaxed);
    wait_until(
        Duration::from_secs(10),
        "both senders Slow and a displaced slot",
        || {
            let st = rig.stats();
            st.ndi.iter().all(|s| s.state == SenderState::Slow) && st.submit_blocked > blocked0
        },
    );
    // The Slow row's detail (UI.md rev 4.1 §6, ADR 0101): the in-flight time in whole ms (at
    // least the 250 ms threshold, under the 600 ms block) and the submit's start as Unix ms,
    // which lies between setting the block and now.
    for s in rig.stats().ndi {
        if s.state != SenderState::Slow {
            continue; // the blocked submit ended between the wait and this read
        }
        let d = s.detail.clone().expect("Slow rows carry a detail");
        let (head, utc) = d.split_once(" at @").unwrap_or_else(|| panic!("{d:?}"));
        let ms: u64 = head
            .strip_prefix("A frame took ")
            .and_then(|h| h.strip_suffix(" ms to send"))
            .unwrap_or_else(|| panic!("{d:?}"))
            .parse()
            .unwrap();
        // At least the threshold; the fake's 600 ms sleep overruns on a loaded host, so the
        // upper bound is the stuck line, not the block.
        assert!((250..2000).contains(&ms), "{d:?}");
        let utc: u128 = utc.parse().unwrap();
        let unix_ms =
            |t: std::time::SystemTime| t.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let (lo, hi) = (
            unix_ms(block_set_at) - 1,
            unix_ms(std::time::SystemTime::now()) + 1,
        );
        assert!((lo..=hi).contains(&utc), "{d:?} not within {lo}..={hi}");
    }
    rig.api.log.block_ms.store(0, Ordering::Relaxed);
    let mut events = Vec::new();
    let stalls = |events: &mut Vec<Event>| -> Vec<String> {
        events.extend(rig.drain());
        events
            .iter()
            .filter_map(|e| match e {
                Event::SenderStall { plane, .. } => Some(plane.clone()),
                _ => None,
            })
            .collect()
    };
    wait_until(
        Duration::from_secs(10),
        "a SenderStall naming each sender",
        || {
            let s = stalls(&mut events);
            s.contains(&"NOPLAYOUT K FILL".to_string())
                && s.contains(&"NOPLAYOUT K KEY".to_string())
        },
    );
    // The clock kept going (50 slots/s, skipped slots counted on a coalescing host) while the
    // senders sat in `submit`, and both rows are back to Waiting once the blocked submits end.
    wait_until(
        Duration::from_secs(10),
        "40 more slots and both senders Waiting",
        || {
            let st = rig.stats();
            (st.slots + st.slots_skipped) - (slots0 + skipped0) >= 40
                && st.ndi.iter().all(|s| s.state == SenderState::Waiting)
        },
    );
    stalls(&mut events);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::SenderStuck { .. })),
        "600 ms is slow, not stuck: {events:?}"
    );
    let st = rig.stats();
    assert!(st.submit_blocked > blocked0, "{st:?}");
}

/// K5 stuck (§5.4): ≥ 2 s in `submit` raises `SenderStuck` (the engine recycles the process;
/// here we only check the detector and that the pacer never waited on it).
#[test]
fn a_stuck_ndi_submit_raises_sender_stuck_while_the_pacer_keeps_going() {
    let mut rig = Rig::start(FakeApi::found(), None);
    rig.ndi
        .configure(Some(cfg("NOPLAYOUT S", NdiLayout::FillAlpha)));
    rig.wait_for(Duration::from_secs(20), "first frames", |api| {
        !api.log.frames_for("NOPLAYOUT S").is_empty()
    });
    let _ = rig.drain();
    let st0 = rig.stats();
    rig.api.log.block_ms.store(2600, Ordering::Relaxed);
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut stuck = None;
    while stuck.is_none() {
        assert!(Instant::now() < deadline, "no SenderStuck within 4 s");
        for e in rig.drain() {
            if let Event::SenderStuck {
                plane,
                in_flight_ms,
            } = e
            {
                stuck = Some((plane, in_flight_ms));
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let (plane, ms) = stuck.unwrap();
    assert_eq!(plane, "NOPLAYOUT S");
    assert!(ms >= 2000, "{ms}");
    // ≥ 2 s at 50 slots/s: the clock advanced ≥ 90 slots (paced or skipped on a coalescing
    // host) while the one sender sat in `submit`.
    let st = rig.stats();
    assert!(
        (st.slots + st.slots_skipped) - (st0.slots + st0.slots_skipped) >= 90,
        "the pacer ran on: {st:?}"
    );
    rig.api.log.block_ms.store(0, Ordering::Relaxed);
}

/// Injection 8 through the real hook on an NDI lane (S7b's configuration: NDI, no dump):
/// `block-key@…:400` blocks the KEY sender once, `SenderStall` names it, FILL is untouched
/// (fault-inject builds only). With a dump beside NDI the one-shot fires on whichever KEY lane
/// reaches the slot first. Paced by the dump tests' virtual clock: slots advance as fast as
/// the lanes allow, the one blocked submit excepted, so the slots displaced on the KEY lane
/// (the partial pairs) are a property of the fault, not of the host's scheduling. On the real
/// clock a coalescing headless shell wakes the pacer only every 70–140 ms and a loaded one
/// could pass the whole 400 ms with one offer and nothing to displace.
#[cfg(feature = "fault-inject")]
#[test]
fn fault_inject_block_applies_to_the_ndi_key_lane() {
    use crate::fault::{Fault, Kind};
    use crate::oracle_tests::Virtual;
    let fault = Some(Fault {
        kind: Kind::Block(Plane::Key, 400),
        at: 5,
    });
    let ring = unique("f");
    let epoch = clock::mono_ns();
    let virt = Virtual::new(&ring, epoch, fault, None, false);
    let (tx, rx) = mpsc::channel();
    // 60 slots: past the fault with margin, and the fake keeps every 640×480 frame it is sent.
    let p = pacer::start(
        pacer::Config {
            rate: Rate::P5994,
            epoch_mono_ns: epoch,
            u0_100ns: 0,
            frames: Some(60),
            start_after: None,
            fault,
            clock: virt.clone(),
        },
        Vec::new(),
        tx,
    )
    .unwrap();
    let api = FakeApi::found();
    let mut ndi = NdiState::new(
        Arc::new(api.clone()),
        Rate::P5994,
        p.lanes.clone(),
        p.fixed.clone(),
        p.stats.clone(),
        fault,
        p.block_k.clone(),
    );
    ndi.configure(Some(cfg("NOPLAYOUT F", NdiLayout::FillKey)));
    virt.set_lanes(
        p.lanes
            .get()
            .iter()
            .map(|e| (e.plane, e.lane.clone()))
            .collect(),
        p.block_k.clone(),
    );
    *p.control.activate.lock().unwrap() = Some((ring.clone(), 3, DriveMode::A));
    let stats = || p.stats.snapshot(&p.counters);
    wait_until(Duration::from_secs(20), "40 FILL frames", || {
        stats()
            .ndi
            .iter()
            .any(|s| s.kind == SenderKind::Fill && s.submitted >= 40)
    });
    // The 10 Hz monitor reports the KEY stall on its own schedule: collect events until it has.
    let mut events = Vec::new();
    wait_until(
        Duration::from_secs(10),
        "SenderStall on the KEY sender",
        || {
            events.extend(rx.try_iter());
            events.iter().any(
                |e| matches!(e, Event::SenderStall { plane, .. } if plane == "NOPLAYOUT F KEY"),
            )
        },
    );
    wait_until(Duration::from_secs(10), "a partial pair", || {
        stats().pair_partial > 0
    });
    p.control.stop.store(true, Ordering::Relaxed);
    ndi.stop();
    p.lanes.stop_all();
    events.extend(rx.try_iter());
    let _ = noplayout_frames::shm::unlink(&ring);
    let stalls: Vec<&String> = events
        .iter()
        .filter_map(|e| match e {
            Event::SenderStall { plane, .. } => Some(plane),
            _ => None,
        })
        .collect();
    assert!(
        !stalls.contains(&&"NOPLAYOUT F FILL".to_string()),
        "{stalls:?}"
    );
}

/// The monitor tap (M2-D6) against a listener in the test: `Hello` first, then frames while
/// credits last; without credits frames are dropped and counted; credits resume them.
#[test]
fn monitor_tap_sends_under_credits_and_counts_drops() {
    use interprocess::local_socket::{ListenerOptions, prelude::*};
    let name = format!("np-mon-{}-{}", std::process::id(), unique("m"));
    let listener = ListenerOptions::new()
        .name(proto::socket_name(&name).unwrap())
        .create_sync()
        .unwrap();
    let stats = Arc::new(pacer::Stats::default());
    let slot = Arc::new(tap::TapSlot::default());
    slot.configure(MonitorConfig {
        width: 64,
        height: 36,
        quality: 80,
        every_n: 1,
    });
    tap::start_client(slot.clone(), &name, "tok".into(), stats.clone()).unwrap();
    let stream = listener.accept().unwrap();
    let (mut rx, mut tx) = (&stream, &stream);
    match proto::read_frame::<_, MonitorUp>(&mut rx).unwrap() {
        MonitorUp::Hello {
            proto: p,
            token,
            source,
        } => {
            assert_eq!(p, proto::PROTO_VERSION);
            assert_eq!(token, "tok");
            assert_eq!(source, noplayout_proto::MonitorSource::Program);
        }
        other => panic!("expected Hello, got {other:?}"),
    }
    let counters = Arc::new(Counters::default());
    let meta = PaintMeta {
        inc: 1,
        paint_seq: 1,
        painted_at_ns: 0,
        width: 128,
        height: 72,
        stride: 512,
    };
    let mut px = vec![0u8; 128 * 72 * 4];
    for p in px.as_chunks_mut::<4>().0.iter_mut().skip(1000).take(2000) {
        p.copy_from_slice(&[200, 30, 30, 255]);
    }
    let rows = pacer::single_row(Converted {
        fill: px.clone(),
        key: Some(vec![255; 128 * 72]),
    });
    let snap = |k| {
        Arc::new(Snapshot::new(
            k,
            0,
            meta,
            false,
            rows.clone(),
            0,
            counters.clone(),
        ))
    };
    // Two credits to start: frames 1 and 2 arrive.
    for k in 1..=2 {
        slot.offer(snap(k));
        match proto::read_frame::<_, MonitorUp>(&mut rx).unwrap() {
            MonitorUp::Frame(f) => {
                assert_eq!(f.k, k);
                assert_eq!((f.width, f.height), (64, 36));
                assert_eq!(&f.jpeg[..2], &[0xFF, 0xD8]);
                assert_eq!(&f.jpeg[f.jpeg.len() - 2..], &[0xFF, 0xD9]);
            }
            other => panic!("expected Frame, got {other:?}"),
        }
    }
    // No credit left: the next frames are dropped and counted, nothing is sent.
    let wait = |pred: &dyn Fn() -> bool, what: &str| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !pred() {
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    for k in 3..=5 {
        slot.offer(snap(k));
        wait(
            &|| stats.monitor_dropped.load(Ordering::Relaxed) >= k - 2,
            "drop counted",
        );
    }
    assert_eq!(stats.monitor_sent.load(Ordering::Relaxed), 2);
    assert_eq!(stats.monitor_dropped.load(Ordering::Relaxed), 3);
    // A credit returns: the newest frame goes out. The credit lands on the tap's reader thread,
    // which has no view from here, so frames are offered until one is sent: a frame offered
    // before the credit has landed is dropped and counted, and the next k is tried.
    proto::write_frame(&mut tx, &MonitorDown::Credit { n: 1 }).unwrap();
    // From here a reader thread drains the socket, as the engine's relay does. Without one the
    // tap's `write_frame` can wait for a reader on Windows named pipes (byte mode, no buffer to
    // absorb the frame), so `monitor_sent` never moves while this thread polls it.
    let (frames_tx, frames) = mpsc::channel();
    std::thread::spawn(move || {
        let mut rx = &stream;
        while let Ok(msg) = proto::read_frame::<_, MonitorUp>(&mut rx) {
            if frames_tx.send(msg).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut k = 6;
    loop {
        let dropped = stats.monitor_dropped.load(Ordering::Relaxed);
        slot.offer(snap(k));
        wait(
            &|| {
                stats.monitor_sent.load(Ordering::Relaxed) == 3
                    || stats.monitor_dropped.load(Ordering::Relaxed) > dropped
            },
            "frame sent or dropped",
        );
        if stats.monitor_sent.load(Ordering::Relaxed) == 3 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the credit never reached the tap"
        );
        k += 1;
    }
    match frames.recv_timeout(Duration::from_secs(5)).unwrap() {
        MonitorUp::Frame(f) => assert_eq!(f.k, k),
        other => panic!("expected Frame, got {other:?}"),
    }
    assert_eq!(stats.monitor_sent.load(Ordering::Relaxed), 3);
    // The tap's cadence setting is what the pacer reads.
    assert_eq!(slot.every_n(), 1);
    slot.configure(MonitorConfig::default());
    assert_eq!(slot.every_n(), 4);
    // ConfigureOutput's monitor half reaches the tap through the same call.
    let oc = OutputConfig {
        ndi: None,
        monitor: MonitorConfig {
            every_n: 2,
            ..MonitorConfig::default()
        },
    };
    slot.configure(oc.monitor);
    assert_eq!(slot.every_n(), 2);
    slot.stop();
}
