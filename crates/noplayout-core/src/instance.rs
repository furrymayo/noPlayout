//! Single-instance lock: exactly one engine per data directory (PLAN §2.1).
//!
//! The lock is an OS advisory lock on `engine.lock` (`flock` on Unix, `LockFileEx` on Windows,
//! via `std::fs::File::try_lock`). The OS drops it when the process dies, so a crashed engine
//! never leaves a stale lock behind. The holder's pid and port go in a separate file,
//! `engine.holder`, for diagnostics only; nothing trusts that text. (It can't live in the lock
//! file itself: Windows locks are mandatory, so a second engine couldn't read it.)

use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};

/// `<data>/engine.token` (ADR 0136 §2, GAP-E11): the running engine's launch token, for an app
/// that attaches to an engine it did not spawn (exit code 3, lock held) and needs the token
/// for the monitor sockets and the loopback UI routes.
pub const TOKEN_FILE: &str = "engine.token";

/// The token file for the life of the engine: written atomically (temp + fsync + rename) with
/// mode 0600 on unix (the per-user data directory's default ACL on Windows), holding the token
/// only; removed when dropped (clean exit). It never reaches logs, Health or diagnostics: the
/// diagnostics bundle redacts the token wherever it appears.
#[derive(Debug)]
pub struct TokenFile {
    path: PathBuf,
}

impl TokenFile {
    pub fn write(data_dir: &Path, token: &str) -> std::io::Result<Self> {
        let path = data_dir.join(TOKEN_FILE);
        let tmp = data_dir.join(format!("{TOKEN_FILE}.tmp-{}", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let result = (|| {
            let mut file = options.open(&tmp)?;
            #[cfg(unix)]
            {
                // `mode` applies to a created file only; a leftover temp gets it explicitly.
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            }
            file.write_all(token.as_bytes())?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&tmp, &path)
        })();
        if let Err(e) = result {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The token an attaching app reads (trimmed); `InvalidData` for an empty file.
    pub fn read(data_dir: &Path) -> std::io::Result<String> {
        let text = std::fs::read_to_string(data_dir.join(TOKEN_FILE))?;
        let token = text.trim();
        if token.is_empty() || token.len() > 256 || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "engine.token does not hold a token",
            ));
        }
        Ok(token.to_owned())
    }
}

impl Drop for TokenFile {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(error = %e, "cannot remove the engine token file");
        }
    }
}

/// Held for the life of the engine; dropping it releases the lock.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
    path: PathBuf,
    holder: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum LockError {
    #[error(
        "another noPlayout engine is already running with this data directory ({path}); \
         {holder}"
    )]
    Held { path: PathBuf, holder: String },
    #[error("could not open the engine lock file {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl InstanceLock {
    /// Take the lock in `data_dir`, creating the directory if needed.
    pub fn acquire(data_dir: &Path) -> Result<Self, LockError> {
        let path = data_dir.join("engine.lock");
        let holder = data_dir.join("engine.holder");
        let io_err = |source| LockError::Io {
            path: path.clone(),
            source,
        };
        std::fs::create_dir_all(data_dir).map_err(io_err)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(io_err)?;
        match file.try_lock() {
            Ok(()) => Ok(Self {
                _file: file,
                path,
                holder,
            }),
            Err(TryLockError::WouldBlock) => {
                let holder = std::fs::read_to_string(&holder)
                    .ok()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .map(|s| format!("holder: {s}"))
                    .unwrap_or_else(|| "holder unknown".into());
                Err(LockError::Held { path, holder })
            }
            Err(TryLockError::Error(e)) => Err(io_err(e)),
        }
    }

    /// Record who holds the lock (pid and HTTP port), for the "already running" message.
    pub fn record(&mut self, port: u16) -> std::io::Result<()> {
        let text = format!("pid {} port {port}\n", std::process::id());
        std::fs::write(&self.holder, text)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "noplayout-lock-{tag}-{}-{}",
            std::process::id(),
            crate::new_token()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn second_acquire_is_refused_until_the_first_is_dropped() {
        // No child may be forked while the lock file is open (see FORK_GUARD).
        let _no_forks = crate::FORK_GUARD.blocking_write();
        let dir = temp_dir("second");
        let mut first = InstanceLock::acquire(&dir).expect("first lock");
        first.record(8686).unwrap();
        let err = InstanceLock::acquire(&dir).expect_err("second lock must fail");
        let text = err.to_string();
        assert!(text.contains("already running"), "{text}");
        assert!(text.contains("port 8686"), "holder recorded: {text}");
        drop(first);
        InstanceLock::acquire(&dir).expect("lock is free again after drop");
        std::fs::remove_dir_all(dir).ok();
    }

    /// GAP-E11 (ADR 0136 §2): the token file is 0600 on unix, holds the token only, is read
    /// back trimmed, is removed when the guard drops, and never shows in the diagnostics bundle.
    #[test]
    fn token_file_is_private_holds_the_token_only_and_leaves_with_the_engine() {
        let dir = temp_dir("token");
        let token = crate::new_token();
        let guard = TokenFile::write(&dir, &token).expect("token file");
        let path = dir.join(TOKEN_FILE);
        assert_eq!(guard.path(), path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), token);
        assert_eq!(TokenFile::read(&dir).unwrap(), token);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{mode:o}");
        }
        assert!(
            std::fs::read_dir(&dir).unwrap().all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".tmp-")),
            "no temp file left"
        );
        // A second engine start (same pid space) overwrites it in place.
        let again = TokenFile::write(&dir, "second_token_0000").unwrap();
        assert_eq!(TokenFile::read(&dir).unwrap(), "second_token_0000");
        // The diagnostics bundle redacts the token wherever a log line carried it.
        let logs = dir.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(
            logs.join("engine.2026-12-06.log"),
            format!("INFO wrote {} holding second_token_0000\n", path.display()),
        )
        .unwrap();
        let health = crate::health::HealthState::new().snapshot();
        let bundle = crate::diagnostics::bundle(&health, None, &["second_token_0000"], Some(&logs));
        let text = serde_json::to_string(&bundle).unwrap();
        assert!(!text.contains("second_token_0000"), "{text}");
        assert!(
            bundle.log.iter().any(|l| l.contains("[redacted]")),
            "{:?}",
            bundle.log
        );
        drop(again);
        assert!(!path.exists(), "removed on a clean exit");
        drop(guard);
        assert!(
            TokenFile::read(&dir).is_err(),
            "nothing to read once the engine is gone"
        );
        std::fs::write(&path, "   \n").unwrap();
        assert_eq!(
            TokenFile::read(&dir).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn creates_the_data_directory() {
        let dir = temp_dir("create").join("nested").join("data");
        let lock = InstanceLock::acquire(&dir).expect("lock in a new directory");
        assert!(lock.path().exists());
    }
}
