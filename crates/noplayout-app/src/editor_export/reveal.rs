//! PROPOSED editor Reveal: resource identities only, never JS-supplied paths.
use super::ExportError;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// E2 location representation: library-<version key>. JS treats this as opaque;
/// only the shell interprets it. Do not open/rescan/write a second Library here.
fn resource_target(data: &Path, resource_id: &str) -> Option<PathBuf> {
    let hash = resource_id.strip_prefix("library-")?;
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return None;
    }
    let data = data.canonicalize().ok()?;
    let library = data.join("library");
    if !fs::symlink_metadata(&library).ok()?.file_type().is_dir() {
        return None;
    }
    let library = library.canonicalize().ok()?;
    if !library.starts_with(&data) {
        return None;
    }
    // Match E2's indexed-version restriction with a bounded READ ONLY snapshot of
    // the existing v1 index; Library::open would rescan and rewrite live storage.
    let index_path = library.join(noplayout_core::library::INDEX_FILE);
    let meta = fs::symlink_metadata(&index_path).ok()?;
    const INDEX_LIMIT: u64 = 64 * 1024 * 1024;
    if !meta.file_type().is_file() || meta.len() > INDEX_LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(index_path)
        .ok()?
        .take(INDEX_LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > INDEX_LIMIT {
        return None;
    }
    let index: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    if index.get("schemaVersion")?.as_u64()? != 1 {
        return None;
    }
    let known = index.get("graphics")?.as_object()?.values().any(|graphic| {
        graphic
            .get("versions")
            .and_then(|v| v.as_array())
            .is_some_and(|versions| {
                versions
                    .iter()
                    .any(|version| version.get("hash").and_then(|v| v.as_str()) == Some(hash))
            })
    });
    if !known {
        return None;
    }
    let target = library.join(hash);
    if !fs::symlink_metadata(&target).ok()?.file_type().is_dir() {
        return None;
    }
    let target = crate::shell::reveal_target(&data, &target)?;
    target.starts_with(library).then_some(target)
}

#[cfg(test)]
fn reveal_resource_with(
    data: &Path,
    resource_id: &str,
    reveal: impl FnOnce(&Path, &Path) -> Result<(), String>,
) -> Result<(), ExportError> {
    let target = resource_target(data, resource_id).ok_or_else(|| ExportError::new("reveal"))?;
    reveal(data, &target).map_err(|_| ExportError::new("reveal"))
}

#[tauri::command]
pub(crate) async fn reveal_editor_resource(
    resource_id: String,
    state: tauri::State<'_, crate::engine::EngineState>,
) -> Result<(), ExportError> {
    use super::{ExportOutcome, runtime};
    runtime::log("reveal", "started", None);
    let result = async {
        let permit = runtime::flight().acquire()?;
        let data = state
            .lock()
            .map_err(|_| ExportError::new("unavailable"))?
            .data
            .clone();
        runtime::dispatch(
            "reveal",
            Some(data),
            permit,
            std::time::Duration::from_secs(5),
            move |job, data| {
                let path = resource_target(&data, &resource_id)
                    .ok_or_else(|| ExportError::new("revealMissing"))?;
                job.running()?;
                let command = crate::shell::reveal_command(&data, &path)
                    .map_err(|_| ExportError::new("revealMissing"))?;
                job.running()?;
                run_process(command, job.remaining()).map(|()| ExportOutcome::Written)
            },
        )
        .await
    }
    .await
    .map_err(|error: ExportError| {
        if error.code == "timeout" {
            ExportError::new("revealTimeout")
        } else {
            error
        }
    });
    runtime::log_result("reveal", &result);
    result.map(|_| ())
}

fn run_process(
    mut command: std::process::Command,
    budget: std::time::Duration,
) -> Result<(), ExportError> {
    use std::{process::Stdio, time::Instant};
    if budget.is_zero() {
        return Err(ExportError::new("revealTimeout"));
    }
    let deadline = Instant::now() + budget;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ExportError::new("revealSpawn"))?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.success() {
                    Ok(())
                } else {
                    Err(ExportError::new("revealFailed"))
                };
            }
            Ok(None) => {}
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ExportError::new("revealFailed"));
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ExportError::new("revealTimeout"));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn root() -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("np-editor-reveal-{}", noplayout_core::new_token()));
        fs::create_dir_all(root.join("library")).unwrap();
        root
    }
    fn index(root: &Path, hash: &str) {
        let value = serde_json::json!({"schemaVersion":1,"graphics":{"00000000-0000-0000-0000-000000000001":{"manifestId":"fixture","versions":[{"hash":hash,"importedAtUtcMs":1}]}}});
        fs::write(
            root.join("library")
                .join(noplayout_core::library::INDEX_FILE),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
    }
    #[test]
    fn expired_reveal_budget_refuses_before_spawn() {
        let root = root();
        let command = std::process::Command::new(root.join("not-a-program"));
        assert_eq!(
            run_process(command, std::time::Duration::ZERO)
                .unwrap_err()
                .code,
            "revealTimeout"
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn reveal_spawn_and_exit_failures_have_named_errors() {
        let root = root();
        let command = std::process::Command::new(root.join("no-such-reveal-program"));
        assert_eq!(
            run_process(command, std::time::Duration::from_secs(1))
                .unwrap_err()
                .code,
            "revealSpawn"
        );
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command.arg("--no-such-reveal-test-option");
        assert_eq!(
            run_process(command, std::time::Duration::from_secs(1))
                .unwrap_err()
                .code,
            "revealFailed"
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn reveal_deadline_kills_and_reaps_the_real_child() {
        let root = root();
        let marker = root.join("started");
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "editor_export::reveal::tests::slow_reveal_child",
                "--ignored",
            ])
            .env("NOPLAYOUT_REVEAL_CHILD_MARKER", &marker);
        let start = std::time::Instant::now();
        assert_eq!(
            run_process(command, std::time::Duration::from_secs(1))
                .unwrap_err()
                .code,
            "revealTimeout"
        );
        assert!(start.elapsed() < std::time::Duration::from_secs(3));
        assert!(marker.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "fixture executed and killed by reveal_deadline_kills_and_reaps_the_real_child"]
    fn slow_reveal_child() {
        fs::write(
            std::env::var_os("NOPLAYOUT_REVEAL_CHILD_MARKER").unwrap(),
            b"started",
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
    #[test]
    fn opaque_resource_resolves_only_a_real_version_directory_under_library() {
        let root = root();
        let hash = "a".repeat(64);
        let id = format!("library-{hash}");
        let target = root.join("library").join(&hash);
        index(&root, &hash);
        let before = fs::read(root.join("library/index.json")).unwrap();
        fs::create_dir(&target).unwrap();
        assert_eq!(
            resource_target(&root, &id),
            Some(target.canonicalize().unwrap())
        );
        let mut called = false;
        reveal_resource_with(&root, &id, |data, path| {
            called = true;
            assert_eq!(data, &root);
            assert_eq!(path, target.canonicalize().unwrap());
            Ok(())
        })
        .unwrap();
        assert!(called);
        assert_eq!(before, fs::read(root.join("library/index.json")).unwrap());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn paths_unknown_ids_files_and_aliases_never_reach_existing_os_reveal() {
        let root = root();
        index(&root, &"b".repeat(64));
        fs::create_dir(root.join("library").join("d".repeat(64))).unwrap();
        fs::write(
            root.join("library").join("b".repeat(64)),
            b"not a directory",
        )
        .unwrap();
        for id in [
            "",
            "../escape",
            "library/version",
            "C:\\escape",
            &"a".repeat(63),
            &"A".repeat(64),
            &"a".repeat(64),
            &"b".repeat(64),
            &format!("library-{}", "a".repeat(64)),
            &format!("library-{}", "b".repeat(64)),
            &format!("library-{}", "d".repeat(64)),
            &format!("{}\0", "a".repeat(64)),
        ] {
            assert!(resource_target(&root, id).is_none());
            assert!(
                reveal_resource_with(&root, id, |_, _| panic!("unsafe reveal invoked OS")).is_err()
            );
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn missing_corrupt_wrong_schema_or_oversized_index_cannot_authorize_reveal() {
        let root = root();
        let hash = "e".repeat(64);
        let id = format!("library-{hash}");
        fs::create_dir(root.join("library").join(&hash)).unwrap();
        assert!(resource_target(&root, &id).is_none());
        let path = root.join("library/index.json");
        for bytes in [
            b"not JSON".as_slice(),
            br#"{"schemaVersion":2,"graphics":{}}"#,
        ] {
            fs::write(&path, bytes).unwrap();
            assert!(resource_target(&root, &id).is_none());
        }
        fs::File::create(&path)
            .unwrap()
            .set_len(64 * 1024 * 1024 + 1)
            .unwrap();
        assert!(resource_target(&root, &id).is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn version_or_library_symlinks_cannot_escape_or_alias_the_local_root() {
        let root = root();
        let outside = root.join("outside");
        fs::create_dir(&outside).unwrap();
        let id = "c".repeat(64);
        index(&root, &id);
        std::os::unix::fs::symlink(&outside, root.join("library").join(&id)).unwrap();
        assert!(resource_target(&root, &format!("library-{id}")).is_none());
        fs::remove_dir_all(root.join("library")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("library")).unwrap();
        fs::create_dir(outside.join(&id)).unwrap();
        assert!(resource_target(&root, &format!("library-{id}")).is_none());
        fs::remove_dir_all(root).unwrap();
    }
}
