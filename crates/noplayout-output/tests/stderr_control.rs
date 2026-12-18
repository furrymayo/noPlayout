//! T2: exercise the real output control loop with stderr behind a 600 ms sink.
use interprocess::local_socket::{ListenerOptions, prelude::*};
use noplayout_proto::{self as proto, Down, Up};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

#[test]
fn t2_real_output_pongs_with_blocked_stderr() {
    // Warm first exec with no timing bound. The timed loop starts after Hello + first Pong.
    Command::new(env!("CARGO_BIN_EXE_noplayout-output"))
        .output()
        .unwrap();
    let name = format!("noplayout-stderr-{}.sock", std::process::id());
    let listener = ListenerOptions::new()
        .name(proto::socket_name(&name).unwrap())
        .create_sync()
        .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_noplayout-output"))
        .args(["--channel", "stderr-test"])
        .env(proto::ENV_IPC_NAME, &name)
        .env(proto::ENV_IPC_TOKEN, "stderr-test")
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let drain = std::thread::spawn(move || {
        let mut buf = [0; 4096];
        loop {
            std::thread::sleep(Duration::from_millis(600));
            if stderr.read(&mut buf).unwrap_or(0) == 0 {
                break;
            }
        }
    });
    let stream = Arc::new(listener.accept().unwrap());
    let rx_stream = stream.clone();
    let (pong_tx, pong_rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        while let Ok(up) = proto::read_frame::<_, Up>(&mut &*rx_stream) {
            if let Up::Pong(p) = up
                && pong_tx.send(p.seq).is_err()
            {
                break;
            }
        }
    });
    proto::write_frame(&mut &*stream, &Down::Ping { seq: 0 }).unwrap();
    assert_eq!(pong_rx.recv_timeout(Duration::from_secs(10)).unwrap(), 0);
    let start = Instant::now();
    let mut max_gap = Duration::ZERO;
    let mut previous = Instant::now();
    let (result_tx, result_rx) = mpsc::channel();
    let send = std::thread::spawn(move || {
        // This is the fake engine, not the product timing path. Both std sleep and
        // Tokio waits were coalesced to >200 ms on macOS CI despite <6 ms send and
        // Pong phases. Keep this bounded (3 s) driver awake so its injected cadence
        // does not masquerade as an output logging stall. The sink still blocks
        // 600 ms; all 1400 messages, the Pong wait and 200 ms interval bar remain.
        let mut seq = 0;
        let mut max_flood = Duration::ZERO;
        let mut max_pong = Duration::ZERO;
        loop {
            seq += 1;
            let tick = Instant::now();
            if seq > 1 {
                max_gap = max_gap.max(tick - previous);
            }
            previous = tick;
            // More than a pipe buffer per round: an eprintln control regresses reliably,
            // whereas the bounded logger drops overflow rather than stalling a Pong.
            for _ in 0..1400 {
                if proto::write_frame(&mut &*stream, &Down::Role { active: false }).is_err() {
                    return;
                }
            }
            max_flood = max_flood.max(tick.elapsed());
            let ping_at = Instant::now();
            if proto::write_frame(&mut &*stream, &Down::Ping { seq }).is_err() {
                return;
            }
            if pong_rx.recv_timeout(Duration::from_millis(200)) != Ok(seq) {
                let _ = result_tx.send(Err(format!(
                    "Pong delayed by synchronous stderr (seq {seq})"
                )));
                return;
            }
            max_pong = max_pong.max(ping_at.elapsed());
            if start.elapsed() >= Duration::from_secs(3) {
                let _ = result_tx.send(Ok((seq, max_gap, max_flood, max_pong)));
                return;
            }
            while tick.elapsed() < Duration::from_millis(100) {
                std::hint::spin_loop();
            }
        }
    });
    // Also bounds a synchronous control loop stuck before it reaches the Ping.
    let result = result_rx.recv_timeout(Duration::from_secs(8));
    child.kill().ok();
    child.wait().unwrap();
    send.join().unwrap();
    reader.join().unwrap();
    drain.join().unwrap();
    let (pings, gap, flood, pong) = result
        .expect("control loop blocked on stderr")
        .expect("Pong within 200 ms");
    println!(
        "T2: {pings} Pings, max start interval {gap:?}, max flood send {flood:?}, max Pong round trip {pong:?}, duration {:?}, sink delay 600 ms",
        start.elapsed()
    );
    assert!(
        gap < Duration::from_millis(200),
        "Ping start-to-start {gap:?}"
    );
}
