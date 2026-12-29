//! K6 policy and blocked-log regressions. Real child control tasks; no CEF/NDI.
use super::*;
use std::time::Instant;
use tracing_subscriber::prelude::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t4_slow_configure_startup_live_and_respawn_remain_configured() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut spec = r.spec("1");
    spec.output.ndi.as_mut().unwrap().name = "K6-SLEEP-900".into();
    r.manager.add(spec.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let startup = output_restarts(&r);
    if startup != 0 {
        r.stop().await;
        assert_eq!(startup, 0, "startup 900 ms configure must not trigger K6");
        return;
    }
    // Change the config so this takes the live acknowledgement path as well.
    spec.output.monitor.quality = 70;
    let live = r.manager.reconfigure_output(spec.clone()).await;
    let after_live = output_restarts(&r);
    r.manager
        .fault(crate::ctl::Fault::KillOutput {
            channel: "1".into(),
        })
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while output_restarts(&r) <= after_live {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let respawn = output_restarts(&r);
    let configured = r.manager.specs().await.unwrap();
    r.stop().await;
    assert_eq!(startup, 0, "startup 900 ms configure must not recycle");
    assert!(live.is_ok(), "live 900 ms configure: {live:?}");
    assert_eq!(after_live, 0, "live configure must not cause K6");
    assert_eq!(
        respawn, 1,
        "only the intentional kill, no K6 mid-respawn configure"
    );
    assert_eq!(configured, vec![spec]);
}

/// F1 (review t_f6adc13b): a live Apply sent while the startup configure still runs queues
/// behind it on the output's serial control thread. The startup ack must not end the grace
/// of the live configure still in flight.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t8_live_apply_queued_behind_startup_configure_keeps_grace() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut spec = r.spec("1");
    spec.output.ndi.as_mut().unwrap().name = "K6-SLEEP-900".into();
    r.manager.add(spec.clone()).await.unwrap();
    // No settle sleep: the startup 900 ms configure is still on the output control thread.
    spec.output.monitor.quality = 70;
    let live = r.manager.reconfigure_output(spec.clone()).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let restarts = output_restarts(&r);
    r.stop().await;
    println!("T8 queued live Apply: {live:?}, output restarts {restarts}");
    assert!(
        live.is_ok(),
        "live configure queued behind startup: {live:?}"
    );
    assert_eq!(
        restarts, 0,
        "configure queued behind the startup configure lost its grace"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t5_fake_three_second_configure_is_recycled() {
    let _fork = crate::FORK_GUARD.write().await;
    let r = Rig::start();
    fs::write(r.root.join("ping-log"), "").unwrap();
    fs::write(r.root.join("k6-record-hello"), "").unwrap();
    let mut spec = r.spec("1");
    spec.output.ndi.as_mut().unwrap().name = "K6-SLEEP-3000".into();
    r.manager.add(spec).await.unwrap();
    let pid = output_pid(&r);
    let at = detected(&r, "K6").await;
    // Configure delivery can queue behind a Ping on a loaded host. Its receipt
    // timestamp is NOT K6's silence origin. This fake answers every recorded Ping
    // before it enters the blocking configure; the killed process cannot add more.
    let pings = fs::read_to_string(r.root.join(format!("pings-{pid}.txt"))).unwrap();
    let last_pong: u64 = pings
        .lines()
        .last()
        .map(str::to_owned)
        .unwrap_or_else(|| {
            // Configure can be selected before the first periodic Ping. ChildHandle
            // then uses its Hello-initialized silence clock, not configure receipt.
            fs::read_to_string(r.root.join(format!("pong-origin-{pid}.txt"))).unwrap()
        })
        .parse()
        .unwrap();
    r.stop().await;
    let measured = Duration::from_nanos(at.checked_sub(last_pong).unwrap());
    println!(
        "T5 fake output: K6 {measured:?} after last answered Ping (Pong IPC tolerance), process-only upper tolerance 2.9 s"
    );
    assert!(
        measured > Duration::from_millis(2500),
        "premature configure K6: {measured:?}"
    );
    assert!(
        measured <= Duration::from_millis(2900),
        "late configure K6: {measured:?}"
    );
}

async fn detected(r: &Rig, kind: &str) -> u64 {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let h = r.health.snapshot();
            let records = &h
                .channels
                .iter()
                .find(|c| c.id == "1")
                .unwrap()
                .supervisor
                .as_ref()
                .unwrap()["records"];
            if let Some(at) = records
                .as_array()
                .unwrap()
                .iter()
                .find(|record| record["kind"] == kind)
                .and_then(|record| record["detectedNs"].as_u64())
            {
                break at;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no {kind} detected"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t6_acked_configure_then_silence_uses_normal_deadline() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    r.manager.add(r.spec("1")).await.unwrap();
    // Ack is processed while the initial configure's absolute 2.5 s window is still open.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let start = noplayout_frames::clock::mono_ns();
    fs::write(r.root.join("k6-silent-output"), "").unwrap();
    let at = detected(&r, "K6").await;
    r.stop().await;
    let elapsed = Duration::from_nanos(at - start);
    println!(
        "T6 acked then silent: K6 {elapsed:?} after silence marker (last Pong up to one heartbeat earlier)"
    );
    assert!(
        elapsed <= Duration::from_millis(800),
        "ack did not end grace: {elapsed:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t6_missing_ack_grace_is_capped_from_send_not_last_pong() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut spec = r.spec("1");
    spec.output.ndi.as_mut().unwrap().name = "TIMEOUT".into();
    r.manager.add(spec).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1900)).await;
    let start = noplayout_frames::clock::mono_ns();
    fs::write(r.root.join("k6-silent-output"), "").unwrap();
    let at = detected(&r, "K6").await;
    r.stop().await;
    let elapsed = Duration::from_nanos(at - start);
    println!("T6 missing ack, late silence: K6 {elapsed:?} after silence marker");
    assert!(
        elapsed <= Duration::from_millis(900),
        "grace became a rolling/unbounded silence allowance: {elapsed:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t7_renderer_deadline_is_not_extended_by_output_configure() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    r.manager.add(r.spec("1")).await.unwrap();
    let mut spec = r.spec("1");
    spec.output.ndi.as_mut().unwrap().name = "K6-SLEEP-900".into();
    let manager = r.manager.clone();
    let reconfigure = tokio::spawn(async move { manager.reconfigure_output(spec).await });
    r.wait_log("configure in flight", |rows| {
        rows.iter()
            .any(|v| v["config"]["ndi"]["name"] == "K6-SLEEP-900")
    })
    .await;
    let start = noplayout_frames::clock::mono_ns();
    fs::write(r.root.join("k6-silent-renderer"), "").unwrap();
    let at = detected(&r, "K4").await;
    let _ = reconfigure.await.unwrap();
    r.stop().await;
    let elapsed = Duration::from_nanos(at - start);
    println!("T7 renderer silent during configure: K4 {elapsed:?} after silence marker");
    assert!(
        elapsed <= Duration::from_millis(800),
        "K4 incorrectly received configure grace: {elapsed:?}"
    );
}

fn output_pid(r: &Rig) -> u64 {
    let h = r.health.snapshot();
    h.channels
        .iter()
        .find(|c| c.id == "1")
        .unwrap()
        .supervisor
        .as_ref()
        .unwrap()["outputPid"]
        .as_u64()
        .unwrap()
}
fn output_restarts(r: &Rig) -> u64 {
    let h = r.health.snapshot();
    h.channels
        .iter()
        .find(|c| c.id == "1")
        .unwrap()
        .supervisor
        .as_ref()
        .unwrap()["outputRecycles"]
        .as_u64()
        .unwrap()
}

/// T1's injected stderr sink (review t_1ef4c9dd F2; oracle design settled on t_eee2f843).
/// The first write signals `entered`, and every write then blocks on a release latch, not a
/// sleep: the sink is provably blocked for exactly as long as the test holds the latch.
/// `writes_completed` counts writes that returned, so "still held" is checked, not assumed.
#[derive(Default)]
struct HeldSink {
    state: std::sync::Mutex<HeldState>,
    wake: std::sync::Condvar,
}
#[derive(Clone, Copy, Debug, Default)]
struct HeldState {
    entered: bool,
    /// A write is blocked on the latch right now.
    held: bool,
    writes_completed: u64,
    released: bool,
    /// The watchdog, not the test, opened the latch: T1 fails, never passes.
    forced: bool,
}
impl HeldSink {
    fn lock(&self) -> std::sync::MutexGuard<'_, HeldState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn snapshot(&self) -> HeldState {
        *self.lock()
    }
    fn release(&self, forced: bool) {
        let mut s = self.lock();
        if !s.released {
            s.released = true;
            s.forced = forced;
        }
        self.wake.notify_all();
    }
    /// Blocks until `ready` holds or `bound` passes; whether `ready` held.
    fn wait_until(&self, bound: Duration, ready: impl Fn(&HeldState) -> bool) -> bool {
        let s = self.lock();
        let (s, _) = self
            .wake
            .wait_timeout_while(s, bound, |s| !ready(s))
            .unwrap_or_else(|p| p.into_inner());
        ready(&s)
    }
}
struct HeldWriter(std::sync::Arc<HeldSink>);
impl std::io::Write for HeldWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let sink = &self.0;
        let mut s = sink.lock();
        s.entered = true;
        sink.wake.notify_all();
        while !s.released {
            s.held = true;
            s = sink.wake.wait(s).unwrap_or_else(|p| p.into_inner());
        }
        s.held = false;
        s.writes_completed += 1;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
/// Opens the latch on every exit path, including a failed assertion or panic.
struct ReleaseOnDrop(std::sync::Arc<HeldSink>);
impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release(false);
    }
}
/// Counts events once the stderr fmt layer (registered before this one) has returned for
/// them: formatted and handed to the stderr transport. A blocking writer never gets here.
struct ReturnedFromStderr(std::sync::Arc<std::sync::atomic::AtomicU64>);
impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for ReturnedFromStderr {
    fn on_event(&self, _: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Complete lines of a fake child's opt-in Ping receipt log (`ping-log` marker).
fn ping_receipts(path: &std::path::Path) -> Vec<u64> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let complete = text.rfind('\n').map_or("", |end| &text[..end]);
    complete
        .lines()
        .map(|l| l.parse().expect("monotonic Ping receipt"))
        .collect()
}

/// Channel 1's active renderer `paints`: with the `pong-paint-seq` marker, the seq of the
/// last Pong the engine processed (a completed Ping→Pong round trip).
fn renderer_round_trip_seq(health: &crate::health::HealthState) -> u64 {
    health
        .snapshot()
        .channels
        .iter()
        .find(|c| c.id == "1")
        .and_then(|c| c.renderer.as_ref())
        .and_then(|r| r.paints)
        .unwrap_or(0)
}

/// Channel 1's K4/K6 record count and output recycles.
fn k4_k6_alarms(health: &crate::health::HealthState) -> (usize, u64) {
    let h = health.snapshot();
    let supervisor = h
        .channels
        .iter()
        .find(|c| c.id == "1")
        .and_then(|c| c.supervisor.clone())
        .unwrap_or_default();
    let alarms = supervisor["records"].as_array().map_or(0, |records| {
        records
            .iter()
            .filter(|r| r["kind"] == "K4" || r["kind"] == "K6")
            .count()
    });
    (alarms, supervisor["outputRecycles"].as_u64().unwrap_or(0))
}

/// How long the test waits for the first stderr write to reach the held sink.
const T1_ENTER_BOUND: Duration = Duration::from_secs(5);
/// The sink stays held for this whole window (the original 3 s pressure, not shortened).
const T1_HELD_WINDOW: Duration = Duration::from_secs(3);
/// Hard bound after which the watchdog opens the latch itself; T1 then fails.
const T1_WATCHDOG: Duration = Duration::from_secs(20);
/// Progress floor for every count over the held window. At the 100 ms heartbeat the window
/// nominally holds about 30 Pings per child, 30 renderer round trips and 30 engine-runtime
/// log events. A blocked engine runtime delivers 0 of each (synchronous-stderr mutant), so
/// any floor of 1 or more separates the two. 10 (a third of nominal) still demands at least
/// one second of sustained heartbeat at the nominal rate, not one straggler, while leaving
/// two seconds of the window to host scheduling loss: the owned 300 ms SIGSTOP control
/// costs about four heartbeats.
const T1_PROGRESS_FLOOR: u64 = 10;

/// What the observer saw over the held window. Sampled on its own OS thread: if the engine
/// runtime thread is blocked by a stderr write, the measurement still completes.
#[derive(Debug)]
struct HeldWindow {
    start: HeldState,
    /// Sampled after every count below, before the latch opens.
    end: HeldState,
    window: Duration,
    /// Engine-runtime `tracing::info!` calls that returned.
    emitted: u64,
    /// Events the stderr layer finished (the emitter's and any other engine-runtime event).
    returned_from_stderr: u64,
    /// Ping receipts recorded by the real output child.
    output_pings: u64,
    /// Ping→Pong round trips the engine completed with the real active renderer child.
    renderer_round_trips: u64,
    /// New K4/K6 records, and output recycles at the window's end.
    new_alarms: usize,
    restarts: u64,
    /// Largest gap between in-window output Ping receipts: NOT an oracle (it includes host
    /// scheduling, IPC and receipt I/O; review F2), printed as a diagnostic only.
    max_receipt_gap: Option<Duration>,
}

struct HeldProbe {
    sink: std::sync::Arc<HeldSink>,
    health: crate::health::HealthState,
    pings: PathBuf,
    emitted: std::sync::Arc<std::sync::atomic::AtomicU64>,
    returned: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

fn observe_held_window(p: HeldProbe) -> Result<HeldWindow, String> {
    use std::sync::atomic::Ordering::Relaxed;
    if !p.sink.wait_until(T1_ENTER_BOUND, |s| s.entered) {
        return Err(format!(
            "T1 stderr writer never entered within {T1_ENTER_BOUND:?}: no log line reached the held sink, so nothing was under pressure"
        ));
    }
    let start = p.sink.snapshot();
    let opened = Instant::now();
    let opened_ns = noplayout_frames::clock::mono_ns();
    let emitted = p.emitted.load(Relaxed);
    let returned = p.returned.load(Relaxed);
    let pings = ping_receipts(&p.pings).len() as u64;
    let trips = renderer_round_trip_seq(&p.health);
    let (alarms, _) = k4_k6_alarms(&p.health);
    println!("T1 held window open: stderr sink entered and held ({start:?})");
    std::thread::sleep(T1_HELD_WINDOW);
    // Counts first, then the sink state: the sink must still be held after the last sample.
    let emitted_end = p.emitted.load(Relaxed);
    let returned_end = p.returned.load(Relaxed);
    let receipts = ping_receipts(&p.pings);
    let trips_end = renderer_round_trip_seq(&p.health);
    let (alarms_end, restarts) = k4_k6_alarms(&p.health);
    let end = p.sink.snapshot();
    let window = opened.elapsed();
    p.sink.release(false);
    let in_window: Vec<u64> = receipts
        .iter()
        .copied()
        .filter(|&t| t >= opened_ns)
        .collect();
    Ok(HeldWindow {
        start,
        end,
        window,
        emitted: emitted_end - emitted,
        returned_from_stderr: returned_end - returned,
        output_pings: receipts.len() as u64 - pings,
        renderer_round_trips: trips_end.saturating_sub(trips),
        new_alarms: alarms_end.saturating_sub(alarms),
        restarts,
        max_receipt_gap: in_window
            .windows(2)
            .map(|w| Duration::from_nanos(w[1].saturating_sub(w[0])))
            .max(),
    })
}

/// Joins a helper thread that should already be finishing; a hang fails the test.
async fn join_within(name: &str, thread: std::thread::JoinHandle<()>, bound: Duration) {
    let at = Instant::now();
    while !thread.is_finished() {
        assert!(
            at.elapsed() < bound,
            "T1 {name} thread did not stop within {bound:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    thread.join().unwrap();
}

/// G0 (ADR 0199) causal oracle. The engine's stderr tracing writer is held blocked for the
/// whole window by an acknowledged latch; meanwhile the real engine runtime must keep
/// logging and keep the real children's heartbeat going. Counts, not wall-clock gaps, gate.
#[tokio::test]
async fn t1_engine_stderr_does_not_stall_real_child_heartbeat() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    // Exclusive: no sibling process test forks during the window. Not a retry; the counts
    // below do not rely on it for timing.
    let _fork = crate::FORK_GUARD.write().await;
    let r = Rig::start();
    fs::write(r.root.join("ping-log"), "").unwrap();
    fs::write(r.root.join("pong-paint-seq"), "").unwrap();
    r.manager.add(r.spec("1")).await.unwrap();
    let pid = output_pid(&r);
    let sink = Arc::new(HeldSink::default());
    let _release = ReleaseOnDrop(sink.clone());
    let watchdog = {
        let sink = sink.clone();
        std::thread::spawn(move || {
            if !sink.wait_until(T1_WATCHDOG, |s| s.released) {
                sink.release(true);
            }
        })
    };
    let emitted = Arc::new(AtomicU64::new(0));
    let returned = Arc::new(AtomicU64::new(0));
    // Only this runtime's thread gets this subscriber; no global test interference. The
    // current-thread runtime polls every child heartbeat task and the supervisor on this
    // same thread, so a stderr write that blocks here stops all of them.
    let subscriber = tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(
                    crate::logging::StderrMakeWriter::new(Box::new(HeldWriter(sink.clone())))
                        .unwrap(),
                ),
        )
        .with(ReturnedFromStderr(returned.clone()));
    let default = tracing::subscriber::set_default(subscriber);
    let (verdict_tx, verdict_rx) = tokio::sync::oneshot::channel();
    let observer = {
        let probe = HeldProbe {
            sink: sink.clone(),
            health: r.health.clone(),
            pings: r.root.join(format!("pings-{pid}.txt")),
            emitted: emitted.clone(),
            returned: returned.clone(),
        };
        std::thread::spawn(move || {
            let _ = verdict_tx.send(observe_held_window(probe));
        })
    };
    let emitter = {
        let emitted = emitted.clone();
        tokio::spawn(async move {
            loop {
                tracing::info!("T1 engine-runtime log while the stderr sink is held");
                emitted.fetch_add(1, Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
    };
    let verdict = tokio::time::timeout(T1_WATCHDOG + Duration::from_secs(10), verdict_rx).await;
    emitter.abort();
    drop(default);
    sink.release(false);
    let restarts_after = output_restarts(&r);
    r.stop().await;
    join_within("watchdog", watchdog, Duration::from_secs(5)).await;
    let forced = sink.snapshot().forced;
    assert!(
        !forced,
        "T1 watchdog force-released the held stderr sink after {T1_WATCHDOG:?}: the measured window never completed (a failure, never a pass)"
    );
    let w = verdict
        .expect("T1 observer did not report")
        .expect("T1 observer thread ended without a verdict")
        .unwrap_or_else(|e| panic!("{e}"));
    join_within("observer", observer, Duration::from_secs(5)).await;
    println!(
        "T1 held {:?}: {} engine-runtime log calls returned, {} events through the stderr layer, {} output Ping receipts, {} renderer Ping->Pong round trips, new K4/K6 {}, output restarts {} (floor {T1_PROGRESS_FLOOR} each); sink {:?} -> {:?}",
        w.window,
        w.emitted,
        w.returned_from_stderr,
        w.output_pings,
        w.renderer_round_trips,
        w.new_alarms,
        w.restarts,
        w.start,
        w.end
    );
    println!(
        "T1 NON-GATING diagnostic (host scheduling + IPC + receipt I/O, not an oracle): max in-window output Ping receipt gap {:?}",
        w.max_receipt_gap
    );
    assert!(
        w.window >= T1_HELD_WINDOW,
        "T1 held window shorter than {T1_HELD_WINDOW:?}: {:?}",
        w.window
    );
    assert!(
        w.start.held
            && w.end.held
            && !w.end.released
            && w.end.writes_completed == w.start.writes_completed,
        "T1 stderr sink was not held for the whole window: {:?} -> {:?}",
        w.start,
        w.end
    );
    let floor = T1_PROGRESS_FLOOR;
    assert!(
        w.emitted >= floor
            && w.returned_from_stderr >= floor
            && w.output_pings >= floor
            && w.renderer_round_trips >= floor,
        "heartbeat/tracing made no progress while the stderr writer was held: {} log calls returned, {} events through the stderr layer, {} output Ping receipts, {} renderer round trips (floor {floor} each)",
        w.emitted,
        w.returned_from_stderr,
        w.output_pings,
        w.renderer_round_trips
    );
    assert_eq!(
        (w.new_alarms, w.restarts),
        (0, 0),
        "K4/K6 or an output restart while the stderr writer was held"
    );
    assert_eq!(restarts_after, 0, "healthy child must not trigger K6");
}

/// Real time for T9's real child and real IPC; never runtime time.
async fn real_sleep(d: Duration) {
    tokio::task::spawn_blocking(move || std::thread::sleep(d))
        .await
        .unwrap();
}

/// Waits (real time, bounded) for `expected` receipts, then confirms that no further Ping
/// arrives while runtime time stands still.
async fn expect_pings(path: &std::path::Path, expected: usize, why: &str) {
    let at = Instant::now();
    while ping_receipts(path).len() < expected && at.elapsed() < Duration::from_secs(5) {
        real_sleep(Duration::from_millis(5)).await;
    }
    real_sleep(Duration::from_millis(300)).await;
    let got = ping_receipts(path).len();
    assert_eq!(
        got, expected,
        "heartbeat cadence: {why}: {got} Ping(s) received, expected {expected}"
    );
}

/// T9 (review F2 item 5): the heartbeat cadence policy under controlled time, separate from
/// T1's uncontrolled receipts. Real `children::launch` heartbeat task and real fake child;
/// only Tokio time is paused. A running `spawn_blocking` task inhibits the paused clock's
/// auto-advance (tokio test-util), so runtime time moves only through `advance` here, and a
/// Ping can only fall due when this test says so. Interval written out: 100 ms.
#[tokio::test(start_paused = true)]
async fn t9_heartbeat_pings_every_100ms_of_runtime_time_without_backlog_burst() {
    let _fork = crate::FORK_GUARD.read().await;
    let (hold_tx, hold_rx) = std::sync::mpsc::channel::<()>();
    let hold = tokio::task::spawn_blocking(move || {
        let _ = hold_rx.recv_timeout(Duration::from_secs(120));
    });
    let root = std::env::temp_dir().join(format!("c0-t9-{}", crate::new_token()));
    fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(super::fake_wrapper(), root.join("output")).unwrap();
    fs::write(root.join("ping-log"), "").unwrap();
    let slot = std::sync::Arc::new(std::sync::RwLock::new(
        crate::health::ChildHealth::starting(),
    ));
    let child = crate::children::launch(
        crate::children::Launch {
            kind: crate::children::Kind::Output,
            exe: root.join("output"),
            args: vec![],
            output_format: None,
            env_remove: vec![],
            monitor: None,
        },
        slot,
    )
    .await
    .expect("fake output launch");
    let pings = root.join(format!("pings-{}.txt", child.pid.unwrap()));
    // The interval's first tick is immediate: one Ping at launch, then none until runtime
    // time moves.
    expect_pings(&pings, 1, "one Ping at launch").await;
    for (advance_ms, expected, why) in [
        (99, 1, "no Ping before 100 ms of runtime time"),
        (1, 2, "second Ping at exactly 100 ms"),
        (100, 3, "one Ping per 100 ms"),
        (100, 4, "one Ping per 100 ms"),
        (100, 5, "one Ping per 100 ms"),
        // The heartbeat task saw no runtime time for 1050 ms (ten ticks missed): one late
        // Ping, never a backlog burst of the missed ticks.
        (1050, 6, "one late Ping after a 1050 ms stall, no burst"),
        // The next Ping is 100 ms after the late one, not on the original 100 ms grid
        // (that slot would be 50 ms later).
        (99, 6, "no Ping before 100 ms after the late one"),
        (1, 7, "next Ping 100 ms after the late one"),
    ] {
        tokio::time::advance(Duration::from_millis(advance_ms)).await;
        expect_pings(&pings, expected, why).await;
    }
    child.kill().await.unwrap();
    child.wait_exit().await;
    drop(hold_tx);
    hold.await.unwrap();
    fs::remove_dir_all(&root).unwrap();
}
