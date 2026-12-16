//! M5-specific kit: never invokes the old kit installer or changes its launchers.
use anyhow::{Context, Result, bail};
use std::{fs, process::Command};

fn quiet_window() -> Result<()> {
    let Some(script) = std::env::var_os("NOPLAYOUT_M5_QUIET_WINDOW") else {
        return Ok(());
    };
    loop {
        let status = Command::new("bash").arg(&script).status()?;
        match status.code() {
            Some(0) => return Ok(()),
            Some(75) => {
                eprintln!("M5: quiet window remains held; calling the foreground waiter again")
            }
            _ => bail!("M5 quiet-window check failed: {status}"),
        }
    }
}

fn quiet_status(command: Command) -> Result<()> {
    quiet_window()?;
    super::status(command)
}

fn ordinary_web() -> Result<()> {
    quiet_window()?;
    super::web()
}

fn recovery_engine_command(hooks: bool) -> Command {
    let mut command = super::cargo();
    command.args([
        "build",
        "--release",
        "--locked",
        "-p",
        "noplayout-core",
        "--bin",
        "noplayout-engine",
    ]);
    if hooks {
        command.env("NOPLAYOUT_M5_TEST_HOOKS", "1");
    } else {
        command.env_remove("NOPLAYOUT_M5_TEST_HOOKS");
    }
    command
}

fn build_recovery_engine() -> Result<()> {
    let outcome: Result<()> = (|| {
        quiet_status(recovery_engine_command(true))?;
        let destination = super::root().join("target/m5-tests/noplayout-engine-recovery");
        fs::create_dir_all(destination.parent().context("recovery engine parent")?)?;
        fs::copy(
            super::profile_dir(true).join("noplayout-engine"),
            destination,
        )?;
        Ok(())
    })();
    // Restore ordinary release output even if the instrumented build or copy failed.
    let restored = quiet_status(recovery_engine_command(false));
    if let Err(error) = &restored {
        eprintln!("M5 ordinary engine restore failed: {error}");
    }
    outcome?;
    restored
}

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
        return quiet_status(command);
    }
    let candidate = args == ["--candidate"];
    if !args.is_empty() && !candidate {
        bail!("usage: cargo xtask kit-m5 [--dry-run | --candidate]");
    }
    if !cfg!(target_os = "macos") {
        bail!("M5 operator kit requires macOS");
    }
    ordinary_web()?;
    let mut gate = Command::new("node");
    gate.current_dir(super::root())
        .arg("scripts/m5/runtime-gate.mjs");
    quiet_status(gate)?;
    // Runtime gate precedes any costly native build and refuses the frozen A0 stub.
    let mut build = super::cargo();
    build.env_remove("NOPLAYOUT_M5_TEST_HOOKS").args([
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
    quiet_status(build)?;
    quiet_window()?;
    super::bundle(true)?;
    with_restored_ui(
        || {
            let mut ui = super::npm();
            ui.args(["exec", "--", "vite", "build", "--mode", "m5-acceptance"]);
            quiet_status(ui)?;
            let mut app = super::cargo();
            app.env_remove("NOPLAYOUT_M5_TEST_HOOKS").args([
                "build",
                "--release",
                "--locked",
                "-p",
                "noplayout-app",
                "--features",
                "m5-acceptance",
            ]);
            quiet_status(app)
        },
        ordinary_web,
    )?;
    build_recovery_engine()?;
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
    quiet_window()?;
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
    // Acceptance-only executable helpers; the installed operator kit never
    // compiles a bridge or searches a developer's target directory.
    quiet_window()?;
    let transport = super::cargo()
        .args([
            "test",
            "--release",
            "--locked",
            "-p",
            "noplayout-oracle",
            "--test",
            "m5_capture_pair",
            "--test",
            "m5_ndi_transport",
            "--test",
            "m5_coload_transport",
            "--no-run",
            "--message-format=json-render-diagnostics",
        ])
        .output()?;
    if !transport.status.success() {
        bail!(
            "M5 capture transport executable build failed: {}",
            String::from_utf8_lossy(&transport.stderr)
        );
    }
    let mut transports = std::collections::BTreeSet::new();
    for line in String::from_utf8_lossy(&transport.stdout).lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(name) = value["target"]["name"].as_str() else {
            continue;
        };
        if value["reason"] != "compiler-artifact"
            || value["profile"]["test"] != true
            || !["m5_capture_pair", "m5_ndi_transport", "m5_coload_transport"].contains(&name)
        {
            continue;
        }
        let Some(path) = value["executable"].as_str() else {
            continue;
        };
        fs::copy(path, destination.join(name))?;
        transports.insert(name.to_owned());
    }
    if transports.len() != 3 {
        bail!("M5 capture transport executables were not emitted");
    }
    let stage = super::root().join("target/kit").join(format!("m5-{head}"));
    let mut package = Command::new("python3");
    package
        .arg(super::root().join("scripts/m5/kit.py"))
        .args(["package", "--stage"])
        .arg(stage);
    if candidate {
        package.arg("--candidate");
    }
    quiet_status(package)
}

#[cfg(test)]
mod tests {
    use super::with_restored_ui;

    #[test]
    fn recovery_engine_build_opt_in_is_not_inherited_by_ordinary_engine() {
        for hooks in [true, false] {
            let command = super::recovery_engine_command(hooks);
            assert!(
                command
                    .get_envs()
                    .any(|(key, value)| key == "NOPLAYOUT_M5_TEST_HOOKS"
                        && value == hooks.then_some(std::ffi::OsStr::new("1")))
            );
            let args: Vec<_> = command
                .get_args()
                .map(|v| v.to_string_lossy().into_owned())
                .collect();
            assert!(args.windows(2).any(|a| a == ["--bin", "noplayout-engine"]));
        }
    }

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
