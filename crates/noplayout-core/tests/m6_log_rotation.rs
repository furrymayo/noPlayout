//! M6-Mac audit: exercise the production appender (not a duplicate builder) without waiting
//! for wall-clock midnight. Daily rotation itself is the pinned tracing-appender contract;
//! the source guard and dated filename below protect our selection of it.
use noplayout_core::{diagnostics, logging};

#[test]
fn production_daily_appender_prunes_to_fourteen_and_diagnostics_reads_its_newest_file() {
    // Isolate the global subscriber and its environment from the test runner. A caller's
    // RUST_LOG=off must not silently turn this logging proof into an empty file.
    if let Some(dir) = std::env::var_os("NOPLAYOUT_M6_LOG_TEST_DIR") {
        let guard = logging::init(std::path::Path::new(&dir), "engine").unwrap();
        tracing::info!("m6 current daily file");
        drop(guard);
        return;
    }
    let dir = std::env::temp_dir().join(format!("np-m6-log-{}", noplayout_core::new_token()));
    std::fs::create_dir_all(&dir).unwrap();
    for day in 1..=20 {
        std::fs::write(
            dir.join(format!("engine.2000-01-{day:02}.log")),
            format!("historical {day}\n"),
        )
        .unwrap();
    }
    std::fs::write(dir.join("unrelated.txt"), "keep this").unwrap();
    assert_eq!(
        logging::MAX_LOG_FILES,
        14,
        "audit retention, never retune it"
    );
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "production_daily_appender_prunes_to_fourteen_and_diagnostics_reads_its_newest_file",
        ])
        .env("NOPLAYOUT_M6_LOG_TEST_DIR", &dir)
        .env("RUST_LOG", "info")
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    let logs: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("engine.")
        })
        .collect();
    assert_eq!(logs.len(), 14);
    let newest = logs.iter().max().unwrap();
    let filename = newest.file_name().unwrap().to_str().unwrap();
    assert_eq!(filename.len(), "engine.2000-01-01.log".len());
    assert!(filename.ends_with(".log"));
    assert!(
        !filename.contains("2000-01"),
        "the production writer must use today's date"
    );
    assert!(diagnostics::tail_log(&dir, 1)[0].contains("m6 current daily file"));
    assert!(dir.join("unrelated.txt").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rust_entrypoints_have_no_independent_appender_and_engine_selects_daily_rotation() {
    let source = include_str!("../src/logging.rs");
    assert!(source.contains(".rotation(Rotation::DAILY)"));
    assert!(source.contains(".max_log_files(MAX_LOG_FILES)"));
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    for name in ["noplayout-app", "noplayout-output", "noplayout-renderer"] {
        let manifest = std::fs::read_to_string(root.join(name).join("Cargo.toml")).unwrap();
        assert!(
            !manifest.contains("tracing-appender"),
            "{name} acquired an independent appender: audit its rotation"
        );
        let mut dirs = vec![root.join(name).join("src")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    assert!(
                        !text.contains("logging::init(") && !text.contains("RollingFileAppender"),
                        "{} acquired file logging; audit retention",
                        path.display()
                    );
                }
            }
        }
    }
}
