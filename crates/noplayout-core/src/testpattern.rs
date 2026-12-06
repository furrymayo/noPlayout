//! The built-in test pattern (M2-D7, PLAN §2.10.3): the OGraf graphic in
//! `fixtures/noplayout-test-pattern/` is embedded in the engine and served at
//! `/builtin/test-pattern/…`, so it ships with the engine binary like the vendored OGraf
//! schemas do. `POST /api/v1/outputs/test-pattern {"on": bool}` loads and plays it on the
//! reserved top layer through the host bus, the same path a rundown take uses (CEF → convert →
//! NDI), and disposes it on `off`. The rundown is untouched: the pattern is one more instance
//! on a layer nothing else uses. The rundown never targets it: the show model refuses layer
//! 999 for items (`channelspec::MAX_LAYERS`), and the playout engine refuses it for cue
//! overrides, OGraf Server API instances and clears (ADR 0123 §7).

use crate::hostbus::HostBus;
use crate::hostbus::state::{CmdError, Command, Target};
use serde_json::json;

/// The reserved top layer (the bus accepts 1..=999; 999 is the topmost).
pub const LAYER: u32 = 999;
/// URL prefix the engine serves the embedded package at.
pub const URL_PREFIX: &str = "/builtin/test-pattern/";
/// Manifest file name inside the package.
pub const MANIFEST: &str = "noplayout-test-pattern.ograf.json";

const MANIFEST_BYTES: &str =
    include_str!("../../../fixtures/noplayout-test-pattern/noplayout-test-pattern.ograf.json");
const GRAPHIC_BYTES: &str = include_str!("../../../fixtures/noplayout-test-pattern/graphic.mjs");

/// The manifest URL the program page loads (`graphicUrl` of the `load`).
pub fn manifest_url() -> String {
    format!("{URL_PREFIX}{MANIFEST}")
}

/// One embedded asset by package-relative path: `(mime, bytes)`.
pub fn asset(path: &str) -> Option<(&'static str, &'static [u8])> {
    match path {
        MANIFEST => Some(("application/json", MANIFEST_BYTES.as_bytes())),
        "graphic.mjs" => Some(("text/javascript", GRAPHIC_BYTES.as_bytes())),
        _ => None,
    }
}

/// The `load` that puts the pattern on the reserved layer, with the channel name it draws.
pub fn load_command(channel_name: &str) -> Command {
    Command::Load {
        layer: LAYER,
        graphic_url: manifest_url(),
        data: Some(json!({ "channelName": channel_name })),
        cued: false,
    }
}

pub fn play_command() -> Command {
    Command::Play {
        target: Target::Layer(LAYER),
        delta: None,
        goto: None,
        skip_animation: false,
    }
}

pub fn dispose_command() -> Command {
    Command::Dispose {
        target: Target::Layer(LAYER),
    }
}

/// Turn the channel's test pattern on or off. Idempotent: asking for the current state
/// dispatches nothing. Returns the state after the call.
pub async fn set(
    bus: &HostBus,
    health: &crate::health::HealthState,
    channel: &str,
    on: bool,
) -> Result<bool, String> {
    let ch = bus
        .channel(channel)
        .ok_or_else(|| format!("no channel {channel}"))?;
    let current = health
        .test_pattern(channel)
        .ok_or_else(|| format!("no channel {channel}"))?;
    if current == on {
        return Ok(on);
    }
    if on {
        let name = health
            .channel_name(channel)
            .unwrap_or_else(|| crate::outputs::display_name(channel));
        ch.command(load_command(&name))
            .await
            .map_err(|e| e.to_string())?;
        ch.command(play_command())
            .await
            .map_err(|e| e.to_string())?;
    } else {
        match ch.command(dispose_command()).await {
            Ok(_) => {}
            // Nothing on the layer any more (a cold restore dropped it): already off.
            Err(crate::hostbus::BusError::Command(CmdError::NoInstance(_))) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    health.set_test_pattern(channel, on);
    tracing::info!(channel, on, "test pattern");
    Ok(on)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_package_matches_the_fixture_and_the_manifest_is_valid_ograf() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/noplayout-test-pattern");
        assert_eq!(
            std::fs::read(dir.join(MANIFEST)).unwrap(),
            asset(MANIFEST).unwrap().1
        );
        assert_eq!(
            std::fs::read(dir.join("graphic.mjs")).unwrap(),
            asset("graphic.mjs").unwrap().1
        );
        assert!(asset("../escape").is_none());
        // The repo's OGraf validation (vendored schema, real-time, contained main; ADR 0060).
        let root = std::env::temp_dir().join(format!("noplayout-tp-{}", crate::new_token()));
        let library = crate::library::Library::open(root.join("library")).unwrap();
        let v = library.import_folder(&dir).unwrap();
        assert_eq!(v.manifest["id"], "noplayout-test-pattern");
        assert_eq!(v.manifest["supportsRealTime"], true);
        assert_eq!(
            v.manifest["schema"]["properties"]["channelName"]["default"],
            "Main"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn commands_target_the_reserved_top_layer() {
        assert_eq!(
            manifest_url(),
            "/builtin/test-pattern/noplayout-test-pattern.ograf.json"
        );
        match load_command("Main") {
            Command::Load {
                layer,
                graphic_url,
                data,
                cued,
            } => {
                assert_eq!(layer, LAYER);
                assert_eq!(graphic_url, manifest_url());
                assert_eq!(data, Some(json!({"channelName": "Main"})));
                assert!(!cued);
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            play_command(),
            Command::Play {
                target: Target::Layer(LAYER),
                ..
            }
        ));
        assert!(matches!(
            dispose_command(),
            Command::Dispose {
                target: Target::Layer(LAYER)
            }
        ));
        // The bus accepts the reserved layer (1..=999).
        let mut s = crate::hostbus::state::ChannelState::new(
            "1",
            crate::time::TimeSource::with_run("r".into()),
        );
        assert!(s.dispatch(load_command("Main")).is_ok());
    }
}
