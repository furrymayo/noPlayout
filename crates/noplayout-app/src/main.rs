//! Tauri shell: settings-driven startup or attachment, with restricted OS bridges (ADR 0136).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod engine;
mod shell;
#[cfg(test)]
mod shell_tests;
mod wording;

use engine::{Engine, EngineStatus, start_or_attach, stop};
#[cfg(test)]
use engine::{Mode, parse_holder};
use noplayout_core::client;
#[cfg(test)]
use shell::{external_url_allowed_at, reveal_target, usable_addresses, window_route};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{Manager, RunEvent};

/// Check again works for both spawned and attached shells; reread after a key rotation.
#[tauri::command]
async fn ndi_check_again(state: tauri::State<'_, Mutex<Engine>>) -> Result<(), String> {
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
async fn engine_status(state: tauri::State<'_, Mutex<Engine>>) -> Result<EngineStatus, String> {
    let mut status = state
        .lock()
        .map_err(|_| wording::SHELL_UNAVAILABLE)?
        .status(None);
    let (port, token) = (status.port, status.token.clone());
    let health = tauri::async_runtime::spawn_blocking(move || {
        client::get_health_with_token(port, token.as_deref(), Duration::from_secs(2))
    })
    .await
    .map_err(|_| wording::ENGINE_NOT_READY.to_owned())?;
    match health {
        Ok(health) => {
            status.health = Some(health);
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
    let engine = start_or_attach();
    if let Some(e) = &engine.error {
        eprintln!("noplayout-app: {e}");
    }
    let app = tauri::Builder::default()
        .manage(Mutex::new(engine))
        .invoke_handler(tauri::generate_handler![
            engine_status,
            ndi_check_again,
            shell::open_ndi_link,
            shell::lan_addresses,
            shell::open_external,
            shell::reveal_path,
            shell::copy_text,
            shell::open_window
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
