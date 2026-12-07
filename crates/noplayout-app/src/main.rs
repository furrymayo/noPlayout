//! `noplayout-app`: the Tauri v2 desktop shell (D-001, E-003).
//!
//! On start it attaches to an engine already answering on the port, or spawns
//! `noplayout-engine` next to its own executable with a fresh launch token. The window shows the
//! engine's health (PLAN §7 M0 task 5). On exit it stops the engine only if it started it.
//
// TODO(M4): settings-driven port, Output Setup, real UI to Usopp's mockups. (STATUS.md)

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use noplayout_core::client;
use noplayout_core::health::Health;
use serde::Serialize;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{Manager, RunEvent};

/// Environment override for the engine executable.
const ENV_ENGINE: &str = "NOPLAYOUT_ENGINE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    /// This app started the engine and will stop it.
    Spawned,
    /// An engine was already answering; this app leaves it running.
    Attached,
    /// No engine is running and starting one failed.
    None,
}

#[derive(Debug, Clone, Serialize)]
struct EngineStatus {
    mode: Mode,
    port: u16,
    health: Option<Health>,
    error: Option<String>,
    /// The launch token for the engine's loopback UI routes (the monitor WebSocket, M2-D6);
    /// `None` when this app attached to an engine it did not start.
    token: Option<String>,
}

/// Hosts the UI may open in the system browser (UI.md §0.5: NDI's own download page and
/// `ndi.video`). Nothing else leaves the app this way.
const EXTERNAL_HOSTS: &[&str] = &["ndi.link", "ndi.video", "www.ndi.video"];

fn external_url_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    EXTERNAL_HOSTS.contains(&host)
}

/// Open an allow-listed `https://ndi.…` URL in the system browser (no opener plugin: the
/// workspace pins carry none, and the OS has a command for it).
#[tauri::command]
fn open_ndi_link(url: String) -> Result<(), String> {
    if !external_url_allowed(&url) {
        return Err(format!(
            "refusing to open {url}: only ndi.video links are opened"
        ));
    }
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(&url);
        c
    } else if cfg!(target_os = "windows") {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", "", &url]);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(&url);
        c
    };
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("could not open the browser: {e}"))
}

/// `POST /api/v1/outputs/ndi/check` ("Check again", UI.md §1.5) through the app, which holds
/// the launch token; the webview itself cannot post cross-origin to the engine.
#[tauri::command]
async fn ndi_check_again(state: tauri::State<'_, Mutex<Engine>>) -> Result<(), String> {
    let (port, token) = {
        let e = state.lock().map_err(|_| "engine state lock poisoned")?;
        (e.port, e.token.clone())
    };
    let token = token.ok_or_else(|| {
        "this app did not start the engine, so it cannot ask it to check again".to_string()
    })?;
    tauri::async_runtime::spawn_blocking(move || {
        client::post_json(
            port,
            &token,
            "/api/v1/outputs/ndi/check",
            &serde_json::json!({}),
            Duration::from_secs(10),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[derive(Debug)]
struct Engine {
    mode: Mode,
    port: u16,
    child: Option<Child>,
    token: Option<String>,
    error: Option<String>,
}

/// The launch token for the engine this app starts: a fresh one, unless `NOPLAYOUT_UI_TOKEN`
/// is already set and non-empty in the app's environment (ADR 0112 §4: the native evidence kit
/// pre-sets it so it can drive the control routes of the engine the app launched; the engine
/// reads the same variable for its own `ctl`). The webview still gets it through
/// `engine_status`, as before.
fn ui_token(preset: Option<String>) -> String {
    preset
        .filter(|t| !t.is_empty())
        .unwrap_or_else(noplayout_core::new_token)
}

fn engine_exe() -> PathBuf {
    if let Some(p) = std::env::var_os(ENV_ENGINE) {
        return PathBuf::from(p);
    }
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default();
    dir.join(format!("noplayout-engine{}", std::env::consts::EXE_SUFFIX))
}

/// Attach to a running engine, or start one and wait until it answers.
fn start_or_attach(port: u16) -> Engine {
    let quick = Duration::from_millis(500);
    if client::get_health(port, quick).is_ok() {
        // TODO(M4): an attached app has no launch token, so the monitor WebSocket and
        // "Check again" are unavailable in this mode (STATUS.md, "M2 (in progress)").
        return Engine {
            mode: Mode::Attached,
            port,
            child: None,
            token: None,
            error: None,
        };
    }
    let exe = engine_exe();
    let token = ui_token(std::env::var(noplayout_core::ENV_UI_TOKEN).ok());
    let spawned = Command::new(&exe)
        .args(["--port", &port.to_string()])
        .env(noplayout_core::ENV_UI_TOKEN, &token)
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            return Engine {
                mode: Mode::None,
                port,
                child: None,
                token: None,
                error: Some(format!(
                    "could not start the engine at {}: {e}",
                    exe.display()
                )),
            };
        }
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if client::get_health(port, quick).is_ok() {
            return Engine {
                mode: Mode::Spawned,
                port,
                child: Some(child),
                token: Some(token),
                error: None,
            };
        }
        if let Ok(Some(status)) = child.try_wait() {
            let why = if status.code() == Some(3) {
                "another engine is already running with this data directory".to_owned()
            } else {
                format!("it exited with {status}")
            };
            return Engine {
                mode: Mode::None,
                port,
                child: None,
                token: None,
                error: Some(format!("the engine did not start: {why}")),
            };
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Engine {
        mode: Mode::Spawned,
        port,
        child: Some(child),
        token: Some(token),
        error: Some(format!("the engine has not answered on port {port} yet")),
    }
}

/// Stop the engine if this app started it: ask over the API, then wait, then kill.
fn stop(engine: &mut Engine) {
    let (Some(mut child), Some(token)) = (engine.child.take(), engine.token.take()) else {
        return;
    };
    if let Err(e) = client::post_shutdown(engine.port, &token, Duration::from_secs(2)) {
        eprintln!("noplayout-app: shutdown request failed: {e}");
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("noplayout-app: the engine did not stop within 15 s; killing it");
    let _ = child.kill();
    let _ = child.wait();
}

#[tauri::command]
async fn engine_status(state: tauri::State<'_, Mutex<Engine>>) -> Result<EngineStatus, String> {
    let (mode, port, error, token) = {
        let e = state.lock().map_err(|_| "engine state lock poisoned")?;
        (e.mode, e.port, e.error.clone(), e.token.clone())
    };
    let health = tauri::async_runtime::spawn_blocking(move || {
        client::get_health(port, Duration::from_secs(2))
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(match health {
        Ok(h) => EngineStatus {
            mode,
            port,
            health: Some(h),
            error: None,
            token,
        },
        Err(e) => EngineStatus {
            mode,
            port,
            health: None,
            error: Some(error.unwrap_or_else(|| e.to_string())),
            token,
        },
    })
}

fn main() {
    let engine = start_or_attach(noplayout_core::DEFAULT_PORT);
    if let Some(e) = &engine.error {
        eprintln!("noplayout-app: {e}");
    }
    let app = tauri::Builder::default()
        .manage(Mutex::new(engine))
        .invoke_handler(tauri::generate_handler![
            engine_status,
            ndi_check_again,
            open_ndi_link
        ])
        .build(tauri::generate_context!())
        .expect("the noPlayout window could not be created");
    app.run(|handle, event| {
        if let RunEvent::Exit = event
            && let Some(state) = handle.try_state::<Mutex<Engine>>()
            && let Ok(mut engine) = state.lock()
        {
            stop(&mut engine);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{external_url_allowed, ui_token};

    #[test]
    fn a_preset_ui_token_is_used_otherwise_a_fresh_one() {
        assert_eq!(ui_token(Some("kit-native".into())), "kit-native");
        let fresh = ui_token(None);
        assert_eq!(fresh.len(), 32);
        assert_ne!(ui_token(Some(String::new())), "");
        assert_ne!(ui_token(None), fresh);
    }

    #[test]
    fn only_ndi_links_open_in_the_browser() {
        assert!(external_url_allowed("https://ndi.link/NDIRedistV6Apple"));
        assert!(external_url_allowed("https://ndi.link/NDIRedistV6"));
        assert!(external_url_allowed(
            "https://ndi.video/for-developers/ndi-sdk/download/"
        ));
        assert!(external_url_allowed("https://ndi.video"));
        assert!(external_url_allowed("https://ndi.video/tools"));
        assert!(!external_url_allowed("http://ndi.video/"));
        assert!(!external_url_allowed("https://ndi.video.evil.example/"));
        assert!(!external_url_allowed("https://example.com/?ndi.video"));
        assert!(!external_url_allowed("file:///etc/passwd"));
        assert!(!external_url_allowed(""));
    }
}
