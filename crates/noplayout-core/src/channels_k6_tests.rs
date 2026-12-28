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

struct SlowStderr;
impl std::io::Write for SlowStderr {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        std::thread::sleep(Duration::from_millis(600));
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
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

#[tokio::test]
async fn t1_engine_stderr_does_not_stall_real_child_heartbeat() {
    // Isolate the 200 ms timing proof from the full suite's other fake processes.
    // This does not retry or relax the heartbeat bound.
    let _fork = crate::FORK_GUARD.write().await;
    let r = Rig::start();
    fs::write(r.root.join("ping-log"), "").unwrap();
    r.manager.add(r.spec("1")).await.unwrap();
    let pid = output_pid(&r);
    // Only this runtime's thread gets this subscriber; no global test interference.
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(crate::logging::StderrMakeWriter::new(Box::new(SlowStderr)).unwrap()),
    );
    let default = tracing::subscriber::set_default(subscriber);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        tracing::info!("T1 engine runtime log while children answer every Ping");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    drop(default);
    let pings: Vec<u64> = fs::read_to_string(r.root.join(format!("pings-{pid}.txt")))
        .unwrap()
        .lines()
        .map(|s| s.parse().unwrap())
        .collect();
    let max_gap = pings
        .windows(2)
        .map(|w| Duration::from_nanos(w[1] - w[0]))
        .max()
        .unwrap();
    let restarts = output_restarts(&r);
    r.stop().await;
    println!(
        "T1: observed {} Pings over {:?}, max gap {:?}, output restarts {restarts}",
        pings.len(),
        start.elapsed(),
        max_gap
    );
    assert!(
        max_gap < Duration::from_millis(200),
        "Ping start-to-start interval {max_gap:?}"
    );
    assert_eq!(restarts, 0, "healthy child must not trigger K6");
}
