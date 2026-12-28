//! `cargo xtask <command>` (PLAN §2.2, §7 M0 task 6).
//!
//! ```text
//! cargo xtask cef                export the pinned CEF for this machine into $CEF_PATH
//! cargo xtask web                npm ci (when needed) + npm run build in web/
//! cargo xtask dmg [--release]    build/sign the macOS arm64 application and UDZO disk image
//! cargo xtask bundle [--release] build the renderer; on macOS make its dev app bundle
//! cargo xtask self-test [--release]  build everything headless and run `noplayout-engine --self-test`
//! cargo xtask run [--release]    build everything and open the noPlayout app
//! cargo xtask preflight          run the local checks a CI lane cannot, write target/preflight/*.json
//! cargo xtask licences           E-032: nothing copyleft in noplayout-renderer's tree, on every target
//! ```

#[cfg(any(target_os = "macos", test))]
mod dmg;

use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The `cef` / `export-cef-dir` crate pin (PLAN §3). A test checks it against Cargo.toml.
const CEF_CRATE_VERSION: &str = "156.7.0+156.0.31";
/// The CEF release inside that crate version (the build metadata), used in directory names.
const CEF_VERSION: &str = "156.0.31";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let release = args.iter().any(|a| a == "--release");
    match args.first().map(String::as_str) {
        Some("cef") => cef(),
        Some("web") => web(),
        Some("bundle") => bundle(release).map(|_| ()),
        Some("dmg") => {
            #[cfg(not(target_os = "macos"))]
            {
                eprintln!("macOS only");
                std::process::exit(2);
            }
            #[cfg(target_os = "macos")]
            {
                if args[1..].iter().any(|a| a != "--release") || args.len() > 2 {
                    eprintln!("usage: cargo xtask dmg [--release]");
                    std::process::exit(2);
                }
                dmg::build(release)
            }
        }
        Some("kit") => kit(),
        Some("self-test") => self_test(release).map(|_| ()),
        Some("conformance") => conformance(release, &args[1..]),
        Some("run") => run(release),
        Some("preflight") => preflight(),
        Some("licences") => licences(),
        _ => {
            eprintln!(
                "usage: cargo xtask <cef | web | bundle | dmg | kit | self-test | conformance | run | preflight | licences> [--release]"
            );
            std::process::exit(2);
        }
    }
}

fn root() -> PathBuf {
    // crates/xtask → workspace root
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("xtask lives two levels below the workspace root")
        .to_path_buf()
}

fn host_target() -> &'static str {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "aarch64-apple-darwin"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "x86_64-apple-darwin"
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "x86_64-pc-windows-msvc"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "x86_64-unknown-linux-gnu"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        // Not a product target (PLAN §8.1); kept so ARM Linux containers can run the dev tasks.
        "aarch64-unknown-linux-gnu"
    } else {
        "unsupported"
    }
}

/// cef-dll-sys's directory name for a target (`cef_<os>_<arch>`).
fn cef_os_arch(target: &str) -> Result<&'static str> {
    Ok(match target {
        "aarch64-apple-darwin" => "cef_macos_aarch64",
        "x86_64-apple-darwin" => "cef_macos_x86_64",
        "x86_64-pc-windows-msvc" => "cef_windows_x86_64",
        "x86_64-unknown-linux-gnu" => "cef_linux_x86_64",
        "aarch64-unknown-linux-gnu" => "cef_linux_aarch64",
        other => bail!("no CEF build for target {other}"),
    })
}

/// `$CEF_PATH`, else `<root>/target/cef` (the same default as `.cargo/config.toml`).
fn cef_root() -> PathBuf {
    std::env::var_os("CEF_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| root().join("target").join("cef"))
}

fn cef_dir() -> Result<PathBuf> {
    Ok(cef_root()
        .join(CEF_VERSION)
        .join(cef_os_arch(host_target())?))
}

fn cargo() -> Command {
    let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    c.current_dir(root());
    c
}

fn npm() -> Command {
    let mut c = Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" });
    c.current_dir(root().join("web"));
    c
}

fn status(mut cmd: Command) -> Result<()> {
    eprintln!("xtask: {cmd:?}");
    let st = cmd
        .status()
        .with_context(|| format!("could not run {cmd:?}"))?;
    if !st.success() {
        bail!("{cmd:?} failed with {st}");
    }
    Ok(())
}

fn profile_dir(release: bool) -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root().join("target"));
    target.join(if release { "release" } else { "debug" })
}

/// Export the pinned CEF into `$CEF_PATH/<version>/<os_arch>` with export-cef-dir (installed
/// into target/tools on first use), the layout cef-dll-sys's build script looks for. CI caches
/// that directory.
fn cef() -> Result<()> {
    let dir = cef_dir()?;
    if dir.join("archive.json").exists() {
        eprintln!("xtask: CEF {CEF_VERSION} already at {}", dir.display());
        return Ok(());
    }
    let tools = root().join("target").join("tools");
    let exe = tools
        .join("bin")
        .join(format!("export-cef-dir{}", std::env::consts::EXE_SUFFIX));
    if !exe.exists() {
        let mut install = cargo();
        install.args(["install", "--locked", "--root"]);
        install.arg(&tools);
        install.args([
            "--version",
            &format!("={CEF_CRATE_VERSION}"),
            "export-cef-dir",
        ]);
        status(install)?;
    }
    std::fs::create_dir_all(dir.parent().expect("versioned dir has a parent"))?;
    let mut export = Command::new(&exe);
    export.args(["--force", "--target", host_target()]);
    export.arg(&dir);
    status(export)?;
    if !dir.join("archive.json").exists() {
        bail!(
            "export-cef-dir finished but {} has no archive.json",
            dir.display()
        );
    }
    eprintln!("xtask: CEF {CEF_VERSION} exported to {}", dir.display());
    Ok(())
}

/// Build the Svelte UI into web/dist/ui (the app embeds it at compile time).
fn web() -> Result<()> {
    if !root().join("web").join("node_modules").exists() {
        let mut ci = npm();
        ci.arg("ci");
        status(ci)?;
    }
    let mut build = npm();
    build.args(["run", "build"]);
    status(build)
}

/// `cargo xtask kit`: the timing kit (D-020) for a Mac with no Rust toolchain: release
/// binaries (with S7a's and S7b's harnesses in `noplayout-conformance`), the renderer bundle,
/// the desktop app (`bin/noplayout-app`, web UI embedded; ADR 0112 §4, `RUN-M2-NATIVE.command`),
/// the host runtime, the fixtures, `m1-timing.command` (S1a, S2, memory and S7a in one results
/// JSON) and `m2-timing.command` with its `RUN-*.command` wrappers (S1b, the receiver-side
/// fault check, S3 and S7b; M2 tasks 7–9), as `target/kit/noplayout-m1-kit-<target>/` plus a
/// `.tar.gz` of it. The M2 half also carries a `fault-inject` output process
/// (`bin/fault-inject/`, built apart so the shipped `bin/noplayout-output` never has the
/// feature) and the two receiver-side oracle test executables (`bin/tests/`). macOS only for
/// now: the binding timing gates run on macOS (D-019, D-020).
fn kit() -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!("the timing kit is macOS-only (D-019, D-020)");
    }
    let mut build = cargo();
    build.args([
        "build",
        "--release",
        "--locked",
        "--package",
        "noplayout-core",
        "--package",
        "noplayout-output",
        "--package",
        "noplayout-oracle",
        "--package",
        "noplayout-conformance",
    ]);
    status(build)?;
    bundle(true)?;
    let fault_exe = build_fault_output(true)?;
    let tests = build_test_executables()?;
    let root = root();
    // Always rebuild: the app embeds web/dist/ui at compile time, so a dist left from an
    // earlier build ships an old UI under a new VERSION (kits m1-495 and m1-499 carried
    // the UI of 19:06, without M4-FU1, D-056 or the UI trace).
    web()?;
    for built in ["web/dist/host/ograf-host.js", "web/dist/ui/index.html"] {
        if !root.join(built).exists() {
            bail!("the web build did not produce {built}");
        }
    }
    // The desktop app (ADR 0112 §4): the release `noplayout-app` embeds `web/dist/ui` at build
    // time (`custom-protocol`), so it is built after the web step, and it launches the engine
    // next to its own executable, so `bin/noplayout-app` runs the kit's engine, renderer and
    // output. `RUN-M2-NATIVE.command` is its driver.
    let mut app = cargo();
    app.args([
        "build",
        "--release",
        "--locked",
        "--package",
        "noplayout-app",
    ]);
    status(app)?;
    let target = host_target();
    let name = format!("noplayout-m1-kit-{target}");
    let base = root.join("target").join("kit");
    let dest = base.join(&name);
    if dest.exists() {
        // Keep earlier runs' results: they are evidence, the rest of the kit is rebuilt.
        let results = dest.join("results");
        if results.exists() {
            let keep = base.join("results");
            std::fs::create_dir_all(&keep)?;
            for entry in std::fs::read_dir(&results)? {
                let entry = entry?;
                std::fs::rename(entry.path(), keep.join(entry.file_name()))?;
            }
        }
        std::fs::remove_dir_all(&dest)?;
    }
    let bin = dest.join("bin");
    std::fs::create_dir_all(&bin)?;
    // `ditto` keeps the framework's symlinks and the bundles' code signatures.
    let ditto = |from: &Path, to: &Path| -> Result<()> {
        let mut c = Command::new("ditto");
        c.arg(from).arg(to);
        status(c)
    };
    let profile = profile_dir(true);
    // noplayout-conformance carries S7a's harness (`noplayout-conformance s7a`, task 8).
    for exe in [
        "noplayout-engine",
        "noplayout-output",
        "noplayout-oracle",
        "noplayout-conformance",
        "noplayout-app",
    ] {
        ditto(&profile.join(exe), &bin.join(exe))?;
    }
    ditto(
        &profile.join("noplayout-renderer.app"),
        &bin.join("noplayout-renderer.app"),
    )?;
    // M4-F: a small native app wrapper, using the same release app executable (no new product
    // code or launch profile). Its engine is selected by the isolated show launcher's env.
    let show_app = bin.join("noPlayout.app/Contents");
    ditto(
        &profile.join("noplayout-app"),
        &show_app.join("MacOS/noplayout-app"),
    )?;
    std::fs::write(
        show_app.join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>noplayout-app</string>
<key>CFBundleIdentifier</key><string>org.noplayout.show-kit</string>
<key>CFBundleName</key><string>noPlayout</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
"#,
    )?;
    ditto(&root.join("web/dist/host"), &bin.join("host"))?;
    for f in [
        "frame-oracle",
        "recovery-probe",
        "basketball-ograf-package",
        "test-shows",
    ] {
        ditto(
            &root.join("fixtures").join(f),
            &dest.join("fixtures").join(f),
        )?;
    }
    // The repo-only mid-intro fixture (`k3a-mid-intro`, ADR 0079 × D-030), at its repo path so the
    // harness's `../tests/conformance/fixtures/long-intro` (relative to `--fixtures`) resolves
    // from the kit too. A new repo-only mid-intro fixture must be added here as well.
    ditto(
        &root.join("tests/conformance/fixtures/long-intro"),
        &dest.join("tests/conformance/fixtures/long-intro"),
    )?;
    let mid_intro = dest.join("fixtures/../tests/conformance/fixtures/long-intro");
    if !mid_intro.is_dir() {
        bail!(
            "kit: the k3a-mid-intro fixture did not land at {} (the harness resolves it relative \
             to <kit>/fixtures); `recovery/k3a-mid-intro` would not run from this kit",
            mid_intro.display()
        );
    }
    ditto(
        &root.join("scripts/dev-oracle-run.sh"),
        &dest.join("scripts/dev-oracle-run.sh"),
    )?;
    ditto(
        &root.join("scripts/m1-timing.command"),
        &dest.join("m1-timing.command"),
    )?;
    // M2 (tasks 7–9): the receiver-side oracle rows, the fault check, S3 and S7b.
    ditto(
        &root.join("scripts/dev-ndi-oracle-run.sh"),
        &dest.join("scripts/dev-ndi-oracle-run.sh"),
    )?;
    ditto(
        &root.join("scripts/m2-timing.command"),
        &dest.join("m2-timing.command"),
    )?;
    // ADR 0112: the publication scanner travels with the kit so a results folder can be scanned
    // (and redacted) on the Mac that made it, before it goes anywhere.
    ditto(
        &root.join("scripts/evidence-scan.py"),
        &dest.join("scripts/evidence-scan.py"),
    )?;
    for f in [
        "show-api.sh",
        "lib/monitor-probe.py",
        "lib/show-driver.py",
        "lib/show_calibration.py",
        "lib/show_keys.py",
        "lib/show-kit.py",
        "lib/show_fixtures.py",
        "lib/s1_common.py",
        "lib/s1-rows.py",
        "lib/s1-clock-load.py",
    ] {
        ditto(&root.join("scripts").join(f), &dest.join("scripts").join(f))?;
    }
    ditto(
        &root.join("docs/test-shows/basketball-show.md"),
        &dest.join("docs/test-shows/basketball-show.md"),
    )?;
    for entry in std::fs::read_dir(root.join("scripts/kit"))? {
        let entry = entry?;
        ditto(&entry.path(), &dest.join(entry.file_name()))?;
    }
    ditto(
        &fault_exe,
        &bin.join("fault-inject").join("noplayout-output"),
    )?;
    for (name, exe) in &tests {
        ditto(exe, &bin.join("tests").join(name))?;
    }
    let version = format!(
        "{} {}\n",
        git(&["describe", "--tags", "--always", "--dirty"]).unwrap_or_else(|| "unknown".into()),
        target
    );
    std::fs::write(dest.join("VERSION"), version)?;
    let mut paths = Command::new("python3");
    paths.arg(dest.join("scripts/lib/show-kit.py"));
    paths.arg("--check-paths").arg(&dest);
    status(paths)?;
    let mut tar = Command::new("tar");
    tar.arg("-czf")
        .arg(base.join(format!("{name}.tar.gz")))
        .arg("-C")
        .arg(&base)
        .arg(&name);
    status(tar)?;
    eprintln!(
        "xtask: kit at {} (+ .tar.gz); run m1-timing.command or a RUN-*.command from Finder on the target Mac",
        dest.display()
    );
    Ok(())
}

/// A `noplayout-output` with the `fault-inject` feature, built into its own target directory
/// (`target/fault-inject/<profile>/`) so the shipped binaries never carry the feature (PLAN
/// §5.5 Tests). Returns its path.
fn build_fault_output(release: bool) -> Result<PathBuf> {
    let fault_dir = profile_dir(release)
        .parent()
        .map_or_else(|| root().join("target"), Path::to_path_buf)
        .join("fault-inject");
    let mut fault = cargo();
    fault.args([
        "build",
        "--locked",
        "--package",
        "noplayout-output",
        "--features",
        "fault-inject",
        "--target-dir",
    ]);
    fault.arg(&fault_dir);
    if release {
        fault.arg("--release");
    }
    status(fault)?;
    Ok(fault_dir
        .join(if release { "release" } else { "debug" })
        .join(format!("noplayout-output{}", std::env::consts::EXE_SUFFIX)))
}

/// The receiver-side oracle test executables for the kit (`cargo test --no-run --release`):
/// `ndi_oracle` (the oracle crate's end-to-end test) and `noplayout-output-tests` (the output
/// process's unit tests, whose `ndi_oracle_tests` run the eight faults through `NdiSink` at an
/// in-process receiver). Found through cargo's JSON messages.
fn build_test_executables() -> Result<Vec<(&'static str, PathBuf)>> {
    let mut cmd = cargo();
    cmd.args([
        "test",
        "--release",
        "--locked",
        "--no-run",
        "--message-format=json",
        "--package",
        "noplayout-oracle",
        "--package",
        "noplayout-output",
    ]);
    cmd.stderr(std::process::Stdio::inherit());
    let out = cmd.output().context("cargo test --no-run")?;
    if !out.status.success() {
        bail!("cargo test --no-run failed ({})", out.status);
    }
    let mut found = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if v["reason"] != "compiler-artifact" || v["profile"]["test"] != true {
            continue;
        }
        let Some(exe) = v["executable"].as_str() else {
            continue;
        };
        let name = v["target"]["name"].as_str().unwrap_or("");
        let kinds = v["target"]["kind"].as_array().cloned().unwrap_or_default();
        let is = |k: &str| kinds.iter().any(|x| x == k);
        if name == "ndi_oracle" && is("test") {
            found.push(("ndi_oracle", PathBuf::from(exe)));
        } else if name == "noplayout-output" && is("bin") {
            found.push(("noplayout-output-tests", PathBuf::from(exe)));
        }
    }
    if found.len() != 2 {
        bail!("expected the ndi_oracle and noplayout-output test executables, found {found:?}");
    }
    Ok(found)
}

/// Build the renderer and, on macOS, assemble `noplayout-renderer.app` with the CEF framework
/// and the four helper apps next to the other binaries (spike S5). Returns the renderer path.
fn bundle(release: bool) -> Result<PathBuf> {
    let mut build = cargo();
    build.args(["build", "--package", "noplayout-renderer"]);
    if release {
        build.arg("--release");
    }
    status(build)?;
    let dir = profile_dir(release);
    bundle_platform(&dir)
}

#[cfg(target_os = "macos")]
fn bundle_platform(dir: &Path) -> Result<PathBuf> {
    use cef::build_util::mac::{BundleInfo, bundle};
    let version = semver::Version::parse(env!("CARGO_PKG_VERSION"))?;
    let info = BundleInfo::new(
        "noplayout-renderer",
        "org.noplayout.renderer",
        "noPlayout Renderer",
        "English",
        version,
    );
    let app = bundle(
        dir,
        dir,
        "noplayout-renderer",
        "noplayout-renderer",
        None,
        info,
    )
    .map_err(|e| anyhow::anyhow!("bundling the renderer failed: {e:?}"))?;
    let exe = app
        .join("Contents")
        .join("MacOS")
        .join("noplayout-renderer");
    eprintln!("xtask: renderer bundle at {}", app.display());
    Ok(exe)
}

#[cfg(not(target_os = "macos"))]
fn bundle_platform(dir: &Path) -> Result<PathBuf> {
    // CEF has to sit next to the renderer on Windows and Linux (the Linux renderer carries
    // RUNPATH $ORIGIN). cef-dll-sys tries to copy it there, but it finds the target directory by
    // walking up from OUT_DIR, which lands in `<profile>/build/` with this Cargo's build-dir
    // layout; so place the runtime ourselves.
    copy_cef_runtime(&cef_dir()?, dir)?;
    Ok(dir.join(format!(
        "noplayout-renderer{}",
        std::env::consts::EXE_SUFFIX
    )))
}

/// Copy the CEF runtime (top-level files and `locales/`) from `cef` into `dest`, skipping files
/// that are already there with the same size.
#[cfg(not(target_os = "macos"))]
fn copy_cef_runtime(cef: &Path, dest: &Path) -> Result<()> {
    fn copy_files(src: &Path, dest: &Path) -> Result<usize> {
        std::fs::create_dir_all(dest)?;
        let mut copied = 0;
        for entry in std::fs::read_dir(src).with_context(|| format!("reading {}", src.display()))? {
            let entry = entry?;
            let meta = entry.metadata()?;
            if !meta.is_file() {
                continue;
            }
            let to = dest.join(entry.file_name());
            if std::fs::metadata(&to).is_ok_and(|m| m.len() == meta.len()) {
                continue;
            }
            std::fs::copy(entry.path(), &to).with_context(|| {
                format!("copying {} to {}", entry.path().display(), to.display())
            })?;
            copied += 1;
        }
        Ok(copied)
    }
    if !cef.join("archive.json").exists() {
        bail!("no CEF at {}; run `cargo xtask cef`", cef.display());
    }
    let n = copy_files(cef, dest)? + copy_files(&cef.join("locales"), &dest.join("locales"))?;
    eprintln!(
        "xtask: CEF runtime next to the renderer in {} ({n} files copied)",
        dest.display()
    );
    Ok(())
}

fn build_headless(release: bool) -> Result<PathBuf> {
    let mut build = cargo();
    build.args([
        "build",
        "--package",
        "noplayout-core",
        "--package",
        "noplayout-output",
    ]);
    if release {
        build.arg("--release");
    }
    status(build)?;
    bundle(release)?;
    Ok(profile_dir(release).join(format!("noplayout-engine{}", std::env::consts::EXE_SUFFIX)))
}

/// `cargo xtask conformance [--release] [conformance | negative | pixels | recovery] [--bless] [--only NAME]`: M1
/// tasks 9 and 10 (`tests/conformance`) against freshly built engine, output and renderer. The
/// host runtime must be built (`cargo xtask web`); on Linux run it under `xvfb-run`.
fn conformance(release: bool, rest: &[String]) -> Result<()> {
    build_headless(release)?;
    let mut build = cargo();
    build.args(["build", "--locked", "--package", "noplayout-conformance"]);
    if release {
        build.arg("--release");
    }
    status(build)?;
    if !root().join("web/dist/host/renderer.html").exists() {
        web()?;
    }
    // recovery/output-recycle's K5 case needs an output process that can block `submit`
    // (PLAN §5.4 Tests); it is built apart so the shipped binaries never carry the feature.
    let fault_exe = build_fault_output(release)?;
    let exe = profile_dir(release).join(format!(
        "noplayout-conformance{}",
        std::env::consts::EXE_SUFFIX
    ));
    let mut run = Command::new(exe);
    run.env("NOPLAYOUT_CONFORMANCE_FAULT_OUTPUT", fault_exe);
    run.args(rest.iter().filter(|a| *a != "--release"));
    status(run)
}

/// Build engine, output and renderer, then run the engine's headless self-test.
fn self_test(release: bool) -> Result<String> {
    let engine = build_headless(release)?;
    eprintln!("xtask: {} --self-test", engine.display());
    let out = Command::new(&engine)
        .arg("--self-test")
        .output()
        .with_context(|| format!("could not run {}", engine.display()))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    print!("{text}");
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    if !out.status.success() {
        bail!("self-test failed ({})", out.status);
    }
    Ok(text)
}

/// Build everything and open the app; the app starts (or attaches to) the engine.
fn run(release: bool) -> Result<()> {
    web()?;
    build_headless(release)?;
    let mut build = cargo();
    build.args(["build", "--package", "noplayout-app"]);
    if release {
        build.arg("--release");
    }
    status(build)?;
    let app = profile_dir(release).join(format!("noplayout-app{}", std::env::consts::EXE_SUFFIX));
    status(Command::new(app))
}

#[derive(Serialize)]
struct PreflightCheck {
    name: &'static str,
    /// `pass`, `fail` or `skipped`.
    result: &'static str,
    detail: String,
}

#[derive(Serialize)]
struct Preflight {
    os: &'static str,
    arch: &'static str,
    target: &'static str,
    commit: String,
    dirty: bool,
    cef: &'static str,
    created_unix: u64,
    checks: Vec<PreflightCheck>,
}

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// One preflight check from the conformance harness's `report.json`: the `pixels/` cases, or
/// every other case. Pass only with every case ok; the detail names the failing cases, the
/// `pending` ones and the D-024 re-runs.
fn harness_check(name: &'static str, report: &serde_json::Value, pixels: bool) -> PreflightCheck {
    let mine = |n: &str| n.starts_with("pixels/") == pixels;
    let results: Vec<&serde_json::Value> = report["results"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|r| r["name"].as_str().is_some_and(mine))
                .collect()
        })
        .unwrap_or_default();
    let failed: Vec<&str> = results
        .iter()
        .filter(|r| r["failures"].as_array().is_some_and(|f| !f.is_empty()))
        .filter_map(|r| r["name"].as_str())
        .collect();
    let pending: Vec<&str> = report["pending"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| p["name"].as_str())
                .filter(|n| mine(n))
                .collect()
        })
        .unwrap_or_default();
    let reruns = report["reruns"].as_array().map_or(0, |a| {
        a.iter()
            .filter(|r| r["name"].as_str().is_some_and(mine))
            .count()
    });
    let mut detail = format!(
        "{} cases, {} failed, {} pending, {reruns} D-024 re-runs",
        results.len(),
        failed.len(),
        pending.len()
    );
    if !failed.is_empty() {
        detail.push_str(&format!("; FAIL: {}", failed.join(", ")));
    }
    if !pending.is_empty() {
        detail.push_str(&format!("; pending: {}", pending.join(", ")));
    }
    PreflightCheck {
        name,
        result: if results.is_empty() || !failed.is_empty() {
            "fail"
        } else {
            "pass"
        },
        detail,
    }
}

/// Run the local checks a hosted lane cannot (R13, PLAN §8.2) and record them.
fn preflight() -> Result<()> {
    let commit = git(&["rev-parse", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let dirty = git(&["status", "--porcelain"]).is_some_and(|s| !s.is_empty());
    let mut checks = Vec::new();

    let st = self_test(true);
    checks.push(PreflightCheck {
        name: "cef-self-test",
        result: if st.is_ok() { "pass" } else { "fail" },
        detail: match &st {
            Ok(text) => text
                .lines()
                .filter(|l| l.contains("PASS") || l.contains("FAIL"))
                .collect::<Vec<_>>()
                .join("\n"),
            Err(e) => format!("{e:#}"),
        },
    });
    // The real harness, as `cargo xtask conformance --release` runs it; its report.json splits
    // into the CEF conformance check (conformance, negative controls, recovery) and the pixel
    // goldens (Windows done-when (a): "by CI or `preflight`").
    let report_path = root().join("target/conformance/report.json");
    let _ = std::fs::remove_file(&report_path);
    let run = conformance(true, &["all".to_owned()]);
    let report = std::fs::read(&report_path)
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
    for (name, pixels) in [("cef-conformance", false), ("pixel-goldens", true)] {
        checks.push(match &report {
            Some(r) => harness_check(name, r, pixels),
            None => PreflightCheck {
                name,
                result: "fail",
                detail: match &run {
                    Err(e) => format!("the harness did not report: {e:#}"),
                    Ok(()) => "the harness did not write target/conformance/report.json".into(),
                },
            },
        });
    }
    checks.push(PreflightCheck {
        name: "ndi-loopback",
        result: "skipped",
        detail: "not built yet; arrives in M2".into(),
    });
    checks.push(PreflightCheck {
        name: "timing-s1",
        result: "skipped",
        detail: "run the timing kit (scripts/m1-timing.command: S1a, S2, S7a) on the reference \
                 machine (D-020); preflight does not time"
            .into(),
    });

    let report = Preflight {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        target: host_target(),
        commit: commit.clone(),
        dirty,
        cef: CEF_VERSION,
        created_unix: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        checks,
    };
    let dir = root().join("target").join("preflight");
    std::fs::create_dir_all(&dir)?;
    let short = commit.get(..12).unwrap_or(&commit);
    let path = dir.join(format!(
        "{}-{}-{short}.json",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    std::fs::write(&path, serde_json::to_string_pretty(&report)? + "\n")?;
    println!("xtask: preflight written to {}", path.display());
    if report.checks.iter().any(|c| c.result == "fail") {
        bail!("preflight has failing checks");
    }
    if dirty {
        eprintln!("xtask: warning: the working tree is dirty; the file names HEAD {short}");
    }
    Ok(())
}

/// Every target we ship (PLAN §8.1 lanes).
const TARGETS: [&str; 4] = [
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
];

/// Licence identifiers that count as copyleft for E-032's renderer rule.
const COPYLEFT: [&str; 6] = ["GPL", "LGPL", "AGPL", "MPL", "EPL", "CDDL"];

/// True when an SPDX expression names a copyleft licence as a whole word (`MPL-2.0`, `LGPL-2.1+`),
/// not as part of another word.
fn is_copyleft(expr: &str) -> bool {
    expr.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| COPYLEFT.contains(&word))
}

/// E-032: `cargo deny` gates the whole graph; this adds "nothing copyleft at all in
/// noplayout-renderer", which cargo-deny cannot scope to one crate.
fn licences() -> Result<()> {
    let mut bad = Vec::new();
    for target in TARGETS {
        let out = Command::new(env!("CARGO"))
            .args([
                "tree",
                "--locked",
                "-p",
                "noplayout-renderer",
                "--target",
                target,
            ])
            .args(["-e", "normal,build", "--prefix", "none", "-f", "{p}\t{l}"])
            .current_dir(root())
            .output()
            .context("running cargo tree")?;
        if !out.status.success() {
            bail!(
                "cargo tree failed for {target}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if let Some((pkg, licence)) = line.split_once('\t')
                && is_copyleft(licence)
            {
                bad.push(format!("{target}: {pkg} ({licence})"));
            }
        }
    }
    bad.sort();
    bad.dedup();
    if !bad.is_empty() {
        bail!(
            "copyleft in noplayout-renderer's dependency tree (E-032):\n  {}",
            bad.join("\n  ")
        );
    }
    println!(
        "xtask: noplayout-renderer has no copyleft dependencies on {} targets",
        TARGETS.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copyleft_words_match_whole_identifiers_only() {
        assert!(is_copyleft("MPL-2.0"));
        assert!(is_copyleft("MIT OR LGPL-2.1+"));
        assert!(!is_copyleft("MIT OR Apache-2.0"));
        assert!(!is_copyleft("thiserror-impl MIT"));
        assert!(!is_copyleft("Apache-2.0 WITH LLVM-exception"));
    }

    #[test]
    fn cef_pins_match_the_workspace_manifest_and_lock() {
        let (semver, build) = CEF_CRATE_VERSION.split_once('+').unwrap();
        assert_eq!(build, CEF_VERSION);
        let manifest = std::fs::read_to_string(root().join("Cargo.toml")).unwrap();
        let pin = format!("cef = {{ version = \"={semver}\" }}");
        assert!(manifest.contains(&pin), "Cargo.toml must pin {pin}");
        let lock = std::fs::read_to_string(root().join("Cargo.lock"))
            .unwrap()
            .replace("\r\n", "\n");
        for krate in ["cef", "cef-dll-sys"] {
            let entry = format!("name = \"{krate}\"\nversion = \"{CEF_CRATE_VERSION}\"");
            assert!(
                lock.contains(&entry),
                "Cargo.lock must hold {krate} {CEF_CRATE_VERSION}"
            );
        }
    }

    /// ADR 0109: the engine supplies the first-air timing profile (`tc-pacer`, compositor pin)
    /// to its children on macOS arm64 when the knobs are absent. CI must not inherit that: the
    /// 3-vCPU runners starve CEF under a time-constraint pacer (ADR 0071), so the workflow sets
    /// both knobs explicitly at the top level, where every lane and step inherits them.
    #[test]
    fn ci_workflow_sets_the_timing_knobs_explicitly() {
        let text = std::fs::read_to_string(root().join(".github/workflows/ci.yml"))
            .unwrap()
            .replace("\r\n", "\n");
        let mut lines = text.lines();
        lines
            .find(|l| *l == "env:")
            .expect("ci.yml has a top-level env: block");
        let block: Vec<&str> = lines
            .take_while(|l| l.is_empty() || l.starts_with(' ') || l.starts_with('#'))
            .collect();
        for want in [
            r#"NOPLAYOUT_RT_POLICY: "qos""#,
            r#"NOPLAYOUT_CEF_PIN_FRAMES: "0""#,
        ] {
            assert!(
                block.iter().any(|l| l.trim() == want),
                "ci.yml's top-level env must set {want} (ADR 0109, ADR 0071); block: {block:?}"
            );
        }
    }

    #[test]
    fn cef_directory_names_follow_cef_dll_sys() {
        assert_eq!(
            cef_os_arch("aarch64-apple-darwin").unwrap(),
            "cef_macos_aarch64"
        );
        assert_eq!(
            cef_os_arch("x86_64-pc-windows-msvc").unwrap(),
            "cef_windows_x86_64"
        );
        assert!(cef_os_arch("riscv64gc-unknown-linux-gnu").is_err());
    }

    #[test]
    fn harness_check_splits_pixels_and_names_failures() {
        let r = serde_json::json!({
            "results": [
                {"name": "conformance/minimal", "failures": []},
                {"name": "recovery/static-scene", "failures": ["K4"]},
                {"name": "pixels/shape/alpha-ramp", "failures": []}
            ],
            "pending": [{"name": "recovery/k2g-gpu-stall-raf-stopped"}],
            "reruns": [{"name": "conformance/minimal"}]
        });
        let c = harness_check("cef-conformance", &r, false);
        assert_eq!(c.result, "fail");
        assert!(
            c.detail.contains("FAIL: recovery/static-scene"),
            "{}",
            c.detail
        );
        assert!(c.detail.contains("1 pending") && c.detail.contains("1 D-024 re-runs"));
        let p = harness_check("pixel-goldens", &r, true);
        assert_eq!(
            (p.result, p.detail.as_str()),
            ("pass", "1 cases, 0 failed, 0 pending, 0 D-024 re-runs")
        );
        let none = serde_json::json!({"results": []});
        assert_eq!(harness_check("pixel-goldens", &none, true).result, "fail");
    }
}
