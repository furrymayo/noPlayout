//! Owned D15 single-flight, deadline and publication execution.
use super::{ExportError, ExportOutcome};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, AtomicU8, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

#[derive(Clone, Default, Debug)]
pub(crate) struct Flight(Arc<AtomicBool>);
#[derive(Debug)]
pub(crate) struct Permit(Arc<AtomicBool>);
impl Drop for Permit {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
impl Flight {
    pub(crate) fn acquire(&self) -> Result<Permit, ExportError> {
        self.0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Permit(self.0.clone()))
            .map_err(|_| ExportError::new("busy"))
    }
    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}
pub(crate) fn flight() -> &'static Flight {
    static VALUE: OnceLock<Flight> = OnceLock::new();
    VALUE.get_or_init(Flight::default)
}

// Mirror the owned NSApplication::run lifetime: Ready -> Exit, accessed and
// rechecked in the main-thread parent-obtaining closure. See ADR0159 D15 proof.
static APP_RUNNING: AtomicBool = AtomicBool::new(false);
pub(crate) fn app_running(value: bool) {
    APP_RUNNING.store(value, Ordering::Release);
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn is_app_running() -> bool {
    APP_RUNNING.load(Ordering::Acquire)
}
pub(crate) fn folder_export_supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}
#[cfg(any(target_os = "macos", target_os = "windows", test))]
pub(crate) struct ParentStatus {
    pub running: bool,
    pub present: bool,
    pub live: bool,
}
#[cfg(any(target_os = "macos", target_os = "windows", test))]
pub(crate) fn validate_parent(status: ParentStatus) -> Result<(), ExportError> {
    if status.running && status.present && status.live {
        Ok(())
    } else {
        Err(ExportError::new("pickerParent"))
    }
}
#[cfg(any(target_os = "macos", target_os = "windows", test))]
pub(crate) fn with_parent<P, R>(
    obtain: impl FnOnce() -> Result<P, ExportError>,
    open: impl FnOnce(P) -> R,
) -> Result<R, ExportError> {
    obtain().map(open)
}

const RUNNING: u8 = 0;
const PUBLISHING: u8 = 1;
const ABANDONED: u8 = 2;
pub(crate) struct Job {
    state: AtomicU8,
    deadline: Instant,
}
impl Job {
    #[cfg(test)]
    fn new(budget: Duration) -> Self {
        Self {
            state: AtomicU8::new(RUNNING),
            deadline: Instant::now() + budget,
        }
    }
    fn abandon(&self) -> bool {
        self.state
            .compare_exchange(RUNNING, ABANDONED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    pub(super) fn running(&self) -> Result<(), ExportError> {
        if self.state.load(Ordering::Acquire) == ABANDONED {
            return Err(ExportError::new("timeout"));
        }
        if Instant::now() >= self.deadline {
            self.abandon();
            return Err(ExportError::new("timeout"));
        }
        Ok(())
    }
    pub(super) fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
    fn claim_publication(&self) -> Result<(), ExportError> {
        self.running()?;
        self.state
            .compare_exchange(RUNNING, PUBLISHING, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| ExportError::new("timeout"))
    }
}
pub(crate) fn write_budget(bytes: usize) -> Duration {
    Duration::from_secs(60 + (bytes as u64).div_ceil(8 * 1024 * 1024))
}

/// Caller waits only for the deadline; the worker OWNS the permit until actual
/// completion (including staging Drop). Abandoning never releases single-flight.
#[cfg(test)]
fn run_selected(
    parent: Option<PathBuf>,
    permit: Permit,
    budget: Duration,
    work: impl FnOnce(Arc<Job>, PathBuf) -> Result<ExportOutcome, ExportError> + Send + 'static,
) -> Result<ExportOutcome, ExportError> {
    run_operation("export", parent, permit, budget, work)
}
pub(crate) async fn dispatch(
    operation: &'static str,
    parent: Option<PathBuf>,
    permit: Permit,
    budget: Duration,
    work: impl FnOnce(Arc<Job>, PathBuf) -> Result<ExportOutcome, ExportError> + Send + 'static,
) -> Result<ExportOutcome, ExportError> {
    let deadline = Instant::now() + budget;
    let (tx, mut rx) = tauri::async_runtime::channel(1);
    // Neither the monitor nor the parent-panel handoff queues behind Tauri's
    // shared blocking pool. Capture the deadline before starting our own monitor.
    std::thread::Builder::new()
        .name("native-operation-deadline".into())
        .spawn(move || {
            let result = run_operation_until(operation, parent, permit, deadline, work);
            let _ = tx.try_send(result);
        })
        .map_err(|_| ExportError::new("unavailable"))?;
    rx.recv()
        .await
        .ok_or_else(|| ExportError::new("unavailable"))?
}
#[cfg(test)]
fn run_operation(
    operation: &'static str,
    parent: Option<PathBuf>,
    permit: Permit,
    budget: Duration,
    work: impl FnOnce(Arc<Job>, PathBuf) -> Result<ExportOutcome, ExportError> + Send + 'static,
) -> Result<ExportOutcome, ExportError> {
    run_operation_until(operation, parent, permit, Instant::now() + budget, work)
}
fn run_operation_until(
    operation: &'static str,
    parent: Option<PathBuf>,
    permit: Permit,
    deadline: Instant,
    work: impl FnOnce(Arc<Job>, PathBuf) -> Result<ExportOutcome, ExportError> + Send + 'static,
) -> Result<ExportOutcome, ExportError> {
    let Some(parent) = parent else {
        return Ok(ExportOutcome::Cancelled);
    };
    let job = Arc::new(Job {
        state: AtomicU8::new(RUNNING),
        deadline,
    });
    let worker_job = job.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("native-export-write".into())
        .spawn(move || {
            let _permit = permit;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                work(worker_job.clone(), parent)
            }))
            .unwrap_or_else(|_| Err(ExportError::new("write")));
            if worker_job.state.load(Ordering::Acquire) == ABANDONED {
                log(operation, "cleanupFinished", None);
            }
            let outcome = result.as_ref().err().map(|error| error.code);
            if tx.send(result).is_err() && worker_job.state.load(Ordering::Acquire) == PUBLISHING {
                log(operation, "finishedAfterDeadline", outcome);
            }
        })
        .map_err(|_| ExportError::new("write"))?;
    match rx.recv_timeout(job.deadline.saturating_duration_since(Instant::now())) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(ExportError::new("write")),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            // Once Publishing won, we cannot honestly promise nothing was saved.
            // End the UI wait loudly, but retain the worker-owned guard.
            let abandoned = job.abandon() || job.state.load(Ordering::Acquire) == ABANDONED;
            Err(ExportError::new(if abandoned {
                "timeout"
            } else {
                "finishing"
            }))
        }
    }
}

pub(crate) fn materialize_with(
    job: &Job,
    parent: &Path,
    name: &str,
    zip: bool,
    expected: usize,
    fetch: impl FnOnce() -> Result<Vec<u8>, ExportError>,
    before_write: impl FnOnce(&Path) -> Result<(), ExportError>,
) -> Result<ExportOutcome, ExportError> {
    job.running()?;
    let parent = parent
        .canonicalize()
        .map_err(|_| ExportError::new("write"))?;
    job.running()?;
    let target = super::target_path(&parent, name, zip)?;
    super::refuse_existing(&target)?;
    let bytes = fetch()?;
    job.running()?;
    if bytes.len() != expected {
        return Err(ExportError::new("download"));
    }
    let path = parent.join(format!(".noplayout-export-{}", noplayout_core::new_token()));
    super::new_dir(&path).map_err(|_| ExportError::new("write"))?;
    let stage = super::Stage {
        path,
        directory: true,
    };
    before_write(&stage.path)?;
    job.running()?;
    let result = super::write_package_with(&stage.path, name, zip, &bytes, |from, _| {
        job.claim_publication()
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "export abandoned"))?;
        super::rename_no_replace(from, &target)
    });
    if result.is_err() {
        if job.state.load(Ordering::Acquire) == ABANDONED {
            return Err(ExportError::new("timeout"));
        }
        super::refuse_existing(&target)?;
    }
    result.map(|()| ExportOutcome::Written)
}

pub(crate) fn log(operation: &str, event: &str, code: Option<&str>) {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    eprintln!("{}", log_line(operation, event, code, home.as_deref()));
}
fn log_line(operation: &str, event: &str, code: Option<&str>, home: Option<&Path>) -> String {
    let line = format!(
        "noplayout-app: native {operation} {event} cause={}",
        code.unwrap_or("none")
    );
    noplayout_core::diagnostics::redact_text(&line, &[], home)
}
pub(crate) fn log_result(operation: &str, result: &Result<ExportOutcome, ExportError>) {
    match result {
        Ok(ExportOutcome::Cancelled) => log(operation, "cancelled", None),
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        Ok(ExportOutcome::Dismissed) => log(operation, "dismissed", None),
        Ok(ExportOutcome::Written) => log(operation, "finished", None),
        Err(error) => {
            let cause = match error.stage {
                Some(stage) => format!(
                    "{} stage={} code={}",
                    error.code,
                    stage,
                    error
                        .platform_code
                        .map(|code| format!("0x{:08X}", code as u32))
                        .unwrap_or_else(|| "none".into())
                ),
                None => error.code.into(),
            };
            log(operation, "failed", Some(&cause));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier, mpsc};
    use std::time::{Duration, Instant};
    fn root() -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("np-native-d15-{}", noplayout_core::new_token()));
        std::fs::create_dir(&p).unwrap();
        p
    }
    fn zip() -> Vec<u8> {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("fixture.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"fixture").unwrap();
        z.finish().unwrap().into_inner()
    }
    #[test]
    fn absent_dead_or_not_running_parent_never_reaches_rfd_boundary() {
        for status in [
            ParentStatus {
                running: false,
                present: true,
                live: true,
            },
            ParentStatus {
                running: true,
                present: false,
                live: false,
            },
            ParentStatus {
                running: true,
                present: true,
                live: false,
            },
        ] {
            let result = with_parent(
                || validate_parent(status),
                |()| panic!("rfd called without its precondition"),
            );
            assert_eq!(result.unwrap_err().code, "pickerParent");
        }
        assert_eq!(
            with_parent(
                || validate_parent(ParentStatus {
                    running: true,
                    present: true,
                    live: true
                })
                .map(|()| 7),
                |parent| parent + 1
            )
            .unwrap(),
            8
        );
    }
    #[test]
    fn async_dispatch_waits_without_a_shared_blocking_executor() {
        use std::{
            future::Future,
            task::{Context, Poll, Waker},
        };
        let parent = root();
        let output = parent.clone();
        let flight = Flight::default();
        let permit = flight.acquire().unwrap();
        let (release, wait) = mpsc::channel();
        let (done, ended) = mpsc::channel();
        let mut future = std::pin::pin!(dispatch(
            "export",
            Some(output),
            permit,
            Duration::from_millis(500),
            move |job, _| {
                wait.recv().unwrap();
                let result = job.running().map(|()| ExportOutcome::Written);
                done.send(()).unwrap();
                result
            }
        ));
        let mut context = Context::from_waker(Waker::noop());
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(result) => {
                    assert_eq!(result.unwrap_err().code, "timeout");
                    break;
                }
                Poll::Pending => {
                    assert!(Instant::now() < deadline);
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
        assert!(flight.is_busy());
        release.send(()).unwrap();
        ended.recv_timeout(Duration::from_secs(2)).unwrap();
        std::fs::remove_dir_all(parent).unwrap();
    }
    #[test]
    fn selected_none_is_cancel_without_fetch_or_filesystem_effect() {
        let parent = root();
        let flight = Flight::default();
        let permit = flight.acquire().unwrap();
        let result = run_selected(None, permit, Duration::from_millis(20), |_, _| {
            panic!("Cancel started a worker")
        });
        assert_eq!(result.unwrap(), super::super::ExportOutcome::Cancelled);
        assert!(!flight.is_busy());
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0);
        std::fs::remove_dir_all(parent).unwrap();
    }
    #[test]
    fn selected_folder_pipeline_publishes_both_modes_and_removes_staging() {
        for zip_mode in [false, true] {
            let parent = root();
            let bytes = zip();
            assert_eq!(
                materialize_with(
                    &Job::new(Duration::from_secs(10)),
                    &parent,
                    "fixture",
                    zip_mode,
                    bytes.len(),
                    || Ok(bytes.clone()),
                    |_| Ok(())
                )
                .unwrap(),
                ExportOutcome::Written
            );
            if zip_mode {
                assert_eq!(std::fs::read(parent.join("fixture.zip")).unwrap(), bytes);
            } else {
                assert_eq!(
                    std::fs::read(parent.join("fixture/fixture.txt")).unwrap(),
                    b"fixture"
                );
            }
            assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 1);
            std::fs::remove_dir_all(parent).unwrap();
        }
    }
    #[test]
    fn slow_fetch_times_out_without_publication_and_holds_single_flight_until_exit() {
        let parent = root();
        let output = parent.clone();
        let bytes = zip();
        let expected = bytes.len();
        let flight = Flight::default();
        let (release, wait) = mpsc::channel();
        let (done, ended) = mpsc::channel();
        let permit = flight.acquire().unwrap();
        let before = Instant::now();
        let result = run_selected(
            Some(output),
            permit,
            Duration::from_millis(500),
            move |job, parent| {
                let result = materialize_with(
                    &job,
                    &parent,
                    "fixture",
                    false,
                    expected,
                    || {
                        wait.recv().unwrap();
                        Ok(bytes)
                    },
                    |_| Ok(()),
                );
                done.send(()).unwrap();
                result
            },
        );
        assert_eq!(result.unwrap_err().code, "timeout");
        assert!(before.elapsed() < Duration::from_secs(2));
        assert_eq!(flight.acquire().unwrap_err().code, "busy");
        assert!(!parent.join("fixture").exists());
        release.send(()).unwrap();
        ended.recv_timeout(Duration::from_secs(2)).unwrap();
        for _ in 0..100 {
            if !flight.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!flight.is_busy());
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0);
        std::fs::remove_dir_all(parent).unwrap();
    }
    #[test]
    fn slow_writer_is_abandoned_immediately_then_cleans_stage_before_releasing_guard() {
        let parent = root();
        let output = parent.clone();
        let bytes = zip();
        let expected = bytes.len();
        let flight = Flight::default();
        let (entered, inside) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (done, ended) = mpsc::channel();
        let permit = flight.acquire().unwrap();
        let runner = std::thread::spawn(move || {
            run_selected(
                Some(output),
                permit,
                Duration::from_millis(500),
                move |job, parent| {
                    let result = materialize_with(
                        &job,
                        &parent,
                        "fixture",
                        false,
                        expected,
                        || Ok(bytes),
                        |stage| {
                            std::fs::write(stage.join("slow-partial"), b"partial").unwrap();
                            entered.send(()).unwrap();
                            wait.recv().unwrap();
                            Ok(())
                        },
                    );
                    done.send(()).unwrap();
                    result
                },
            )
        });
        inside.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(runner.join().unwrap().unwrap_err().code, "timeout");
        assert!(!parent.join("fixture").exists());
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 1);
        assert_eq!(flight.acquire().unwrap_err().code, "busy");
        release.send(()).unwrap();
        ended.recv_timeout(Duration::from_secs(2)).unwrap();
        for _ in 0..100 {
            if !flight.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!flight.is_busy());
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0);
        std::fs::remove_dir_all(parent).unwrap();
    }
    #[test]
    fn publication_and_abandonment_have_exactly_one_atomic_winner() {
        for _ in 0..200 {
            let job = Arc::new(Job::new(Duration::from_secs(3600)));
            let barrier = Arc::new(Barrier::new(3));
            let a = job.clone();
            let b = barrier.clone();
            let publisher = std::thread::spawn(move || {
                b.wait();
                a.claim_publication().is_ok()
            });
            let a = job.clone();
            let b = barrier.clone();
            let deadline = std::thread::spawn(move || {
                b.wait();
                a.abandon()
            });
            barrier.wait();
            let published = publisher.join().unwrap();
            let abandoned = deadline.join().unwrap();
            assert_ne!(published, abandoned);
        }
    }
    #[test]
    fn exists_refuses_before_fetch_and_never_changes_the_existing_output() {
        let parent = root();
        std::fs::create_dir(parent.join("fixture")).unwrap();
        let job = Job::new(Duration::from_secs(1));
        let error = materialize_with(
            &job,
            &parent,
            "fixture",
            false,
            1,
            || panic!("existing target fetched"),
            |_| Ok(()),
        )
        .unwrap_err();
        assert_eq!(error.code, "exists");
        assert_eq!(error.target.as_deref(), Some("fixture"));
        assert_eq!(
            std::fs::read_dir(parent.join("fixture")).unwrap().count(),
            0
        );
        std::fs::remove_dir_all(parent).unwrap();
    }
    #[test]
    fn late_publication_claim_is_refused_even_if_the_monitor_has_not_run() {
        let job = Job::new(Duration::ZERO);
        assert_eq!(job.claim_publication().unwrap_err().code, "timeout");
    }
    #[test]
    fn already_abandoned_worker_reports_timeout_not_possible_publication() {
        let flight = Flight::default();
        let permit = flight.acquire().unwrap();
        let (release, wait) = mpsc::channel();
        let (done, ended) = mpsc::channel();
        let error = run_selected(
            Some(PathBuf::from("unused")),
            permit,
            Duration::from_millis(500),
            move |job, _| {
                assert!(job.abandon());
                wait.recv().unwrap();
                done.send(()).unwrap();
                Err(ExportError::new("timeout"))
            },
        )
        .unwrap_err();
        release.send(()).unwrap();
        ended.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(error.code, "timeout");
    }
    #[test]
    fn a_publication_winner_is_not_misreported_as_nothing_written() {
        let flight = Flight::default();
        let permit = flight.acquire().unwrap();
        let (release, wait) = mpsc::channel();
        let (done, ended) = mpsc::channel();
        let error = run_selected(
            Some(PathBuf::from("unused")),
            permit,
            Duration::from_millis(500),
            move |job, _| {
                job.claim_publication()?;
                wait.recv().unwrap();
                done.send(()).unwrap();
                Ok(ExportOutcome::Written)
            },
        )
        .unwrap_err();
        assert_eq!(error.code, "finishing");
        assert!(flight.is_busy());
        release.send(()).unwrap();
        ended.recv_timeout(Duration::from_secs(2)).unwrap();
    }
    #[test]
    fn fetch_and_write_failures_are_named_and_leave_no_staging_or_output() {
        let root = root();
        let bytes = zip();
        let expected = bytes.len();
        let error = materialize_with(
            &Job::new(Duration::from_secs(2)),
            &root,
            "fixture",
            false,
            expected,
            || Err(ExportError::new("download")),
            |_| Ok(()),
        )
        .unwrap_err();
        assert_eq!(error.code, "download");
        let error = materialize_with(
            &Job::new(Duration::from_secs(2)),
            &root,
            "fixture",
            false,
            expected,
            || Ok(bytes),
            |stage| {
                std::fs::write(stage.join("partial"), b"partial").unwrap();
                Err(ExportError::new("write"))
            },
        )
        .unwrap_err();
        assert_eq!(error.code, "write");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn home_paths_are_redacted_by_the_actual_app_log_formatter() {
        let line = log_line(
            "export",
            "failed",
            Some("/Users/native-fixture/private"),
            Some(Path::new("/Users/native-fixture")),
        );
        assert!(!line.contains("/Users/native-fixture"));
        assert!(line.contains("~/private"));
        assert!(line.contains("native export failed"));
    }
    #[test]
    fn platform_gate_and_size_budget_are_explicit() {
        assert_eq!(
            folder_export_supported(),
            cfg!(any(target_os = "macos", target_os = "windows"))
        );
        assert_eq!(write_budget(0), Duration::from_secs(60));
        assert_eq!(write_budget(8 * 1024 * 1024), Duration::from_secs(61));
        assert_eq!(write_budget(8 * 1024 * 1024 + 1), Duration::from_secs(62));
    }
}
