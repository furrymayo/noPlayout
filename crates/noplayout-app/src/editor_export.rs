//! D12 local-only export materialization. No destination is accepted from JavaScript.
mod http;
pub(crate) mod picker;
pub(crate) mod reveal;
pub(crate) mod runtime;
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};

// Match the library import resource budgets; never trust ZIP metadata alone when copying.
const MAX_ARCHIVE: usize = 512 * 1024 * 1024;
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_ENTRIES: usize = 10_000;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ExportError {
    code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stage: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    platform_code: Option<i64>,
}
impl ExportError {
    fn new(code: &'static str) -> Self {
        Self {
            code,
            target: None,
            stage: None,
            platform_code: None,
        }
    }
    fn exists(target: &Path) -> Self {
        Self {
            code: "exists",
            target: target.file_name().map(|n| n.to_string_lossy().into_owned()),
            stage: None,
            platform_code: None,
        }
    }
}
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum ExportOutcome {
    Cancelled,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    Dismissed,
    Written,
}

#[cfg(test)]
trait FolderDialog {
    fn pick_folder(&self) -> Option<PathBuf>;
}

/// D12b: only a prepared artifact identity crosses IPC. No JS destination or
/// graphic/current-version resolution, for Designed and Coded alike.
#[tauri::command]
pub(super) async fn export_to_folder(
    artifact_id: String,
    file_name: String,
    zip: bool,
    byte_length: usize,
    request_id: String,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, crate::engine::EngineState>,
) -> Result<ExportOutcome, ExportError> {
    runtime::log("export", "started", None);
    let result = export_command(
        artifact_id,
        file_name,
        zip,
        byte_length,
        request_id,
        window,
        state,
    )
    .await;
    runtime::log_result("export", &result);
    result
}

async fn export_command(
    artifact_id: String,
    file_name: String,
    zip: bool,
    byte_length: usize,
    request_id: String,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, crate::engine::EngineState>,
) -> Result<ExportOutcome, ExportError> {
    use tauri::Emitter;
    if !runtime::folder_export_supported() {
        return Err(ExportError::new("unsupported"));
    }
    if byte_length > MAX_ARCHIVE
        || !valid_file_name(&file_name)
        || request_id.is_empty()
        || request_id.len() > 128
    {
        return Err(ExportError::new("name"));
    }
    http::artifact_path(&artifact_id)?;
    let permit = runtime::flight().acquire()?;
    let (port, token) = {
        let status = state
            .lock()
            .map_err(|_| ExportError::new("unavailable"))?
            .status(None);
        (status.port, status.token)
    };
    let token = token.ok_or_else(|| ExportError::new("unavailable"))?;
    let phase = |phase: &str, budget_ms: u128| {
        window
            .emit(
                "noplayout-native-transfer",
                serde_json::json!({"requestId":request_id,"phase":phase,"budgetMs":budget_ms}),
            )
            .map_err(|_| ExportError::new("unavailable"))
    };
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let parent = match picker::choose(window.clone(), request_id.clone()).await? {
        picker::Selection::Picked(path) => Some(path),
        picker::Selection::Cancelled => None,
        picker::Selection::Dismissed => return Ok(ExportOutcome::Dismissed),
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let parent: Option<PathBuf> = None; // disabled above; never invoke rfd on these platforms.
    let budget = runtime::write_budget(byte_length);
    if parent.is_some() {
        phase("writing", budget.as_millis())?;
    }
    runtime::dispatch("export", parent, permit, budget, move |job, parent| {
        runtime::materialize_with(
            &job,
            &parent,
            &file_name,
            zip,
            byte_length,
            || http::fetch(port, &token, &artifact_id),
            |_| Ok(()),
        )
    })
    .await
}

#[cfg(test)]
fn export_artifact_with(
    dialog: &impl FolderDialog,
    port: u16,
    token: &str,
    artifact_id: &str,
    file_name: &str,
    zip: bool,
) -> Result<ExportOutcome, ExportError> {
    http::artifact_path(artifact_id)?;
    export_with(dialog, file_name, zip, || {
        http::fetch(port, token, artifact_id)
    })
}

fn valid_file_name(name: &str) -> bool {
    name.chars().count() <= 120 && !name.contains("..") && portable_component(name)
}
fn portable_component(name: &str) -> bool {
    if name.is_empty()
        || name.trim() != name
        || name.ends_with('.')
        || name
            .chars()
            .any(|c| c.is_control() || "/\\:<>\"|?*".contains(c))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(stem.as_str(), "." | "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}
fn target_path(parent: &Path, name: &str, zip: bool) -> Result<PathBuf, ExportError> {
    if !valid_file_name(name) {
        return Err(ExportError::new("name"));
    }
    Ok(parent.join(if zip {
        format!("{name}.zip")
    } else {
        name.into()
    }))
}
fn refuse_existing(target: &Path) -> Result<(), ExportError> {
    match fs::symlink_metadata(target) {
        Ok(_) => Err(ExportError::exists(target)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ExportError::new("write")),
    }
}
#[cfg(test)]
fn export_with(
    dialog: &impl FolderDialog,
    name: &str,
    zip: bool,
    fetch: impl FnOnce() -> Result<Vec<u8>, ExportError>,
) -> Result<ExportOutcome, ExportError> {
    if !valid_file_name(name) {
        return Err(ExportError::new("name"));
    }
    let Some(parent) = dialog.pick_folder() else {
        return Ok(ExportOutcome::Cancelled);
    };
    let parent = parent
        .canonicalize()
        .map_err(|_| ExportError::new("write"))?;
    if !parent.is_dir() {
        return Err(ExportError::new("write"));
    }
    refuse_existing(&target_path(&parent, name, zip)?)?;
    let bytes = fetch()?;
    write_package_with(&parent, name, zip, &bytes, rename_no_replace)?;
    Ok(ExportOutcome::Written)
}
struct Stage {
    path: PathBuf,
    directory: bool,
}
impl Drop for Stage {
    fn drop(&mut self) {
        let cleanup = if self.directory {
            fs::remove_dir_all(&self.path)
        } else {
            fs::remove_file(&self.path)
        };
        if let Err(error) = cleanup
            && error.kind() != io::ErrorKind::NotFound
        {
            runtime::log("export", "cleanupFailed", Some("write"));
        }
    }
}
fn new_file(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}
fn new_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    {
        fs::DirBuilder::new().create(path)
    }
}
fn archive(bytes: &[u8]) -> Result<zip::ZipArchive<Cursor<&[u8]>>, ExportError> {
    let bad = || ExportError::new("archive");
    if bytes.len() > MAX_ARCHIVE {
        return Err(bad());
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| bad())?;
    archive.validate_header_consistency().map_err(|_| bad())?;
    if archive.len() > MAX_ENTRIES {
        return Err(bad());
    }
    let mut paths = BTreeSet::new();
    let mut size = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|_| bad())?;
        let raw = entry.name().map_err(|_| bad())?;
        let name = raw.trim_end_matches('/');
        if entry.enclosed_name().is_none()
            || name.len() > 4096
            || name.split('/').count() > 64
            || name.split('/').any(|s| !portable_component(s))
            || !paths.insert(name.to_lowercase())
        {
            return Err(bad());
        }
        let mode = entry.unix_mode().unwrap_or_default() & 0o170000;
        if entry.encrypted()
            || !matches!(mode, 0 | 0o100000 | 0o040000)
            || (mode == 0o040000 && !entry.is_dir())
            || entry.size() > MAX_FILE
        {
            return Err(bad());
        }
        size = size.checked_add(entry.size()).ok_or_else(bad)?;
        if size > MAX_ARCHIVE as u64 {
            return Err(bad());
        }
    }
    Ok(archive)
}
fn write_package_with(
    parent: &Path,
    name: &str,
    zip: bool,
    bytes: &[u8],
    publish: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<(), ExportError> {
    let target = target_path(parent, name, zip)?;
    refuse_existing(&target)?;
    let mut archive = archive(bytes)?;
    let temp = parent.join(format!(".noplayout-export-{}", noplayout_core::new_token()));
    // The guard is created ONLY after exclusive creation succeeds, never removing somebody else's file.
    if zip {
        let mut file = new_file(&temp).map_err(|_| ExportError::new("write"))?;
        let _stage = Stage {
            path: temp.clone(),
            directory: false,
        };
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| ExportError::new("write"))?;
        drop(file);
        publish(&temp, &target).map_err(|_| {
            if fs::symlink_metadata(&target).is_ok() {
                ExportError::exists(&target)
            } else {
                ExportError::new("write")
            }
        })?;
    } else {
        new_dir(&temp).map_err(|_| ExportError::new("write"))?;
        let _stage = Stage {
            path: temp.clone(),
            directory: true,
        };
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|_| ExportError::new("archive"))?;
            let path = temp.join(
                entry
                    .enclosed_name()
                    .ok_or_else(|| ExportError::new("archive"))?,
            );
            if entry.is_dir() {
                fs::create_dir_all(&path).map_err(|_| ExportError::new("write"))?;
                continue;
            }
            fs::create_dir_all(path.parent().ok_or_else(|| ExportError::new("archive"))?)
                .map_err(|_| ExportError::new("write"))?;
            let size = entry.size();
            let mut file = new_file(&path).map_err(|_| ExportError::new("write"))?;
            let copied = io::copy(&mut (&mut entry).take(MAX_FILE + 1), &mut file)
                .map_err(|_| ExportError::new("archive"))?;
            if copied != size || copied > MAX_FILE {
                return Err(ExportError::new("archive"));
            }
            file.sync_all().map_err(|_| ExportError::new("write"))?;
        }
        publish(&temp, &target).map_err(|_| {
            if fs::symlink_metadata(&target).is_ok() {
                ExportError::exists(&target)
            } else {
                ExportError::new("write")
            }
        })?;
    }
    Ok(())
}

// Atomic no-replace is essential: a preflight exists() followed by std::fs::rename
// would overwrite a racing file or even an empty directory on POSIX.
#[cfg(unix)]
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let from = std::ffi::CString::new(from.as_os_str().as_bytes()).map_err(io::Error::other)?;
    let to = std::ffi::CString::new(to.as_os_str().as_bytes()).map_err(io::Error::other)?;
    // SAFETY: NUL-terminated path buffers remain alive through the syscall; no pointers escape.
    #[cfg(target_os = "macos")]
    let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    return Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "exclusive rename unavailable",
    ));
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
#[cfg(windows)]
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |path: &Path| -> io::Result<Vec<u16>> {
        let mut bytes: Vec<_> = path.as_os_str().encode_wide().collect();
        if bytes.contains(&0) {
            return Err(io::Error::other("NUL in path"));
        }
        bytes.push(0);
        Ok(bytes)
    };
    let from = wide(from)?;
    let to = wide(to)?;
    // SAFETY: buffers are NUL terminated and live for the call. No REPLACE_EXISTING flag.
    let result = unsafe {
        windows_sys::Win32::Storage::FileSystem::MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            windows_sys::Win32::Storage::FileSystem::MOVEFILE_WRITE_THROUGH,
        )
    };
    if result != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    struct Dialog(Option<std::path::PathBuf>);
    impl FolderDialog for Dialog {
        fn pick_folder(&self) -> Option<std::path::PathBuf> {
            self.0.clone()
        }
    }
    fn root() -> std::path::PathBuf {
        let p =
            std::env::temp_dir().join(format!("np-native-export-{}", noplayout_core::new_token()));
        std::fs::create_dir(&p).unwrap();
        p
    }
    fn archive(names: &[&str]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in names {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"fixture bytes").unwrap();
        }
        zip.finish().unwrap().into_inner()
    }
    #[test]
    fn filename_is_one_portable_bounded_component() {
        for good in ["graphic", "Score bug-2026", "Résumé", &"x".repeat(120)] {
            assert!(valid_file_name(good), "{good}");
        }
        for bad in [
            "",
            " ",
            ".",
            "..",
            "a..b",
            "../escape",
            "a/b",
            "a\\b",
            "C:drive",
            "a\0b",
            "a\nb",
            "name.",
            "name ",
            "CON",
            "nul.txt",
            "LPT1",
            "aux",
            "COM9.dat",
            &"x".repeat(121),
        ] {
            assert!(!valid_file_name(bad), "{bad:?}");
        }
    }
    #[test]
    fn cancel_has_no_fetch_or_filesystem_effect() {
        assert_eq!(
            export_with(&Dialog(None), "graphic", false, || panic!(
                "Cancel fetched export"
            )),
            Ok(ExportOutcome::Cancelled)
        );
    }
    #[test]
    fn invalid_name_never_opens_dialog_or_fetches() {
        struct Never;
        impl FolderDialog for Never {
            fn pick_folder(&self) -> Option<std::path::PathBuf> {
                panic!("invalid name opened dialog")
            }
        }
        assert!(export_with(&Never, "../bad", true, || panic!("invalid fetched")).is_err());
    }
    #[test]
    fn zip_and_directory_materialization_are_exact_and_leave_no_stage() {
        let root = root();
        let bytes = archive(&["manifest.ograf.json", "assets/picture.png"]);
        assert_eq!(
            export_with(&Dialog(Some(root.clone())), "graphic", true, || Ok(
                bytes.clone()
            )),
            Ok(ExportOutcome::Written)
        );
        assert_eq!(std::fs::read(root.join("graphic.zip")).unwrap(), bytes);
        assert_eq!(
            export_with(&Dialog(Some(root.clone())), "unpacked", false, || Ok(bytes)),
            Ok(ExportOutcome::Written)
        );
        assert_eq!(
            std::fs::read(root.join("unpacked/assets/picture.png")).unwrap(),
            b"fixture bytes"
        );
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn refuses_traversal_absolute_windows_alias_and_duplicate_zip_paths() {
        let root = root();
        for names in [
            vec!["../escape"],
            vec!["/absolute"],
            vec!["a/../../escape"],
            vec!["C:/escape"],
            vec!["a\\escape"],
            vec!["a/./file"],
            vec!["a//file"],
            vec!["CON/file"],
            vec!["file", "FILE"],
        ] {
            assert!(
                export_with(&Dialog(Some(root.clone())), "graphic", false, || Ok(
                    archive(&names)
                ))
                .is_err(),
                "{names:?}"
            );
            assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn refuses_existing_files_empty_directories_and_dangling_symlinks_without_touching_them() {
        let root = root();
        std::fs::write(root.join("graphic.zip"), b"original").unwrap();
        std::fs::create_dir(root.join("graphic")).unwrap();
        for zip in [true, false] {
            let err = export_with(&Dialog(Some(root.clone())), "graphic", zip, || {
                panic!("existing target fetched")
            })
            .unwrap_err();
            assert_eq!(err.code, "exists");
            assert_eq!(
                err.target.as_deref(),
                Some(if zip { "graphic.zip" } else { "graphic" })
            );
        }
        assert_eq!(
            std::fs::read(root.join("graphic.zip")).unwrap(),
            b"original"
        );
        assert!(root.join("graphic").is_dir());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("missing"), root.join("link.zip")).unwrap();
            assert!(
                export_with(&Dialog(Some(root.clone())), "link", true, || panic!(
                    "symlink fetched"
                ))
                .is_err()
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn writes_complete_temp_sibling_before_atomic_publish() {
        let root = root();
        let bytes = archive(&["manifest.ograf.json"]);
        write_package_with(&root, "graphic", false, &bytes, |temp, target| {
            assert_eq!(temp.parent(), target.parent());
            assert!(!target.exists());
            assert_eq!(
                std::fs::read(temp.join("manifest.ograf.json")).unwrap(),
                b"fixture bytes"
            );
            rename_no_replace(temp, target)
        })
        .unwrap();
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn publish_race_never_clobbers_even_an_empty_directory_and_cleans_staging() {
        let root = root();
        let bytes = archive(&["manifest.ograf.json"]);
        for zip in [true, false] {
            let result = write_package_with(&root, "graphic", zip, &bytes, |temp, target| {
                if zip {
                    std::fs::write(target, b"race winner")?;
                } else {
                    std::fs::create_dir(target)?;
                }
                rename_no_replace(temp, target)
            });
            assert!(result.is_err());
        }
        assert_eq!(
            std::fs::read(root.join("graphic.zip")).unwrap(),
            b"race winner"
        );
        assert_eq!(std::fs::read_dir(root.join("graphic")).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn failed_fetch_or_commit_leaves_no_target_or_temporary_bytes() {
        let root = root();
        assert!(
            export_with(&Dialog(Some(root.clone())), "graphic", true, || Err(
                ExportError::new("fetch")
            ))
            .is_err()
        );
        assert!(
            write_package_with(
                &root,
                "graphic",
                false,
                &archive(&["manifest.ograf.json"]),
                |_, _| Err(std::io::Error::other("injected publish failure"))
            )
            .is_err()
        );
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn archive_components_do_not_inherit_the_export_base_name_limit() {
        let root = root();
        let name = format!("{}.png", "x".repeat(140));
        export_with(&Dialog(Some(root.clone())), "graphic", false, || {
            Ok(archive(&[&name]))
        })
        .unwrap();
        assert_eq!(
            std::fs::read(root.join("graphic").join(name)).unwrap(),
            b"fixture bytes"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn mismatched_local_zip_names_are_refused_before_any_staging_write() {
        let root = root();
        let mut bytes = archive(&["safe.txt"]);
        let local = bytes.windows(8).position(|w| w == b"safe.txt").unwrap();
        bytes[local..local + 8].copy_from_slice(b"evil.txt");
        assert!(export_with(&Dialog(Some(root.clone())), "graphic", false, || Ok(bytes)).is_err());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn a0_http_artifact_is_materialized_without_version_or_latest_resolution() {
        let root = root();
        let bytes = archive(&["manifest.ograf.json", "graphic.mjs"]);
        let mut reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\n\r\n",
            bytes.len()
        )
        .into_bytes();
        reply.extend(&bytes);
        let (port, worker) = http::tests::server(reply, "/api/v1/editor/artifacts/prepared");
        assert_eq!(
            export_artifact_with(
                &Dialog(Some(root.clone())),
                port,
                "synthetic-native-test-key",
                "prepared",
                "graphic",
                true
            ),
            Ok(ExportOutcome::Written)
        );
        worker.join().unwrap();
        assert_eq!(fs::read(root.join("graphic.zip")).unwrap(), bytes);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn cancelled_artifact_transfer_never_opens_an_engine_connection() {
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            export_artifact_with(
                &Dialog(None),
                listener.local_addr().unwrap().port(),
                "synthetic-native-test-key",
                "prepared",
                "graphic",
                false
            ),
            Ok(ExportOutcome::Cancelled)
        );
        assert!(matches!(listener.accept(),Err(e) if e.kind()==io::ErrorKind::WouldBlock));
    }
}
