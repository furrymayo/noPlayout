//! M5-specific kit: never invokes the old kit installer or changes its launchers.
use anyhow::{Context, Result, bail};
use std::{fs, process::Command};

fn with_restored_ui<T>(
    operation: impl FnOnce() -> Result<T>,
    restore: impl FnOnce() -> Result<()>,
) -> Result<T> {
    let outcome = operation();
    let restored = restore();
    if let Err(error) = &restored {
        eprintln!("M5 production UI restore failed: {error}");
    }
    let value = outcome?;
    restored?;
    Ok(value)
}

fn recovery_test_command(head: &str) -> Result<Command> {
    if head.len() != 40 || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("invalid recovery executable build head");
    }
    let mut command = super::cargo();
    command.env("NOPLAYOUT_BUILD_HEAD", head).args([
        "test",
        "--release",
        "--locked",
        "-p",
        "noplayout-core",
        "--test",
        "cef_designed_protocol",
        "--test",
        "designed_recovery",
        "--no-run",
        "--message-format=json-render-diagnostics",
    ]);
    Ok(command)
}

pub(super) fn kit(args: &[String]) -> Result<()> {
    if args == ["--dry-run"] {
        let mut command = Command::new("python3");
        command
            .arg(super::root().join("scripts/m5/kit.py"))
            .arg("dry-run");
        return super::status(command);
    }
    if !args.is_empty() {
        bail!("usage: cargo xtask kit-m5 [--dry-run]");
    }
    if !cfg!(target_os = "macos") {
        bail!("M5 operator kit requires macOS");
    }
    super::web()?;
    let mut gate = Command::new("node");
    gate.current_dir(super::root())
        .arg("scripts/m5/runtime-gate.mjs");
    super::status(gate)?;
    // Runtime gate precedes any costly native build and refuses the frozen A0 stub.
    let mut build = super::cargo();
    build.args([
        "build",
        "--release",
        "--locked",
        "-p",
        "noplayout-core",
        "-p",
        "noplayout-output",
        "-p",
        "noplayout-oracle",
        "-p",
        "noplayout-conformance",
    ]);
    super::status(build)?;
    super::bundle(true)?;
    with_restored_ui(
        || {
            let mut ui = super::npm();
            ui.args(["exec", "--", "vite", "build", "--mode", "m5-acceptance"]);
            super::status(ui)?;
            let mut app = super::cargo();
            app.args([
                "build",
                "--release",
                "--locked",
                "-p",
                "noplayout-app",
                "--features",
                "m5-acceptance",
            ]);
            super::status(app)
        },
        super::web,
    )?;
    // Read once BEFORE compiling both executables; use this same identity for the stage.
    let head = Command::new("git")
        .current_dir(super::root())
        .args(["rev-parse", "HEAD"])
        .output()?;
    if !head.status.success() {
        bail!("cannot read kit source head");
    }
    let head = String::from_utf8(head.stdout)?;
    let head = head.trim();
    let mut tests = recovery_test_command(head)?;
    let output = tests
        .output()
        .context("build R's exact M5 test executables")?;
    if !output.status.success() {
        bail!(
            "R's required CEF/recovery test executable build failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let destination = super::root().join("target/m5-tests");
    fs::create_dir_all(&destination)?;
    let mut names = std::collections::BTreeSet::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if value["reason"] != "compiler-artifact" || value["profile"]["test"] != true {
            continue;
        }
        let Some(name) = value["target"]["name"].as_str() else {
            continue;
        };
        if !["cef_designed_protocol", "designed_recovery"].contains(&name) {
            continue;
        }
        let Some(path) = value["executable"].as_str() else {
            continue;
        };
        fs::copy(path, destination.join(name))?;
        names.insert(name.to_owned());
    }
    if names.len() != 2 {
        bail!("R's required M5 test executables were not emitted");
    }
    let stage = super::root().join("target/kit").join(format!("m5-{head}"));
    let mut package = Command::new("python3");
    package
        .arg(super::root().join("scripts/m5/kit.py"))
        .args(["package", "--stage"])
        .arg(stage);
    super::status(package)
}

#[cfg(test)]
mod tests {
    use super::with_restored_ui;

    #[test]
    fn both_recovery_executables_receive_the_exact_validated_build_head() {
        let head = "0123456789abcdef0123456789abcdef01234567";
        let command = super::recovery_test_command(head).unwrap();
        let args: Vec<_> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            args.windows(2)
                .any(|a| a == ["--test", "cef_designed_protocol"])
        );
        assert!(
            args.windows(2)
                .any(|a| a == ["--test", "designed_recovery"])
        );
        assert!(args.contains(&"--no-run".to_owned()));
        assert!(
            command
                .get_envs()
                .any(|(key, value)| key == "NOPLAYOUT_BUILD_HEAD"
                    && value == Some(std::ffi::OsStr::new(head)))
        );
        for invalid in [
            "",
            "abc",
            "g123456789abcdef0123456789abcdef01234567",
            " 0123456789abcdef0123456789abcdef01234567",
        ] {
            assert!(super::recovery_test_command(invalid).is_err());
        }
    }

    #[test]
    fn production_ui_is_restored_after_a_failed_feature_build() {
        let calls = std::cell::RefCell::new(Vec::new());
        let result: anyhow::Result<()> = with_restored_ui(
            || {
                calls.borrow_mut().push("feature");
                anyhow::bail!("feature build negative control")
            },
            || {
                calls.borrow_mut().push("production");
                Ok(())
            },
        );
        assert!(result.unwrap_err().to_string().contains("negative control"));
        assert_eq!(*calls.borrow(), ["feature", "production"]);
    }

    #[test]
    fn failed_production_restore_cannot_be_a_successful_build() {
        let result = with_restored_ui(|| Ok(()), || anyhow::bail!("restore negative control"));
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("restore negative control")
        );
    }

    #[test]
    fn m5_wiring_never_calls_legacy_kit() {
        let source = include_str!("m5.rs");
        let body = source.split("#[cfg(test)]").next().unwrap();
        assert!(!body.contains("super::kit()"));
        assert!(body.contains("runtime-gate.mjs"));
        assert!(body.find("runtime-gate.mjs").unwrap() < body.find("super::bundle(true)").unwrap());
    }
}
