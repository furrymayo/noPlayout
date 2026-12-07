//! Startup rejects malformed SIZE before it can launch output/renderer processes.
use noplayout_core::{channels::HARNESS_ENV_NAMES, paths};
use std::{fs, process::Stdio, time::Duration};

#[tokio::test]
async fn size_only_bad_size_refuses_startup_with_main_message() {
    let root = std::env::temp_dir().join(format!("i2-size-{}", noplayout_core::new_token()));
    fs::create_dir_all(&root).unwrap();
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_noplayout-engine"));
    for key in HARNESS_ENV_NAMES {
        command.env_remove(key);
    }
    // No --port, RATE or NDI marker: SIZE alone must select the fallible harness path.
    let mut child = command
        .env(paths::ENV_DATA_DIR, &root)
        .env("NOPLAYOUT_SIZE", "bad")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let read = async {
        use tokio::io::AsyncReadExt;
        let mut text = String::new();
        let mut stderr = stderr;
        stderr.read_to_string(&mut text).await.unwrap();
        text
    };
    let (status, stderr) = tokio::time::timeout(Duration::from_secs(15), async {
        tokio::join!(child.wait(), read)
    })
    .await
    .expect("bad SIZE must terminate at startup");
    assert!(!status.unwrap().success());
    assert!(stderr.contains("refusing to start: NOPLAYOUT_SIZE=\"bad\" is not a supported size: use 1920x1080 or 3840x2160"), "{stderr}");
    fs::remove_dir_all(root).unwrap();
}
