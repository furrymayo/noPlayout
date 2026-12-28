//! Where the engine keeps its files.

use std::path::PathBuf;

/// Environment override for the data directory (tests, portable installs).
pub const ENV_DATA_DIR: &str = "NOPLAYOUT_DATA_DIR";

/// The engine's data directory: `$NOPLAYOUT_DATA_DIR`, else the per-user local data directory
/// (`~/Library/Application Support/noPlayout`, `%LOCALAPPDATA%\noPlayout\data`,
/// `~/.local/share/noplayout`).
pub fn data_dir() -> anyhow::Result<PathBuf> {
    if let Some(dir) = std::env::var_os(ENV_DATA_DIR) {
        return Ok(PathBuf::from(dir));
    }
    let dirs = directories::ProjectDirs::from("", "", "noPlayout").ok_or_else(|| {
        anyhow::anyhow!("no home directory found; set {ENV_DATA_DIR} to choose a data directory")
    })?;
    Ok(dirs.data_local_dir().to_path_buf())
}

/// Log directory inside the data directory.
pub fn log_dir(data: &std::path::Path) -> PathBuf {
    data.join("logs")
}

/// The folders Settings → Storage shows and "Open folder" reveals (GAP-E7, ADR 0137 §4):
/// everything lives under the data directory.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StoragePaths {
    #[schema(value_type = String)]
    pub data: PathBuf,
    #[schema(value_type = String)]
    pub shows: PathBuf,
    #[schema(value_type = String)]
    pub library: PathBuf,
    #[schema(value_type = String)]
    pub logs: PathBuf,
    #[schema(value_type = String)]
    pub backups: PathBuf,
}

pub fn storage_paths(data: &std::path::Path) -> StoragePaths {
    StoragePaths {
        data: data.to_path_buf(),
        shows: data.join("shows"),
        library: data.join("library"),
        logs: log_dir(data),
        backups: data.join("backups"),
    }
}

/// CEF cache root for one renderer slot (`root_cache_path` must be unique per running CEF).
pub fn cef_cache_dir(data: &std::path::Path, channel: &str, slot: &str) -> PathBuf {
    data.join("cef-cache").join(format!("{channel}-{slot}"))
}

/// Environment override for the built `web/host` directory.
pub const ENV_HOST_DIR: &str = "NOPLAYOUT_HOST_DIR";

/// The built host runtime (`renderer.html`, `ograf-host.js`) the engine serves at `/host/`:
/// `$NOPLAYOUT_HOST_DIR`, else `host/` next to the running binary (placed by `cargo xtask`).
pub fn host_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(ENV_HOST_DIR) {
        return Some(PathBuf::from(dir));
    }
    let exe = std::env::current_exe().ok()?;
    let dir = host_in(exe.parent()?);
    dir.join("renderer.html").is_file().then_some(dir)
}

fn host_in(dir: &std::path::Path) -> PathBuf {
    if cfg!(target_os = "macos")
        && dir.file_name().is_some_and(|n| n == "MacOS")
        && let Some(contents) = dir.parent().filter(|p| p.ends_with("Contents"))
    {
        return contents.join("Resources/host");
    }
    dir.join("host")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundle_host_is_in_resources_dev_host_stays_next_to_engine() {
        assert_eq!(
            host_in(std::path::Path::new(
                "relocated/noPlayout.app/Contents/MacOS"
            )),
            if cfg!(target_os = "macos") {
                PathBuf::from("relocated/noPlayout.app/Contents/Resources/host")
            } else {
                PathBuf::from("relocated/noPlayout.app/Contents/MacOS/host")
            }
        );
        assert_eq!(
            host_in(std::path::Path::new("bin")),
            PathBuf::from("bin/host")
        );
    }
}
