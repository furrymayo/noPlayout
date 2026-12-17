//! Tauri shell: settings-driven startup or attachment, with restricted OS bridges (ADR 0136).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(feature = "m5-acceptance")]
mod acceptance;
mod editor_export;
mod engine;
mod shell;
#[cfg(test)]
mod shell_tests;
mod wording;

use engine::{BackgroundStartup, EngineState, EngineStatus, Mode, pending, stop};
#[cfg(test)]
use engine::{Engine, parse_holder};
use noplayout_core::client;
#[cfg(test)]
use shell::{
    external_url_allowed_at, reveal_target, ui_trace_line, usable_addresses, window_route,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::RunEvent;

/// Check again works for both spawned and attached shells; reread after a key rotation.
#[tauri::command]
async fn ndi_check_again(state: tauri::State<'_, EngineState>) -> Result<(), String> {
    let (port, data) = {
        let e = state.lock().map_err(|_| wording::SHELL_UNAVAILABLE)?;
        (e.status(None).port, e.data.clone())
    };
    tauri::async_runtime::spawn_blocking(move || {
        let token = noplayout_core::token::read(&data).map_err(|_| wording::TOKEN_UNAVAILABLE)?;
        client::post_json(
            port,
            &token,
            "/api/v1/outputs/ndi/check",
            &serde_json::json!({}),
            Duration::from_secs(10),
        )
        .map(|_| ())
        .map_err(|_| wording::NDI_CHECK_FAILED.to_owned())
    })
    .await
    .map_err(|_| wording::NDI_CHECK_FAILED.to_owned())?
}

#[tauri::command]
async fn engine_status(state: tauri::State<'_, EngineState>) -> Result<EngineStatus, String> {
    engine_status_for(&state).await
}

async fn engine_status_for(state: &EngineState) -> Result<EngineStatus, String> {
    let mut status = state
        .lock()
        .map_err(|_| wording::SHELL_UNAVAILABLE)?
        .status(None);
    if status.mode == Mode::Starting {
        return Ok(status);
    }
    let (port, token) = (status.port, status.token.clone());
    let health = tauri::async_runtime::spawn_blocking(move || {
        client::get_health_with_token(port, token.as_deref(), Duration::from_secs(2))
    })
    .await
    .map_err(|_| wording::ENGINE_NOT_READY.to_owned())?;
    match health {
        Ok(health) => {
            let engine = state.lock().map_err(|_| wording::SHELL_UNAVAILABLE)?;
            if engine.status(None).port == port {
                status = engine.status(Some(health));
            }
            if status.health.is_none() {
                status
                    .error
                    .get_or_insert_with(|| wording::ENGINE_NOT_READY.into());
            }
        }
        Err(_) => {
            status
                .error
                .get_or_insert_with(|| wording::ENGINE_NOT_READY.into());
        }
    }
    Ok(status)
}

fn main() {
    #[cfg(feature = "m5-acceptance")]
    if std::env::args().any(|arg| arg == "--m5-bootstrap") {
        acceptance::bootstrap();
        return;
    }
    #[cfg(feature = "m5-acceptance")]
    let scenario = acceptance::requested_run();
    // Resolve discovery paths only; never wait for the engine before building a window.
    let engine = Arc::new(Mutex::new(pending()));
    let builder = tauri::Builder::default().manage(engine.clone());
    let handler: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
        engine_status,
        ndi_check_again,
        shell::open_ndi_link,
        shell::lan_addresses,
        shell::open_external,
        shell::reveal_path,
        editor_export::export_to_folder,
        editor_export::reveal::reveal_editor_resource,
        shell::copy_text,
        shell::open_window,
        shell::ui_trace_enabled,
        shell::ui_trace
    ];
    #[cfg(not(feature = "m5-acceptance"))]
    let builder = builder.invoke_handler(handler);
    #[cfg(feature = "m5-acceptance")]
    let builder = acceptance::attach(builder, scenario.clone(), handler);
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    #[cfg(feature = "m5-acceptance")]
    if scenario.is_some() {
        for window in &mut context.config_mut().app.windows {
            window.incognito = true;
        }
    }
    let app = builder
        .build(context)
        .expect("the noPlayout window could not be created");
    let mut startup = None;
    app.run(move |_handle, event| match event {
        RunEvent::Ready => {
            editor_export::runtime::app_running(true);
            startup = BackgroundStartup::start(engine.clone());
        }
        RunEvent::ExitRequested { .. } => {
            editor_export::runtime::app_running(false);
            editor_export::picker::dismiss_on_exit();
        }
        RunEvent::WindowEvent { label, event, .. } => {
            if matches!(
                event,
                tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
            ) {
                editor_export::picker::dismiss_for_window(&label);
            }
        }
        RunEvent::Exit => {
            editor_export::runtime::app_running(false);
            editor_export::picker::dismiss_on_exit();
            // Cancel/join first, so a startup racing Exit cannot publish an orphan child.
            drop(startup.take());
            if let Ok(mut engine) = engine.lock() {
                stop(&mut engine);
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::shell::external_url_allowed;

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
