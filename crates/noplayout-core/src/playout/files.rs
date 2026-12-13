//! Show files and the app state file (ADR 0122 §2): `<data>/shows/<uuid>.show.json`,
//! `<data>/shows/<uuid>.onair.jsonl` (the host bus writes that one) and `<data>/app-state.json`.
//! Every write goes through the settings `fs` layer's `atomic_write` (temp + fsync + rename +
//! directory fsync; `FaultFs` in tests), the one atomic-write home for engine files (ADR 0116).
//! Refusals carry a plain reason for Health and a detail for the log; serde text never reaches
//! a user.

use super::error::wording;
use crate::settings::fs::{SettingsFs, WriteError, atomic_write};
use crate::show::{Show, limits};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

pub const SHOW_SUFFIX: &str = ".show.json";
pub const JOURNAL_SUFFIX: &str = ".onair.jsonl";
pub const APP_STATE_FILE: &str = "app-state.json";
pub const APP_STATE_VERSION: u32 = 1;

/// One show on disk, as the show list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowSummary {
    pub id: Uuid,
    pub name: String,
    /// When the show file was last written (UTC ms), for the show menu's "Recent" order
    /// (GAP-E7); `None` when the file system does not say.
    pub modified_utc_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppState {
    pub schema_version: u32,
    pub last_show_id: Option<Uuid>,
}

/// Why a show file was not opened: `reason` is for the operator, `detail` for the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub reason: String,
    pub detail: String,
}

#[derive(Clone)]
pub struct ShowFiles {
    fs: Arc<dyn SettingsFs>,
    shows: PathBuf,
    app_state: PathBuf,
}

impl ShowFiles {
    pub fn new(fs: Arc<dyn SettingsFs>, data: &Path) -> Self {
        Self {
            fs,
            shows: data.join("shows"),
            app_state: data.join(APP_STATE_FILE),
        }
    }
    pub fn show_path(&self, id: Uuid) -> PathBuf {
        self.shows.join(format!("{id}{SHOW_SUFFIX}"))
    }
    pub fn journal_path(&self, id: Uuid) -> PathBuf {
        self.shows.join(format!("{id}{JOURNAL_SUFFIX}"))
    }
    /// The file name the show's `onAir` block records (relative to `shows/`).
    pub fn journal_name(id: Uuid) -> String {
        format!("{id}{JOURNAL_SUFFIX}")
    }

    /// Every readable show file, by name. An unreadable or foreign file is logged and skipped,
    /// never deleted.
    pub fn list(&self) -> std::io::Result<Vec<ShowSummary>> {
        let paths = match self.fs.list(&self.shows) {
            Ok(p) => p,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e),
        };
        let mut out = vec![];
        for path in paths {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(stem) = name.strip_suffix(SHOW_SUFFIX) else {
                continue;
            };
            let Ok(id) = Uuid::parse_str(stem) else {
                continue;
            };
            match self.load(id) {
                Ok(show) => out.push(ShowSummary {
                    id: show.id,
                    name: show.name,
                    modified_utc_ms: self
                        .fs
                        .modified(&path)
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
                }),
                Err(r) => tracing::warn!(file = %name, detail = %r.detail, "show file skipped"),
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    /// Read and check one show file: size cap first, then parse and validation, then the
    /// structural caps. The file's `id` must match its name.
    pub fn load(&self, id: Uuid) -> Result<Show, Refused> {
        let path = self.show_path(id);
        let io_refused = |e: std::io::Error, what: &str| {
            let reason = if e.kind() == std::io::ErrorKind::NotFound {
                wording::SHOW_NOT_FOUND
            } else {
                wording::SHOW_FILE_UNREADABLE
            };
            Refused {
                reason: reason.into(),
                detail: format!("{what}: {e}"),
            }
        };
        // The cap is checked on the file's size, before its bytes are in memory.
        let len = self.fs.len(&path).map_err(|e| io_refused(e, "len"))?;
        limits::check_bytes(usize::try_from(len).unwrap_or(usize::MAX)).map_err(|e| Refused {
            reason: e.to_string(),
            detail: format!("{len} bytes"),
        })?;
        let bytes = self.fs.read(&path).map_err(|e| io_refused(e, "read"))?;
        limits::check_bytes(bytes.len()).map_err(|e| Refused {
            reason: e.to_string(),
            detail: format!("{} bytes", bytes.len()),
        })?;
        let text = std::str::from_utf8(&bytes).map_err(|e| Refused {
            reason: wording::SHOW_FILE_INVALID.into(),
            detail: format!("utf-8: {e}"),
        })?;
        let show = Show::from_json(text).map_err(|errors| Refused {
            reason: if errors
                .iter()
                .any(|e| e.path == "schemaVersion" && e.message == crate::show::NEWER_SHOW)
            {
                crate::show::NEWER_SHOW
            } else {
                wording::SHOW_FILE_INVALID
            }
            .into(),
            detail: errors
                .iter()
                .take(5)
                .map(|e| format!("{}: {}", e.path, e.message))
                .collect::<Vec<_>>()
                .join("; "),
        })?;
        if show.id != id {
            return Err(Refused {
                reason: wording::SHOW_FILE_INVALID.into(),
                detail: format!("file id {} differs from the file name", show.id),
            });
        }
        limits::check(&show).map_err(|e| Refused {
            reason: e.to_string(),
            detail: "size caps".into(),
        })?;
        Ok(show)
    }

    pub fn encode(show: &Show) -> Vec<u8> {
        let mut bytes = serde_json::to_vec_pretty(show).unwrap_or_default();
        bytes.push(b'\n');
        bytes
    }

    /// Atomic write of a show's bytes (encoded by the caller, so the actor serializes once).
    pub fn save_bytes(&self, id: Uuid, bytes: &[u8]) -> Result<(), WriteError> {
        self.fs.mkdir(&self.shows).map_err(|source| WriteError {
            committed: false,
            source,
        })?;
        atomic_write(self.fs.as_ref(), &self.show_path(id), bytes)
    }

    pub fn read_app_state(&self) -> Option<AppState> {
        let bytes = self.fs.read(&self.app_state).ok()?;
        match serde_json::from_slice::<AppState>(&bytes) {
            Ok(s) if s.schema_version == APP_STATE_VERSION => Some(s),
            Ok(s) => {
                tracing::warn!(
                    version = s.schema_version,
                    "app-state.json has an unknown version; ignored"
                );
                None
            }
            Err(e) => {
                tracing::warn!(error = %e, "app-state.json is unreadable; ignored");
                None
            }
        }
    }

    pub fn write_app_state(&self, last_show_id: Option<Uuid>) -> Result<(), WriteError> {
        let state = AppState {
            schema_version: APP_STATE_VERSION,
            last_show_id,
        };
        let mut bytes = serde_json::to_vec_pretty(&state).unwrap_or_default();
        bytes.push(b'\n');
        atomic_write(self.fs.as_ref(), &self.app_state, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::fs::{FaultFs, Op};

    fn files() -> (FaultFs, ShowFiles) {
        let fs = FaultFs::default();
        let files = ShowFiles::new(Arc::new(fs.clone()), Path::new("/data"));
        (fs, files)
    }

    #[test]
    fn save_is_atomic_load_round_trips_and_the_list_skips_foreign_files() {
        let (fs, files) = files();
        assert_eq!(files.list().unwrap(), vec![]);
        let show = Show::new("Home vs Away");
        files
            .save_bytes(show.id, &ShowFiles::encode(&show))
            .unwrap();
        let ops: Vec<Op> = fs
            .trace()
            .iter()
            .map(|(op, _)| *op)
            .filter(|op| *op != Op::List)
            .collect();
        assert_eq!(
            ops,
            vec![
                Op::Mkdir,
                Op::Create,
                Op::Write,
                Op::SyncFile,
                Op::Rename,
                Op::SyncDir
            ]
        );
        assert!(
            fs.files()
                .keys()
                .all(|p| !p.to_string_lossy().contains(".tmp-")),
            "no temp file left"
        );
        assert_eq!(files.load(show.id).unwrap(), show);
        // Foreign and broken files are listed past, not deleted.
        fs.create(Path::new("/data/shows/notes.txt")).unwrap();
        let broken = Uuid::now_v7();
        fs.create(&files.show_path(broken)).unwrap();
        fs.write(&files.show_path(broken), b"{ not json").unwrap();
        let listed = files.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(
            (listed[0].id, listed[0].name.as_str()),
            (show.id, "Home vs Away")
        );
        // GAP-E7: the file's write time rides along for the show menu's "Recent" order.
        let modified = listed[0].modified_utc_ms.expect("a modification time");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        assert!(now - modified < 60_000, "{modified} vs {now}");
        assert!(fs.files().contains_key(&files.show_path(broken)));
        let r = files.load(broken).unwrap_err();
        assert_eq!(r.reason, wording::SHOW_FILE_INVALID);
        assert!(!r.reason.contains("line"), "no serde text in the reason");
        assert!(r.detail.contains("$"));
        assert_eq!(
            files.load(Uuid::now_v7()).unwrap_err().reason,
            wording::SHOW_NOT_FOUND
        );
        // A file whose id does not match its name is refused too.
        let other = Uuid::now_v7();
        fs.create(&files.show_path(other)).unwrap();
        fs.write(&files.show_path(other), &ShowFiles::encode(&show))
            .unwrap();
        assert_eq!(
            files.load(other).unwrap_err().reason,
            wording::SHOW_FILE_INVALID
        );
    }

    #[test]
    fn size_caps_apply_at_load_with_plain_reasons() {
        let (fs, files) = files();
        let id = Uuid::now_v7();
        fs.create(&files.show_path(id)).unwrap();
        fs.write(
            &files.show_path(id),
            &vec![b' '; limits::MAX_FILE_BYTES + 1],
        )
        .unwrap();
        assert_eq!(files.load(id).unwrap_err().reason, limits::FILE_TOO_LARGE);
        assert!(
            !fs.trace()
                .iter()
                .any(|(op, p)| *op == Op::Read && *p == files.show_path(id)),
            "refused before the bytes were read (finding 10)"
        );
        let mut show = Show::new("Big");
        show.groups = (0..=limits::MAX_GROUPS)
            .map(|i| crate::show::Group {
                id: Uuid::now_v7(),
                name: format!("G{i}"),
                collapsed: false,
            })
            .collect();
        files
            .save_bytes(show.id, &ShowFiles::encode(&show))
            .unwrap();
        assert_eq!(
            files.load(show.id).unwrap_err().reason,
            limits::TOO_MANY_GROUPS
        );
    }

    #[test]
    fn app_state_round_trips_and_ignores_unknown_versions() {
        let (fs, files) = files();
        assert_eq!(files.read_app_state(), None);
        let id = Uuid::now_v7();
        files.write_app_state(Some(id)).unwrap();
        assert_eq!(files.read_app_state().unwrap().last_show_id, Some(id));
        let text =
            String::from_utf8(fs.files()[Path::new("/data/app-state.json")].clone()).unwrap();
        assert!(text.contains("\"schemaVersion\": 1") && text.contains("\"lastShowId\""));
        fs.write(
            Path::new("/data/app-state.json"),
            br#"{"schemaVersion": 9, "lastShowId": null}"#,
        )
        .unwrap();
        assert_eq!(files.read_app_state(), None);
        // A failed write reports uncommitted, leaves no temp file.
        fs.fail(Op::SyncFile, "app-state.json.tmp-");
        let err = files.write_app_state(None).unwrap_err();
        assert!(!err.committed);
        assert!(
            fs.files()
                .keys()
                .all(|p| !p.to_string_lossy().contains(".tmp-"))
        );
    }
}
