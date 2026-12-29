//! Process-local stderr transport, shared by the engine and both child kinds.
use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, TryRecvError, TrySendError};
use std::sync::{Arc, OnceLock};

/// Maximum number of queued lines (the writer may also own one line).
pub const CAPACITY: usize = 1024;

/// Producers only format and try to enqueue; they never lock or write the sink. The
/// writer is deliberately detached: a blocked stderr must not hold process shutdown.
#[derive(Clone)]
pub struct LossyStderr {
    tx: mpsc::SyncSender<Vec<u8>>,
    dropped: Arc<AtomicU64>,
}

impl LossyStderr {
    /// Injectable sink, also used by the blocked-stderr regression tests.
    pub fn new(mut sink: Box<dyn Write + Send>) -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(CAPACITY);
        let dropped = Arc::new(AtomicU64::new(0));
        let count = dropped.clone();
        std::thread::Builder::new()
            .name("stderr-log".into())
            .spawn(move || {
                let mut reported = 0;
                while let Ok(mut line) = rx.recv() {
                    loop {
                        let _ = sink.write_all(&line);
                        match rx.try_recv() {
                            Ok(next) => line = next,
                            Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                        }
                    }
                    // A burst ends when the accepted queue has drained. Do not turn a full
                    // queue into one synchronous diagnostic for every lost line. Snapshot
                    // before writing so drops during a blocked indication are not forgotten.
                    let total = count.load(Ordering::Relaxed);
                    if total > reported {
                        let notice = format!(
                            "noplayout: {} stderr log line(s) dropped (stderr blocked)\n",
                            total - reported
                        );
                        let _ = sink.write_all(notice.as_bytes());
                        reported = total;
                    }
                }
            })?;
        Ok(Self { tx, dropped })
    }

    pub fn line(&self, mut line: String) {
        line.push('\n');
        self.record(line.into_bytes());
    }

    /// An already formatted record, including its original newline(s).
    pub fn record(&self, record: Vec<u8>) {
        for line in record.split_inclusive(|b| *b == b'\n') {
            if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) =
                self.tx.try_send(line.to_vec())
            {
                self.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// Cumulative lost lines; reporting never resets this counter.
    pub fn dropped_total(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

static STDERR: OnceLock<LossyStderr> = OnceLock::new();

/// One transport per process; startup may initialise it before any hot threads start.
pub fn global() -> &'static LossyStderr {
    STDERR.get_or_init(|| {
        LossyStderr::new(Box::new(io::stderr())).expect("cannot start stderr writer")
    })
}

/// Same whole-line text as eprintln, without producer-side stderr I/O.
#[macro_export]
macro_rules! stderr_line {
    ($($arg:tt)*) => { $crate::stderr::global().line(format!($($arg)*)) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Condvar, Mutex, mpsc};
    use std::time::{Duration, Instant};

    struct Blocked {
        gate: Arc<(Mutex<bool>, Condvar)>,
        entered: Option<mpsc::Sender<()>>,
        lines: mpsc::Sender<String>,
    }
    impl Write for Blocked {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if let Some(tx) = self.entered.take() {
                tx.send(()).unwrap();
            }
            let (lock, wake) = &*self.gate;
            let mut open = lock.lock().unwrap();
            while !*open {
                open = wake.wait(open).unwrap();
            }
            self.lines
                .send(String::from_utf8(bytes.to_vec()).unwrap())
                .unwrap();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn t3_bounded_loss_order_and_one_indication_per_burst() {
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let (entered_tx, entered_rx) = mpsc::channel();
        let (lines_tx, lines_rx) = mpsc::channel();
        let writer = LossyStderr::new(Box::new(Blocked {
            gate: gate.clone(),
            entered: Some(entered_tx),
            lines: lines_tx,
        }))
        .unwrap();
        let first = writer.clone();
        let started = std::thread::spawn(move || first.line("first".into()));
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let flood = writer.clone();
        let (done_tx, done_rx) = mpsc::channel();
        let producer = std::thread::spawn(move || {
            let at = Instant::now();
            for n in 0..CAPACITY + 37 {
                flood.line(format!("line-{n}"));
            }
            done_tx.send(at.elapsed()).unwrap();
        });
        let elapsed = done_rx.recv_timeout(Duration::from_millis(200));
        let drops = writer.dropped_total();
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        started.join().unwrap();
        producer.join().unwrap();
        assert!(elapsed.is_ok(), "producer blocked on stderr");
        assert!(elapsed.unwrap() < Duration::from_millis(200));
        assert_eq!(drops, 37, "exact overflow, excluding one in-flight line");
        let mut got = Vec::new();
        for _ in 0..CAPACITY + 2 {
            got.push(lines_rx.recv_timeout(Duration::from_secs(5)).unwrap());
        }
        assert_eq!(got[0], "first\n");
        for n in 0..CAPACITY {
            assert_eq!(got[n + 1], format!("line-{n}\n"));
        }
        assert_eq!(
            got[CAPACITY + 1],
            "noplayout: 37 stderr log line(s) dropped (stderr blocked)\n"
        );
        assert!(
            lines_rx.recv_timeout(Duration::from_millis(100)).is_err(),
            "one indication, not per dropped line"
        );
        writer.line("next-burst".into());
        assert_eq!(
            lines_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            "next-burst\n"
        );
        assert!(
            lines_rx.recv_timeout(Duration::from_millis(100)).is_err(),
            "old drops not repeated"
        );
        assert_eq!(
            writer.dropped_total(),
            37,
            "cumulative, not reset by the indication"
        );
    }
}
