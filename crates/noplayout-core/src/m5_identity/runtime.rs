//! All enabling code/data, environment lookup and source injection live under the build cfg.
use super::Registry;
use crate::{editor::package, library::Library};
use serde_json::json;
use std::{path::PathBuf, sync::OnceLock};
static REGISTRY: OnceLock<Registry> = OnceLock::new();
const HELPER: &str = include_str!(concat!(env!("OUT_DIR"), "/m5-identity.js"));

pub fn startup() -> Result<(), String> {
    let path = std::env::var_os("NOPLAYOUT_M5_IDENTITY_REGISTRY")
        .map(PathBuf::from)
        .ok_or("NOPLAYOUT_M5_IDENTITY_REGISTRY is missing; identity is not enabled")?;
    let bytes = std::fs::read(&path)
        .map_err(|reason| format!("identity registry {}: {reason}", path.display()))?;
    let registry = Registry::parse(&bytes)
        .map_err(|reason| format!("identity registry {}: {reason}", path.display()))?;
    REGISTRY
        .set(registry)
        .map_err(|_| "identity registry already initialized".to_owned())
}

pub fn host(asset: &str, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if asset != "renderer.html" {
        return Ok(bytes);
    }
    REGISTRY
        .get()
        .ok_or("identity registry has not been initialized")?;
    let source = String::from_utf8(bytes).map_err(|_| "host HTML is not UTF-8")?;
    if !source.contains("<head>") {
        return Err("host HTML has no injection seam".into());
    }
    Ok(source
        .replacen(
            "<head>",
            "<head><script>globalThis.__NOPLAYOUT_M5_IDENTITY=true;</script>",
            1,
        )
        .into_bytes())
}

pub fn module(
    library: &Library,
    hash: &str,
    asset: &str,
    mut bytes: Vec<u8>,
) -> Result<Vec<u8>, String> {
    if std::path::Path::new(asset).file_name() != Some(std::ffi::OsStr::new(package::MAIN_FILE)) {
        return Ok(bytes);
    }
    let version = library.version(hash).map_err(|e| e.to_string())?;
    let marker = &version.manifest[package::DESIGNED_MARKER];
    if marker.is_null() {
        return Ok(bytes);
    } // Coded/third-party graphics have no Designed source.
    let id = marker["documentId"]
        .as_str()
        .ok_or("own-export documentId is missing")?;
    let hash = marker["documentHash"]
        .as_str()
        .ok_or("own-export documentHash is missing")?;
    let revision = marker["documentRevision"]
        .as_u64()
        .ok_or("own-export documentRevision is not u64")?;
    let registry = REGISTRY
        .get()
        .ok_or("identity registry has not been initialized")?;
    let registered = registry.document(id);
    let binding = json!({"documentId":id,"documentHash":hash,"revision":u32::try_from(revision).ok(),
        "fixture":registered.map_or(0, |entry| entry.fixture),
        "segments":registered.map_or_else(|| json!({}), |entry| json!(entry.segments))});
    // Parse JSON data, not a JS object literal (`__proto__` must remain an own map key).
    let binding_literal = serde_json::to_string(&binding.to_string()).expect("binding JSON string");
    // The on-disk export and embedded normal runtime remain byte-identical. Only this
    // cfg-only response appends the separate compiled helper and changes the factory binding.
    bytes.extend_from_slice(format!("\nif(globalThis.__NOPLAYOUT_M5_IDENTITY===true && document.documentElement.dataset.role==='program'){{\n{HELPER}\ncreateDesignedRuntime=noplayoutM5Identity.wrap(createDesignedRuntime,JSON.parse({binding_literal}));\n}}\n").as_bytes());
    Ok(bytes)
}
