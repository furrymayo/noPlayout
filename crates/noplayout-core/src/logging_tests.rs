use super::*;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

struct Blocked {
    entered: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
    first: bool,
}
impl Write for Blocked {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.first {
            self.first = false;
            self.entered.send(()).unwrap();
            self.release.recv().unwrap();
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
#[derive(Clone, Default)]
struct FileLog(Arc<Mutex<Vec<u8>>>);
impl Write for FileLog {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn file_loss_report_is_cumulative_changed_only_and_at_most_once_per_second() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let writer = LossyStderr::new(Box::new(Blocked {
        entered: entered_tx,
        release: release_rx,
        first: true,
    }))
    .unwrap();
    writer.line("first".into());
    entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    for _ in 0..noplayout_proto::stderr::CAPACITY + 37 {
        writer.line("flood".into());
    }
    let file = FileLog::default();
    let reporter = tokio::spawn(report_stderr_loss(writer.clone(), file.clone()));
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(999)).await;
    tokio::task::yield_now().await;
    assert!(file.0.lock().unwrap().is_empty());
    tokio::time::advance(Duration::from_millis(1)).await;
    tokio::task::yield_now().await;
    assert_eq!(
        &*file.0.lock().unwrap(),
        b"noplayout: 37 stderr log line(s) dropped (cumulative)\n"
    );
    for _ in 0..19 {
        writer.line("flood".into());
    }
    tokio::time::advance(Duration::from_millis(999)).await;
    tokio::task::yield_now().await;
    assert_eq!(
        file.0
            .lock()
            .unwrap()
            .iter()
            .filter(|b| **b == b'\n')
            .count(),
        1
    );
    tokio::time::advance(Duration::from_millis(1)).await;
    tokio::task::yield_now().await;
    assert_eq!(&*file.0.lock().unwrap(), b"noplayout: 37 stderr log line(s) dropped (cumulative)\nnoplayout: 56 stderr log line(s) dropped (cumulative)\n");
    tokio::time::advance(Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    assert_eq!(
        file.0
            .lock()
            .unwrap()
            .iter()
            .filter(|b| **b == b'\n')
            .count(),
        2,
        "unchanged total is not repeated"
    );
    reporter.abort();
    release_tx.send(()).unwrap();
}
