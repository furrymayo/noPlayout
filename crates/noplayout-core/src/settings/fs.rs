//! Small synchronous filesystem interface. Store I/O runs on a blocking actor, not a Tokio worker.
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub trait SettingsFs: Send + Sync + 'static {
    fn create(&self, path: &Path) -> io::Result<()>;
    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;
    fn sync_file(&self, path: &Path) -> io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn sync_dir(&self, path: &Path) -> io::Result<()>;
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;
    /// The file's size without reading it (a size cap is checked before the bytes are in
    /// memory, ADR 0122 §2).
    fn len(&self, path: &Path) -> io::Result<u64>;
    /// The file's last modification time (the show list's "Recent" order, GAP-E7).
    fn modified(&self, path: &Path) -> io::Result<std::time::SystemTime>;
    fn remove(&self, path: &Path) -> io::Result<()>;
    fn list(&self, path: &Path) -> io::Result<Vec<PathBuf>>;
    fn mkdir(&self, path: &Path) -> io::Result<()>;
}
#[derive(Debug, Default, Clone, Copy)]
pub struct RealFs;
impl SettingsFs for RealFs {
    fn create(&self, path: &Path) -> io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path).map(|_| ())
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        std::fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(path)?
            .write_all(bytes)
    }
    fn sync_file(&self, path: &Path) -> io::Result<()> {
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)?
            .sync_all()
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        #[cfg(not(windows))]
        {
            std::fs::rename(from, to)
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            let wide = |p: &Path| -> io::Result<Vec<u16>> {
                let mut v: Vec<u16> = p.as_os_str().encode_wide().collect();
                if v.contains(&0) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "NUL in settings path",
                    ));
                }
                v.push(0);
                Ok(v)
            };
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
            }
            let from = wide(from)?;
            let to = wide(to)?;
            // SAFETY: both buffers are NUL-terminated and live throughout the call. Unlike
            // std::fs::rename (Rust 1.100), explicitly request WRITE_THROUGH as PLAN requires.
            let ok = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0x1 | 0x8) };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
    }
    fn sync_dir(&self, path: &Path) -> io::Result<()> {
        #[cfg(unix)]
        {
            std::fs::File::open(path)?.sync_all()
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            Ok(())
        } // Windows rename requests WRITE_THROUGH.
    }
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(path)
    }
    fn len(&self, path: &Path) -> io::Result<u64> {
        std::fs::metadata(path).map(|m| m.len())
    }
    fn remove(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }
    fn list(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        std::fs::read_dir(path)?
            .map(|e| e.map(|e| e.path()))
            .collect()
    }
    fn modified(&self, path: &Path) -> io::Result<std::time::SystemTime> {
        std::fs::metadata(path)?.modified()
    }
    fn mkdir(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir_all(path)
    }
}
#[derive(Debug)]
pub struct WriteError {
    pub committed: bool,
    pub source: io::Error,
}
impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.source.fmt(f)
    }
}
impl std::error::Error for WriteError {}
/// `committed` means the target rename happened; callers MUST NOT roll back after that.
pub fn atomic_write(fs: &dyn SettingsFs, path: &Path, bytes: &[u8]) -> Result<(), WriteError> {
    let tmp = path.with_file_name(format!(
        "{}.tmp-{}",
        path.file_name().unwrap_or_default().to_string_lossy(),
        uuid::Uuid::now_v7()
    ));
    let before = || -> io::Result<()> {
        fs.create(&tmp)?;
        fs.write(&tmp, bytes)?;
        fs.sync_file(&tmp)?;
        fs.rename(&tmp, path)
    };
    if let Err(source) = before() {
        if let Err(e) = fs.remove(&tmp)
            && e.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(path = %tmp.display(), error = %e, "settings temp cleanup failed");
        }
        return Err(WriteError {
            committed: false,
            source,
        });
    }
    fs.sync_dir(path.parent().unwrap_or_else(|| Path::new(".")))
        .map_err(|source| WriteError {
            committed: true,
            source,
        })
}
pub(crate) fn optional_read(fs: &dyn SettingsFs, path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs.read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
pub(crate) use fault::{FaultFs, Op};
#[cfg(test)]
mod fault {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Op {
        Create,
        Write,
        SyncFile,
        Rename,
        SyncDir,
        Read,
        Len,
        Remove,
        List,
        Mkdir,
        Modified,
    }
    #[derive(Default)]
    struct State {
        files: BTreeMap<PathBuf, Vec<u8>>,
        /// When each file was last created, written or renamed into place.
        mtimes: BTreeMap<PathBuf, std::time::SystemTime>,
        durable: BTreeMap<PathBuf, Vec<u8>>,
        fail: Option<(Op, String)>,
        crash: Option<(Op, String)>,
        skip: usize,
        /// Every mutating operation fails (a read-only profile folder).
        read_only: bool,
        trace: Vec<(Op, PathBuf)>,
    }
    #[derive(Clone, Default)]
    pub struct FaultFs(Arc<Mutex<State>>);
    impl FaultFs {
        pub fn fail(&self, op: Op, path: &str) {
            self.fail_after(op, path, 0);
        }
        pub fn read_only(&self, on: bool) {
            self.0.lock().unwrap().read_only = on;
        }
        pub fn fail_after(&self, op: Op, path: &str, skip: usize) {
            let mut s = self.0.lock().unwrap();
            s.fail = Some((op, path.into()));
            s.skip = skip;
        }
        pub fn crash_after(&self, op: Op, path: &str) {
            self.0.lock().unwrap().crash = Some((op, path.into()));
        }
        pub fn power_cut(&self) {
            let mut s = self.0.lock().unwrap();
            s.files = s.durable.clone();
        }
        pub fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
            self.0.lock().unwrap().files.clone()
        }
        pub fn trace(&self) -> Vec<(Op, PathBuf)> {
            self.0.lock().unwrap().trace.clone()
        }
        fn matches(rule: &Option<(Op, String)>, op: Op, path: &Path) -> bool {
            rule.as_ref().is_some_and(|(o, p)| {
                *o == op
                    && path
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with(p))
            })
        }
        fn run<T>(
            &self,
            op: Op,
            path: &Path,
            action: impl FnOnce(&mut State) -> io::Result<T>,
        ) -> io::Result<T> {
            let mut s = self.0.lock().unwrap();
            s.trace.push((op, path.into()));
            // `mkdir` of a directory that already holds files succeeds on a read-only
            // profile, as `create_dir_all` does; creating a new one does not.
            let exists = |s: &State| s.files.keys().any(|p| p.parent() == Some(path));
            if s.read_only
                && (matches!(op, Op::Create | Op::Write | Op::Rename | Op::Remove)
                    || (op == Op::Mkdir && !exists(&s)))
            {
                return Err(io::Error::new(
                    io::ErrorKind::ReadOnlyFilesystem,
                    "injected read-only filesystem",
                ));
            }
            if Self::matches(&s.fail, op, path) {
                if s.skip > 0 {
                    s.skip -= 1;
                } else {
                    s.fail = None;
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "injected filesystem failure",
                    ));
                }
            }
            let result = action(&mut s);
            if Self::matches(&s.crash, op, path) {
                s.crash = None;
                drop(s);
                panic!("injected process crash after {op:?}");
            }
            result
        }
    }
    fn missing() -> io::Error {
        io::Error::from(io::ErrorKind::NotFound)
    }
    impl SettingsFs for FaultFs {
        fn create(&self, path: &Path) -> io::Result<()> {
            self.run(Op::Create, path, |s| {
                if s.files.contains_key(path) {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                s.files.insert(path.into(), vec![]);
                s.mtimes.insert(path.into(), std::time::SystemTime::now());
                Ok(())
            })
        }
        fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
            self.run(Op::Write, path, |s| {
                *s.files.get_mut(path).ok_or_else(missing)? = bytes.to_vec();
                s.mtimes.insert(path.into(), std::time::SystemTime::now());
                Ok(())
            })
        }
        fn sync_file(&self, path: &Path) -> io::Result<()> {
            self.run(Op::SyncFile, path, |_| Ok(()))
        }
        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.run(Op::Rename, to, |s| {
                let bytes = s.files.remove(from).ok_or_else(missing)?;
                s.files.insert(to.into(), bytes);
                let at = s
                    .mtimes
                    .remove(from)
                    .unwrap_or_else(std::time::SystemTime::now);
                s.mtimes.insert(to.into(), at);
                Ok(())
            })
        }
        fn sync_dir(&self, path: &Path) -> io::Result<()> {
            self.run(Op::SyncDir, path, |s| {
                // Persist the directory's entries only. All renamed files were fsynced first.
                s.durable.retain(|p, _| p.parent() != Some(path));
                for (p, b) in &s.files {
                    if p.parent() == Some(path) {
                        s.durable.insert(p.clone(), b.clone());
                    }
                }
                Ok(())
            })
        }
        fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
            self.run(Op::Read, path, |s| {
                s.files.get(path).cloned().ok_or_else(missing)
            })
        }
        fn len(&self, path: &Path) -> io::Result<u64> {
            self.run(Op::Len, path, |s| {
                s.files
                    .get(path)
                    .map(|b| b.len() as u64)
                    .ok_or_else(missing)
            })
        }
        fn modified(&self, path: &Path) -> io::Result<std::time::SystemTime> {
            self.run(Op::Modified, path, |s| {
                if !s.files.contains_key(path) {
                    return Err(missing());
                }
                Ok(s.mtimes.get(path).copied().unwrap_or(std::time::UNIX_EPOCH))
            })
        }
        fn remove(&self, path: &Path) -> io::Result<()> {
            self.run(Op::Remove, path, |s| {
                s.mtimes.remove(path);
                s.files.remove(path).map(|_| ()).ok_or_else(missing)
            })
        }
        fn list(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
            self.run(Op::List, path, |s| {
                Ok(s.files
                    .keys()
                    .filter(|p| p.parent() == Some(path))
                    .cloned()
                    .collect())
            })
        }
        fn mkdir(&self, path: &Path) -> io::Result<()> {
            self.run(Op::Mkdir, path, |_| Ok(()))
        }
    }
}
