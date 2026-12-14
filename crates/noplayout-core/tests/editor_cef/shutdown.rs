//! Test-only native shutdown evidence; no change to the supervisor's grace period.
use noplayout_core::children::ChildHandle;
use noplayout_proto::Event;
use std::{path::PathBuf, time::Duration};
use tokio::sync::mpsc;

pub async fn diagnose(tree: &ChildHandle, events: &mut mpsc::UnboundedReceiver<Event>) {
    // Timestamp the exact editor-owned shutdown boundary, not a guess from sending Shutdown.
    loop {
        tokio::select! {
            _ = tree.wait_exit() => return,
            event = events.recv() => match event {
                Some(Event::Console { text, .. }) if text == "editor CEF shutdown begins" => break,
                None => return,
                _ => {},
            }
        }
    }
    tokio::select! {
        _ = tree.wait_exit() => return,
        _ = tokio::time::sleep(Duration::from_secs(3)) => {},
    }
    let Some(pid) = tree.pid else { return };
    let root = std::env::var_os("NOPLAYOUT_EDITOR_SHUTDOWN_EVIDENCE")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("editor-shutdown-samples"))
        .join(format!("{}-{pid}", noplayout_core::new_token()));
    if let Err(error) = std::fs::create_dir_all(&root) {
        eprintln!("editor sample directory failed: {error}");
        return;
    }
    // Walk descendants BEFORE sampling: the parent may die while collectors run.
    let mut pids = vec![pid];
    let mut index = 0;
    let discovery_deadline = std::time::Instant::now() + Duration::from_secs(1);
    while index < pids.len() && pids.len() < 64 && std::time::Instant::now() < discovery_deadline {
        if let Ok(Ok(output)) = tokio::time::timeout(
            discovery_deadline.saturating_duration_since(std::time::Instant::now()),
            tokio::process::Command::new("/usr/bin/pgrep")
                .kill_on_drop(true)
                .args(["-P", &pids[index].to_string()])
                .output(),
        )
        .await
        {
            for child in String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .filter_map(|s| s.parse::<u32>().ok())
            {
                if !pids.contains(&child) {
                    pids.push(child);
                }
            }
        }
        index += 1;
    }
    let mut jobs = tokio::task::JoinSet::new();
    for target in pids {
        let directory = root.clone();
        jobs.spawn(async move {
            let path = directory.join(format!("{target}.sample.txt"));
            let result = tokio::time::timeout(
                Duration::from_secs(5),
                tokio::process::Command::new("/usr/bin/sample")
                    .kill_on_drop(true)
                    .args([target.to_string(), "2".into(), "-file".into()])
                    .arg(&path)
                    .output(),
            )
            .await;
            let outcome = match result {
                Ok(Ok(output)) => format!(
                    "status={} exists={}\n{}",
                    output.status,
                    path.is_file(),
                    String::from_utf8_lossy(&output.stderr)
                ),
                other => format!(
                    "collector unavailable: {other:?}; exists={}",
                    path.is_file()
                ),
            };
            let _ = std::fs::write(directory.join(format!("{target}.status.txt")), &outcome);
            eprintln!("editor sample {}: {outcome}", path.display());
        });
    }
    while jobs.join_next().await.is_some() {}
}
