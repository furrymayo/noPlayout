//! Small, restricted OS bridges; all decisions are tested without opening OS applications.
use crate::{engine::EngineState, wording};
use std::collections::BTreeSet;
use std::io::Write;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tauri::Manager;

const EXTERNAL_HOSTS: &[&str] = &["ndi.link", "ndi.video", "www.ndi.video", "ograf.ebu.io"];
pub(super) fn external_url_allowed_at(url: &str, port: u16) -> bool {
    let Ok(url) = tauri::Url::parse(url) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.scheme() {
        "https" => {
            url.port_or_known_default() == Some(443)
                && url.host_str().is_some_and(|h| EXTERNAL_HOSTS.contains(&h))
        }
        "http" => port != 0 && url.host_str() == Some("127.0.0.1") && url.port() == Some(port),
        _ => false,
    }
}
#[cfg(test)]
pub(super) fn external_url_allowed(url: &str) -> bool {
    external_url_allowed_at(url, 0)
}

// Child processes must always be reaped; no shell interpolation of a URL, path or clipboard.
fn run(mut command: Command, failure: &'static str) -> Result<(), String> {
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => {
            eprintln!("noplayout-app: OS bridge exited with {status}");
            Err(failure.into())
        }
        Err(e) => {
            eprintln!("noplayout-app: OS bridge failed: {e}");
            Err(failure.into())
        }
    }
}
#[tauri::command]
pub(super) async fn open_external(
    url: String,
    state: tauri::State<'_, EngineState>,
) -> Result<(), String> {
    let port = state
        .lock()
        .map_err(|_| wording::SHELL_UNAVAILABLE)?
        .status(None)
        .port;
    if !external_url_allowed_at(&url, port) {
        return Err(wording::LINK_REFUSED.into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = if cfg!(target_os = "macos") {
            Command::new("open")
        } else if cfg!(windows) {
            let mut c = Command::new("rundll32.exe");
            c.arg("url.dll,FileProtocolHandler");
            c
        } else {
            Command::new("xdg-open")
        };
        cmd.arg(url);
        run(cmd, wording::BROWSER_FAILED)
    })
    .await
    .map_err(|_| wording::BROWSER_FAILED.to_owned())?
}
#[tauri::command]
pub(super) async fn open_ndi_link(
    url: String,
    state: tauri::State<'_, EngineState>,
) -> Result<(), String> {
    open_external(url, state).await
}

pub(super) fn reveal_target(data: &Path, path: &Path) -> Option<PathBuf> {
    let data = data.canonicalize().ok()?;
    let path = path.canonicalize().ok()?;
    path.starts_with(data).then_some(path)
}
#[tauri::command]
pub(super) async fn reveal_path(
    path: String,
    state: tauri::State<'_, EngineState>,
) -> Result<(), String> {
    let data = state
        .lock()
        .map_err(|_| wording::SHELL_UNAVAILABLE)?
        .data
        .clone();
    tauri::async_runtime::spawn_blocking(move || reveal_in_data(&data, Path::new(&path)))
        .await
        .map_err(|_| wording::REVEAL_FAILED.to_owned())?
}

/// Shared existing confined OS reveal implementation. Editor callers resolve an
/// opaque resource id locally before entering here; this adds no path permission.
pub(super) fn reveal_in_data(data: &Path, path: &Path) -> Result<(), String> {
    run(reveal_command(data, path)?, wording::REVEAL_FAILED)
}

/// Build only: the editor bridge owns its non-blocking spawn/deadline/reaping.
pub(super) fn reveal_command(data: &Path, path: &Path) -> Result<Command, String> {
    let path = reveal_target(data, path).ok_or(wording::REVEAL_REFUSED)?;
    let mut cmd;
    if cfg!(target_os = "macos") {
        cmd = Command::new("open");
        if !path.is_dir() {
            cmd.arg("-R");
        }
        cmd.arg(path);
    } else if cfg!(windows) {
        cmd = Command::new("explorer.exe");
        if path.is_dir() {
            cmd.arg(path);
        } else {
            cmd.arg(format!("/select,{}", path.display()));
        }
    } else {
        cmd = Command::new("xdg-open");
        cmd.arg(if path.is_dir() {
            path.as_path()
        } else {
            path.parent().ok_or(wording::REVEAL_REFUSED)?
        });
    }
    Ok(cmd)
}

pub(super) fn usable_addresses(ips: impl IntoIterator<Item = IpAddr>) -> Vec<String> {
    ips.into_iter()
        .filter_map(|ip| match ip {
            IpAddr::V4(ip)
                if !ip.is_loopback()
                    && !ip.is_unspecified()
                    && !ip.is_link_local()
                    && !ip.is_multicast()
                    && !ip.is_broadcast() =>
            {
                Some(ip.to_string())
            }
            _ => None,
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
#[tauri::command]
pub(super) async fn lan_addresses() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let networks =
            sysinfo::Networks::new_with_refreshed_list().map_err(|_| wording::ADDRESSES_FAILED)?;
        Ok(usable_addresses(
            networks
                .iter()
                .filter(|(_, net)| {
                    net.operational_state() == sysinfo::InterfaceOperationalState::Up
                })
                .flat_map(|(_, net)| net.ip_networks().iter().map(|ip| ip.addr)),
        ))
    })
    .await
    .map_err(|_| wording::ADDRESSES_FAILED.to_owned())?
}

#[tauri::command]
pub(super) async fn copy_text(text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = if cfg!(target_os = "macos") {
            Command::new("pbcopy")
        } else if cfg!(windows) {
            Command::new("clip.exe")
        } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            Command::new("wl-copy")
        } else {
            let mut c = Command::new("xclip");
            c.args(["-selection", "clipboard"]);
            c
        };
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| wording::COPY_FAILED.to_owned())?;
        let written = child
            .stdin
            .take()
            .ok_or_else(|| std::io::Error::other("no stdin"))
            .and_then(|mut stdin| stdin.write_all(text.as_bytes()));
        let result = child.wait();
        if written.is_ok() && result.is_ok_and(|s| s.success()) {
            Ok(())
        } else {
            Err(wording::COPY_FAILED.into())
        }
    })
    .await
    .map_err(|_| wording::COPY_FAILED.to_owned())?
}

pub(super) fn window_route(route: &str) -> Option<&'static str> {
    (route == "/health").then_some("index.html#/health?window=1")
}

/// Kit diagnostics (web/ui/lib/ui-trace.ts): the show kit starts the app with
/// NOPLAYOUT_UI_TRACE=1 so a keyboard-run FAIL shows what the UI did with each key.
fn ui_trace_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("NOPLAYOUT_UI_TRACE").is_ok_and(|v| v == "1"))
}
/// One printable line, bounded; the webview cannot write anything else into the log.
pub(super) fn ui_trace_line(line: &str) -> String {
    line.chars().filter(|c| !c.is_control()).take(300).collect()
}
#[tauri::command]
pub(super) fn ui_trace_enabled() -> bool {
    ui_trace_on()
}
#[tauri::command]
pub(super) fn ui_trace(line: String) {
    if ui_trace_on() {
        eprintln!("noplayout-ui: {}", ui_trace_line(&line));
    }
}
#[tauri::command]
pub(super) async fn open_window(route: String, app: tauri::AppHandle) -> Result<(), String> {
    let route = window_route(&route).ok_or(wording::WINDOW_REFUSED)?;
    if let Some(window) = app.get_webview_window("health") {
        window
            .show()
            .and_then(|_| window.set_focus())
            .map_err(|_| wording::WINDOW_FAILED.to_owned())
    } else {
        tauri::WebviewWindowBuilder::new(&app, "health", tauri::WebviewUrl::App(route.into()))
            .title(wording::HEALTH_TITLE)
            .inner_size(1040.0, 760.0)
            .build()
            .map(|_| ())
            .map_err(|_| wording::WINDOW_FAILED.to_owned())
    }
}
