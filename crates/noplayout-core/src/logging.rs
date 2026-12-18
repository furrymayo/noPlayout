//! Logging: stderr plus daily rolling files in `<data>/logs/` (IDEA §6: tracing +
//! tracing-appender).

use noplayout_proto::stderr::LossyStderr;
use std::io::{self, Write};
use std::path::Path;

/// Stderr layer's injectable writer factory. Each formatted event is one record.
#[derive(Clone)]
pub struct StderrMakeWriter(LossyStderr);
impl StderrMakeWriter {
    pub fn new(sink: Box<dyn Write + Send>) -> io::Result<Self> {
        LossyStderr::new(sink).map(Self)
    }
}
pub struct StderrRecord {
    writer: StderrMakeWriter,
    bytes: Vec<u8>,
}
impl Write for StderrRecord {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Drop for StderrRecord {
    fn drop(&mut self) {
        self.writer.0.record(std::mem::take(&mut self.bytes));
    }
}
impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for StderrMakeWriter {
    type Writer = StderrRecord;
    fn make_writer(&'a self) -> Self::Writer {
        StderrRecord {
            writer: self.clone(),
            bytes: Vec::new(),
        }
    }
}
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::prelude::*;

/// Files kept before the oldest is deleted.
pub const MAX_LOG_FILES: usize = 14;

#[cfg(test)]
#[path = "logging_tests.rs"]
mod tests;

/// Install the global subscriber. Keep the returned guard alive for the life of the process,
/// or buffered lines are lost at exit. `RUST_LOG` overrides the default `info` level.
pub fn init(log_dir: &Path, file_prefix: &str) -> anyhow::Result<LogGuards> {
    std::fs::create_dir_all(log_dir)?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(file_prefix)
        .filename_suffix("log")
        .max_log_files(MAX_LOG_FILES)
        .build(log_dir)?;
    let (file_writer, guard) = tracing_appender::non_blocking(appender);
    let stderr = noplayout_proto::stderr::global().clone();
    let stderr_layer = StderrMakeWriter(stderr.clone());
    let loss_log = file_writer.clone();
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_writer(stderr_layer))
        .with(fmt::layer().with_ansi(false).with_writer(file_writer))
        .try_init()?;
    // File-only: reporting a stderr overflow must not feed back into stderr.
    let reporter = tokio::spawn(report_stderr_loss(stderr, loss_log));
    Ok(LogGuards {
        _file: guard,
        reporter,
    })
}

async fn report_stderr_loss(stderr: LossyStderr, mut file: impl Write) {
    let mut reported = 0;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let total = stderr.dropped_total();
        if total > reported {
            let line = format!("noplayout: {total} stderr log line(s) dropped (cumulative)\n");
            let _ = file.write_all(line.as_bytes());
            reported = total;
        }
    }
}

/// Keep the file worker and the file-only stderr loss reporter alive.
pub struct LogGuards {
    _file: WorkerGuard,
    reporter: tokio::task::JoinHandle<()>,
}
impl Drop for LogGuards {
    fn drop(&mut self) {
        self.reporter.abort();
    }
}
