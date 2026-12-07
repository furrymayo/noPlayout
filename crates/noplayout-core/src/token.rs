//! The engine's launch token (ADR 0136 §2, D-054 (a)): the credential the app, the monitor
//! sockets and the loopback UI routes present as `x-noplayout-token` / `?token=`.
//!
//! It is **persistent**: `<data>/engine.token`, created once (atomic write, mode 0600 on unix,
//! the per-user data directory's default ACL on Windows), read and reused on every later start,
//! never deleted on exit and never regenerated per launch, so controllers and the app keep
//! working through engine and app restarts. A missing, empty or malformed file gets a fresh
//! token (logged at warn, never the value); a unix mode wider than 0600 is tightened (warn).
//! Rotation is an explicit action only (`POST /api/v1/token/rotate`): a new token is written
//! atomically and the gate switches to it at once; concurrent rotations serialize.
//!
//! `NOPLAYOUT_UI_TOKEN` in the environment is a harness / dev override ([`LaunchToken::fixed`]):
//! that token is used as given, nothing is persisted and rotation is refused.
//!
//! The token never reaches logs, HTTP Health or diagnostics. The app shell may pass it
//! through in-process `engine_status` IPC to its own webview (common-ui item 4 correction).

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

/// The file's name under the data directory.
pub const TOKEN_FILE: &str = "engine.token";

/// Tokens the file is trusted to hold: `new_token`'s 32 hex characters or any printable ASCII
/// run up to this length (an operator may set one by hand).
const MAX_TOKEN_LEN: usize = 256;

pub struct LaunchToken {
    current: RwLock<Option<String>>,
    /// The persistent file; `None` for a fixed (environment) token.
    file: Option<PathBuf>,
    /// Rotations run one at a time (D-054 (a): concurrent rotate calls serialize).
    rotation: tokio::sync::Mutex<()>,
    generation: tokio::sync::watch::Sender<()>,
}

impl std::fmt::Debug for LaunchToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaunchToken")
            .field("set", &self.current().is_some())
            .field("file", &self.file)
            .finish()
    }
}

impl LaunchToken {
    /// A token given from outside (the `NOPLAYOUT_UI_TOKEN` override, tests), or none at all:
    /// nothing is persisted and [`Self::rotate_from`] is refused.
    pub fn fixed(token: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            current: RwLock::new(token.filter(|t| !t.is_empty())),
            file: None,
            rotation: tokio::sync::Mutex::new(()),
            generation: tokio::sync::watch::channel(()).0,
        })
    }

    /// The persistent token of `data_dir`: read `engine.token` when it holds a token, else
    /// create one. Permissions are tightened to 0600 on unix when wider.
    pub fn persistent(data_dir: &Path) -> std::io::Result<Arc<Self>> {
        let path = data_dir.join(TOKEN_FILE);
        let token = match read(data_dir) {
            Ok(t) => {
                tighten(&path);
                t
            }
            Err(e) => {
                if e.kind() == std::io::ErrorKind::NotFound {
                    tracing::warn!(path = %path.display(), "no launch token yet; creating one");
                } else {
                    tracing::warn!(path = %path.display(), reason = %e, "the launch token file is unusable; creating a new token");
                }
                let t = crate::new_token();
                write_atomic(&path, &t)?;
                t
            }
        };
        Ok(Arc::new(Self {
            current: RwLock::new(Some(token)),
            file: Some(path),
            rotation: tokio::sync::Mutex::new(()),
            generation: tokio::sync::watch::channel(()).0,
        }))
    }

    pub fn path(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn current(&self) -> Option<String> {
        self.current
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Capture the credential and its revocation watch under the same lock as publication.
    pub(crate) fn admission(&self) -> (Option<String>, tokio::sync::watch::Receiver<()>) {
        let current = self.current.read().unwrap_or_else(|p| p.into_inner());
        (current.clone(), self.generation.subscribe())
    }

    /// Constant-time comparison with the current token; `false` when none is set.
    pub fn matches(&self, presented: &str) -> bool {
        self.current()
            .is_some_and(|t| crate::hostbus::state::token_eq(presented, &t))
    }

    /// Replace the token: written to the file first (atomically), then switched in memory, so
    /// a crash between the two leaves the file ahead (the next start reads the new one) rather
    /// than a token nobody holds. Returns the new token, once, for the caller's response.
    pub async fn rotate_from(&self, presented: &str) -> std::io::Result<String> {
        let _one_at_a_time = self.rotation.lock().await;
        if !self.matches(presented) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the current launch token is required",
            ));
        }
        self.rotate_locked().await
    }

    #[cfg(test)]
    pub async fn rotate(&self) -> std::io::Result<String> {
        let _one_at_a_time = self.rotation.lock().await;
        self.rotate_locked().await
    }

    async fn rotate_locked(&self) -> std::io::Result<String> {
        let Some(path) = &self.file else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "the launch token comes from the environment and cannot be rotated",
            ));
        };
        let next = crate::new_token();
        let path = path.clone();
        let written = next.clone();
        tokio::task::spawn_blocking(move || write_atomic(&path, &written))
            .await
            .map_err(|e| std::io::Error::other(e.to_string()))??;
        {
            let mut current = self.current.write().unwrap_or_else(|p| p.into_inner());
            *current = Some(next.clone());
            self.generation.send_replace(());
        }
        tracing::warn!("the launch token was rotated; every controller needs the new one");
        Ok(next)
    }
}

/// The token `engine.token` holds (trimmed); `NotFound` without a file, `InvalidData` for an
/// empty or malformed one. The app and the kit read it this way too.
pub fn read(data_dir: &Path) -> std::io::Result<String> {
    let text = std::fs::read_to_string(data_dir.join(TOKEN_FILE))?;
    let token = text.trim();
    if token.is_empty()
        || token.len() > MAX_TOKEN_LEN
        || !token.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "engine.token does not hold a token",
        ));
    }
    Ok(token.to_owned())
}

/// Temp file (0600 on Unix) + fsync + platform replacement, through the one engine writer.
fn write_atomic(path: &Path, token: &str) -> std::io::Result<()> {
    match crate::settings::fs::atomic_write(&crate::settings::fs::RealFs, path, token.as_bytes()) {
        Ok(()) => Ok(()),
        Err(e) if e.committed => {
            // The replacement already happened: keep memory consistent with the file. Do
            // not leave a credential nobody can present just because directory sync failed.
            tracing::warn!(error = %e.source, "launch token saved but directory sync was not confirmed");
            Ok(())
        }
        Err(e) => Err(e.source),
    }
}

/// Unix: a token file readable by others is tightened to 0600 (warn); elsewhere nothing.
fn tighten(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path) {
            let mode = meta.permissions().mode() & 0o777;
            if mode != 0o600 {
                tracing::warn!(path = %path.display(), mode = format!("{mode:o}"), "the launch token file had nonstandard permissions; tightened to 0600");
                if let Err(e) =
                    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                {
                    tracing::error!(path = %path.display(), error = %e, "cannot tighten the launch token file");
                }
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "noplayout-token-{tag}-{}-{}",
            std::process::id(),
            crate::new_token()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// D-054 (a): created once, reused on the next start, 0600 on unix; a malformed or empty
    /// file is replaced; a wide mode is tightened; the file holds the token only.
    #[test]
    fn persistent_token_is_created_once_reused_private_and_repaired() {
        let dir = temp_dir("persist");
        let path = dir.join(TOKEN_FILE);
        let first = LaunchToken::persistent(&dir).unwrap();
        let token = first.current().expect("a token");
        assert_eq!(token.len(), 32);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), token);
        assert_eq!(first.path(), Some(path.as_path()));
        assert!(first.matches(&token) && !first.matches("other"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{mode:o}");
        }
        drop(first);
        assert!(path.exists(), "never deleted on exit");
        // The next start reads the same token.
        let second = LaunchToken::persistent(&dir).unwrap();
        assert_eq!(second.current().as_deref(), Some(token.as_str()));
        assert_eq!(read(&dir).unwrap(), token);
        // A wide mode is tightened on the next start.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for mode in [0o644, 0o400] {
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
                let again = LaunchToken::persistent(&dir).unwrap();
                assert_eq!(again.current().as_deref(), Some(token.as_str()));
                let repaired = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
                assert_eq!(repaired, 0o600, "{mode:o} repaired to {repaired:o}");
            }
        }
        // Empty or malformed: a new token, and the file now holds it.
        for bad in ["", "   \n", "two words", "\u{e9}t\u{e9}"] {
            std::fs::write(&path, bad).unwrap();
            assert_eq!(
                read(&dir).unwrap_err().kind(),
                std::io::ErrorKind::InvalidData
            );
            let fresh = LaunchToken::persistent(&dir).unwrap();
            let t = fresh.current().unwrap();
            assert_ne!(t, token);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), t);
        }
        assert!(
            std::fs::read_dir(&dir).unwrap().all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".tmp-")),
            "no temp file left"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    /// Rotation writes the file first, switches at once, refuses the old token, and serializes:
    /// eight concurrent rotations end with the file and the memory agreeing on one token.
    #[tokio::test(flavor = "multi_thread")]
    async fn rotation_switches_at_once_and_concurrent_rotations_serialize() {
        let dir = temp_dir("rotate");
        let t = LaunchToken::persistent(&dir).unwrap();
        let old = t.current().unwrap();
        let new = t.rotate().await.unwrap();
        assert_ne!(new, old);
        assert!(t.matches(&new) && !t.matches(&old));
        assert_eq!(read(&dir).unwrap(), new);
        let tasks: Vec<_> = (0..8)
            .map(|_| {
                let t = t.clone();
                tokio::spawn(async move { t.rotate().await.unwrap() })
            })
            .collect();
        let mut seen = std::collections::HashSet::new();
        for task in tasks {
            assert!(
                seen.insert(task.await.unwrap()),
                "every rotation is distinct"
            );
        }
        let current = t.current().unwrap();
        assert!(seen.contains(&current));
        assert_eq!(read(&dir).unwrap(), current, "file and gate agree");
        // A fixed token cannot be rotated.
        let fixed = LaunchToken::fixed(Some("harness".into()));
        assert_eq!(
            fixed.rotate().await.unwrap_err().kind(),
            std::io::ErrorKind::Unsupported
        );
        assert!(fixed.matches("harness"));
        assert_eq!(fixed.path(), None);
        assert!(!LaunchToken::fixed(None).matches(""));
        // Debug never shows the value.
        assert!(!format!("{t:?}").contains(&current));
        std::fs::remove_dir_all(dir).ok();
    }
}
