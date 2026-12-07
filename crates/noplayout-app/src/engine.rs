//! Ordinary startup and attachment (ADR 0136): the holder is a discovery hint, never
//! proof of identity. Match the spawned PID, or attach only after the lock refused our child.
use crate::wording;
use noplayout_core::{client, health::Health, paths, token};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

pub(super) type EngineState = Arc<Mutex<Engine>>;

const ENV_ENGINE: &str = "NOPLAYOUT_ENGINE";
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mode {
    Starting,
    Spawned,
    Attached,
    None,
}

// Intentionally no Debug: this IPC payload carries a credential for our own webview.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EngineStatus {
    pub mode: Mode,
    pub port: u16,
    pub health: Option<Health>,
    pub error: Option<String>,
    pub token: Option<String>,
    pub data_dir: PathBuf,
    pub token_path: PathBuf,
}
pub(super) struct Engine {
    pub mode: Mode,
    pub port: u16,
    pub child: Option<Child>,
    pub data: PathBuf,
    pub error: Option<String>,
}
impl Engine {
    pub fn status(&self, health: Option<Health>) -> EngineStatus {
        let token = token::read(&self.data).ok();
        // Discovery is re-read even after a failed start. A holder is only a hint until
        // Health identifies its PID; merely finding a file never claims an attachment.
        let holder = read_holder(&self.data);
        let port = holder.map_or(self.port, |h| h.port);
        let recovered = self.mode == Mode::None
            && health
                .as_ref()
                .is_some_and(|health| holder.is_some_and(|holder| holder.pid == health.engine.pid));
        let health = if self.mode == Mode::Starting || (self.mode == Mode::None && !recovered) {
            None
        } else {
            health
        };
        EngineStatus {
            mode: if recovered { Mode::Attached } else { self.mode },
            port,
            health,
            error: if self.mode == Mode::Starting {
                None
            } else {
                (if recovered { None } else { self.error.clone() })
                    .or_else(|| token.is_none().then(|| wording::TOKEN_UNAVAILABLE.into()))
            },
            token,
            data_dir: self.data.clone(),
            token_path: self.data.join(token::TOKEN_FILE),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Holder {
    pub pid: u32,
    pub port: u16,
}
pub(super) fn parse_holder(text: &str) -> Option<Holder> {
    let parts: Vec<_> = text.split_whitespace().collect();
    let ["pid", pid, "port", port] = parts.as_slice() else {
        return None;
    };
    if !pid.bytes().all(|b| b.is_ascii_digit()) || !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let holder = Holder {
        pid: pid.parse().ok()?,
        port: port.parse().ok()?,
    };
    (holder.pid != 0 && holder.port != 0).then_some(holder)
}
fn read_holder(data: &Path) -> Option<Holder> {
    parse_holder(&std::fs::read_to_string(data.join("engine.holder")).ok()?)
}
fn engine_exe() -> PathBuf {
    if let Some(p) = std::env::var_os(ENV_ENGINE) {
        return p.into();
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default()
        .join(format!("noplayout-engine{}", std::env::consts::EXE_SUFFIX))
}

pub(super) fn pending() -> Engine {
    let data = match paths::data_dir() {
        Ok(data) => data,
        Err(e) => {
            eprintln!("noplayout-app: data directory unavailable: {e}");
            return Engine {
                mode: Mode::None,
                port: 0,
                child: None,
                data: PathBuf::new(),
                error: Some(wording::DATA_UNAVAILABLE.into()),
            };
        }
    };
    Engine {
        mode: Mode::Starting,
        port: 0,
        child: None,
        data,
        error: None,
    }
}

fn start_at(exe: &Path, data: PathBuf, cancel: &AtomicBool) -> Engine {
    let mut engine = Engine {
        mode: Mode::None,
        port: 0,
        child: None,
        data,
        error: None,
    };
    // Never --port or a generated token: those selected the harness and bypassed settings.
    let mut child = match Command::new(exe)
        .env(paths::ENV_DATA_DIR, &engine.data)
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            eprintln!("noplayout-app: engine spawn failed: {e}");
            engine.error = Some(wording::ENGINE_START_FAILED.into());
            return engine;
        }
    };
    let mut attached = false;
    let pid = child.id();
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline && !cancel.load(Ordering::Acquire) {
        if !attached {
            match child.try_wait() {
                Ok(Some(status)) if status.code() == Some(3) => attached = true,
                Ok(Some(status)) => {
                    eprintln!("noplayout-app: engine exited before ready: {status}");
                    engine.error = Some(wording::ENGINE_START_FAILED.into());
                    return engine;
                }
                Err(e) => {
                    eprintln!("noplayout-app: could not inspect engine child: {e}");
                    let _ = child.kill();
                    let _ = child.wait();
                    engine.error = Some(wording::ENGINE_START_FAILED.into());
                    return engine;
                }
                Ok(None) => {}
            }
        }
        if let Some(holder) = read_holder(&engine.data)
            && (attached || holder.pid == pid)
            && let Ok(health) = client::get_health_with_token(
                holder.port,
                token::read(&engine.data).ok().as_deref(),
                Duration::from_millis(250),
            )
            && health.engine.pid == holder.pid
        {
            engine.port = holder.port;
            engine.mode = if attached {
                Mode::Attached
            } else {
                Mode::Spawned
            };
            engine.child = if attached { None } else { Some(child) };
            return engine;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if attached {
        engine.error = Some(wording::ENGINE_ATTACH_FAILED.into());
    } else {
        // No orphan on a startup failure: only the process we spawned may be stopped here.
        let _ = child.kill();
        let _ = child.wait();
        engine.error = Some(wording::ENGINE_NOT_READY.into());
    }
    engine
}

/// Runs only after the main window exists. Startup never owns the IPC-state lock while
/// spawning/polling; dropping the worker cancels and joins it before shell shutdown.
pub(super) struct BackgroundStartup {
    cancel: Arc<AtomicBool>,
    task: Option<std::thread::JoinHandle<()>>,
}
impl BackgroundStartup {
    pub fn start(state: EngineState) -> Option<Self> {
        let data = {
            let engine = state.lock().unwrap_or_else(|p| p.into_inner());
            if engine.error.is_some() {
                return None;
            }
            engine.data.clone()
        };
        Some(Self::start_with(state, move |cancel| {
            start_at(&engine_exe(), data, &cancel)
        }))
    }

    fn start_with(
        state: EngineState,
        start: impl FnOnce(Arc<AtomicBool>) -> Engine + Send + 'static,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        // Publish before spawning: even a child answering immediately is still ours to classify.
        state.lock().unwrap_or_else(|p| p.into_inner()).mode = Mode::Starting;
        let worker_cancel = cancel.clone();
        let task = std::thread::spawn(move || {
            let mut started = start(worker_cancel.clone());
            if let Some(error) = &started.error {
                eprintln!("noplayout-app: {error}");
            }
            let mut state = state.lock().unwrap_or_else(|p| p.into_inner());
            if worker_cancel.load(Ordering::Acquire) {
                drop(state);
                stop(&mut started);
            } else {
                *state = started;
            }
        });
        Self {
            cancel,
            task: Some(task),
        }
    }
}
impl Drop for BackgroundStartup {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

pub(super) fn stop(engine: &mut Engine) {
    let Some(mut child) = engine.child.take() else {
        return;
    };
    // No request is ever sent to a replacement process that reused the data directory.
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    let port = read_holder(&engine.data)
        .filter(|h| h.pid == child.id())
        .map_or(engine.port, |h| h.port);
    // Reread after rotation, rather than keeping an obsolete credential in shell state.
    if let Ok(token) = token::read(&engine.data)
        && client::post_shutdown(port, &token, Duration::from_secs(2)).is_err()
    {
        eprintln!("noplayout-app: engine shutdown request failed");
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("noplayout-app: engine did not stop within 15 s; killing owned child");
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
