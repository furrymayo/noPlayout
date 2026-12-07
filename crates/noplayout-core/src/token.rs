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

/// Authentication refusal is distinct from a permission failure writing the token file.
#[derive(Debug, thiserror::Error)]
pub enum RotateError {
    #[error("the current launch token is required")]
    TokenRequired,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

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
        let token = match read_open(data_dir) {
            Ok((t, file)) => {
                tighten(&path, &file);
                t
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData
                ) =>
            {
                if e.kind() == std::io::ErrorKind::NotFound {
                    tracing::warn!(path = %path.display(), "no launch token yet; creating one");
                } else {
                    tracing::warn!(path = %path.display(), "the launch token file is unusable; creating a new token");
                    // Atomic rename replaces links/FIFOs, but not a directory. Only remove
                    // an empty directory; never delete operator contents recursively.
                    if std::fs::symlink_metadata(&path)
                        .map_err(|e| read_error(&path, e))?
                        .file_type()
                        .is_dir()
                    {
                        std::fs::remove_dir(&path).map_err(|e| read_error(&path, e))?;
                    }
                }
                let t = random_token()?;
                write_atomic(&path, &t)?;
                t
            }
            Err(e) => return Err(read_error(&path, e)),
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
    pub async fn rotate_from(&self, presented: &str) -> Result<String, RotateError> {
        let _one_at_a_time = self.rotation.lock().await;
        if !self.matches(presented) {
            return Err(RotateError::TokenRequired);
        }
        self.rotate_locked().await.map_err(Into::into)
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
        let next = random_token()?;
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

fn read_error(path: &Path, error: std::io::Error) -> std::io::Error {
    std::io::Error::new(
        error.kind(),
        format!(
            "Could not read {}. Check the file's permissions and storage; it was not replaced.",
            path.display()
        ),
    )
}

/// Exactly 128 independent OS-random bits, with no UUID timestamp/version fields.
fn random_token() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| {
        std::io::Error::other("Could not generate the launch token using OS randomness.")
    })?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// The token `engine.token` holds (trimmed); `NotFound` without a file, `InvalidData` for an
/// empty or malformed one. The app and the kit read it this way too.
pub fn read(data_dir: &Path) -> std::io::Result<String> {
    read_open(data_dir).map(|(token, _)| token)
}

fn read_open(data_dir: &Path) -> std::io::Result<(String, std::fs::File)> {
    use std::io::Read;
    let path = data_dir.join(TOKEN_FILE);
    if !std::fs::symlink_metadata(&path)?.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "engine.token is not a regular file",
        ));
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Refuse link substitution after lstat; do not block if replaced by a FIFO.
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut file = options.open(&path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "engine.token is not a regular file",
        ));
    }
    let mut text = String::new();
    file.read_to_string(&mut text)?;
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
    Ok((token.to_owned(), file))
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
fn tighten(path: &Path, file: &std::fs::File) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = file.metadata() {
            let mode = meta.permissions().mode() & 0o777;
            if mode != 0o600 {
                tracing::warn!(path = %path.display(), mode = format!("{mode:o}"), "the launch token file had nonstandard permissions; tightened to 0600");
                if let Err(e) = file.set_permissions(std::fs::Permissions::from_mode(0o600)) {
                    tracing::error!(path = %path.display(), error = %e, "cannot tighten the launch token file");
                }
            }
        }
    }
    #[cfg(not(unix))]
    let _ = (path, file);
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

    #[tokio::test]
    async fn persistent_credentials_use_all_128_random_bits_and_accept_legacy_files() {
        let dir = temp_dir("random");
        let legacy = crate::new_token();
        std::fs::write(dir.join(TOKEN_FILE), &legacy).unwrap();
        let token = LaunchToken::persistent(&dir).unwrap();
        assert!(
            token.matches(&legacy),
            "old UUID-shaped credentials remain valid"
        );
        let mut version_nibbles = std::collections::HashSet::new();
        let mut prefixes = std::collections::HashSet::new();
        let mut current = legacy;
        for _ in 0..64 {
            current = token.rotate_from(&current).await.unwrap();
            assert_eq!(current.len(), 32);
            assert!(current.bytes().all(|b| b.is_ascii_hexdigit()));
            version_nibbles.insert(current.as_bytes()[12]);
            prefixes.insert(current[..12].to_owned());
        }
        assert!(
            version_nibbles.len() > 1,
            "no fixed UUID version bits in a credential"
        );
        assert_eq!(
            prefixes.len(),
            64,
            "no timestamp prefix shared by rapid rotations"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nonempty_token_directory_fails_with_the_plain_read_error_and_keeps_contents() {
        let dir = temp_dir("nonempty");
        let path = dir.join(TOKEN_FILE);
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("operator-file"), b"keep").unwrap();
        let err = LaunchToken::persistent(&dir).unwrap_err();
        let unchanged = std::fs::read(path.join("operator-file")).unwrap() == b"keep";
        std::fs::remove_dir_all(dir).unwrap();
        assert!(unchanged);
        assert!(err.to_string().starts_with("Could not read "));
        assert!(err.to_string().contains(TOKEN_FILE));
        assert!(err.to_string().contains("it was not replaced."));
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_token_fails_startup_without_replacing_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("denied");
        let path = dir.join(TOKEN_FILE);
        let original = crate::new_token();
        std::fs::write(&path, &original).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(
            read(&dir).unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        let result = LaunchToken::persistent(&dir);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let unchanged = std::fs::read_to_string(&path).unwrap() == original;
        let err = result.expect_err("unreadable credential must fail startup");
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        assert!(
            err.to_string().contains(TOKEN_FILE),
            "plain error names the file"
        );
        assert!(
            unchanged,
            "read errors must not silently rotate a credential"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn nonregular_token_is_replaced_without_reading_or_chmodding_its_target() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = temp_dir("nonregular");
        let path = dir.join(TOKEN_FILE);
        let target = dir.join("unrelated-file");
        let contents = crate::new_token();
        std::fs::write(&target, &contents).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644)).unwrap();
        symlink(&target, &path).unwrap();
        let token = LaunchToken::persistent(&dir).unwrap();
        assert_eq!(
            std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o644,
            "never chmod a symlink target"
        );
        assert!(std::fs::symlink_metadata(&path).unwrap().is_file());
        assert!(!token.matches(&contents));
        assert!(std::fs::read_to_string(&target).unwrap() == contents);
        // A dangling symlink, directory and FIFO also become regular private files.
        std::fs::remove_file(&path).unwrap();
        symlink(dir.join("absent"), &path).unwrap();
        LaunchToken::persistent(&dir).unwrap();
        assert!(std::fs::symlink_metadata(&path).unwrap().is_file());
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        LaunchToken::persistent(&dir).unwrap();
        assert!(std::fs::symlink_metadata(&path).unwrap().is_file());
        std::fs::remove_file(&path).unwrap();
        let cpath = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a valid nul-terminated path; this test owns the directory.
        assert_eq!(unsafe { libc::mkfifo(cpath.as_ptr(), 0o600) }, 0);
        LaunchToken::persistent(&dir).unwrap();
        assert!(std::fs::symlink_metadata(&path).unwrap().is_file());
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        std::fs::remove_dir_all(dir).unwrap();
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
