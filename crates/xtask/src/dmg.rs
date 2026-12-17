//! M6-Mac application/DMG assembly (ADR 0196).
use anyhow::{Context, Result, bail};

fn icon_path(config: &serde_json::Value) -> Result<&str> {
    config["bundle"]["icon"]
        .as_array()
        .and_then(|icons| {
            icons
                .iter()
                .filter_map(|i| i.as_str())
                .find(|s| s.ends_with(".icns"))
        })
        .context("tauri.conf.json must name an .icns icon")
}

fn app_plist(config: &serde_json::Value, version: &str) -> Result<String> {
    if let Some(configured) = config["version"].as_str()
        && configured != version
    {
        bail!("Tauri version {configured} differs from workspace version {version}");
    }
    let escape = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    };
    let product = escape(
        config["productName"]
            .as_str()
            .context("missing productName")?,
    );
    let identifier = escape(
        config["identifier"]
            .as_str()
            .context("missing identifier")?,
    );
    let icon = escape(
        std::path::Path::new(icon_path(config)?)
            .file_name()
            .and_then(|s| s.to_str())
            .context("invalid icon filename")?,
    );
    let version = escape(version);
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>{product}</string>
<key>CFBundleDisplayName</key><string>{product}</string>
<key>CFBundleIdentifier</key><string>{identifier}</string>
<key>CFBundleExecutable</key><string>noplayout-app</string>
<key>CFBundleIconFile</key><string>{icon}</string>
<key>CFBundleVersion</key><string>{version}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
"#
    ))
}

use std::path::{Path, PathBuf};

fn bundle_files(app: &Path) -> Result<Vec<PathBuf>> {
    fn walk(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            files.push(path.strip_prefix(root)?.to_path_buf());
            // Do not traverse aliases (framework Versions/Current, Resources, etc.).
            if entry.file_type()?.is_dir() {
                walk(root, &path, files)?;
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(app, app, &mut files)?;
    files.sort();
    Ok(files)
}

fn check_no_ndi(files: &[PathBuf]) -> Result<()> {
    let bad: Vec<_> = files
        .iter()
        .filter(|p| {
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            name.starts_with("libndi") || name.starts_with("processing.ndi")
        })
        .collect();
    if !bad.is_empty() {
        bail!("NDI runtime must not be bundled (E-011): {bad:?}");
    }
    Ok(())
}

const REQUIRED_FILES: &[&str] = &[
    "Contents/Info.plist",
    "Contents/MacOS/noplayout-app",
    "Contents/MacOS/noplayout-engine",
    "Contents/MacOS/noplayout-output",
    "Contents/Resources/icon.icns",
    "Contents/Resources/host/renderer.html",
    "Contents/Resources/host/ograf-host.js",
    "Contents/Frameworks/noplayout-renderer.app/Contents/MacOS/noplayout-renderer",
    "Contents/Resources/licenses/LICENSE",
    "Contents/Resources/licenses/NOTICE",
    "Contents/Resources/licenses/NDI-TERMS.txt",
    "Contents/Resources/licenses/CREDITS.html",
    "Contents/Resources/licenses/CEF-LICENSE.txt",
    "Contents/Resources/licenses/LICENSE-IJG",
    "Contents/Resources/licenses/OGraf-LICENSE",
    "Contents/Resources/licenses/OFL-Barlow.txt",
    "Contents/Resources/licenses/OFL-Inter.txt",
    "Contents/Resources/licenses/OFL-JetBrainsMono.txt",
];

fn validate_bundle(app: &Path) -> Result<Vec<PathBuf>> {
    let files = bundle_files(app)?;
    check_no_ndi(&files)?;
    for file in REQUIRED_FILES {
        let path = app.join(file);
        if !path.is_file() || std::fs::metadata(&path)?.len() == 0 {
            bail!("incomplete app bundle: missing or empty {file}");
        }
    }
    let root = app.canonicalize()?;
    for file in &files {
        let path = app.join(file);
        if std::fs::symlink_metadata(&path)?.file_type().is_symlink()
            && !path
                .canonicalize()
                .with_context(|| format!("broken bundle link {}", file.display()))?
                .starts_with(&root)
        {
            bail!("bundle link escapes the app: {}", file.display());
        }
    }
    Ok(files)
}

#[cfg(target_os = "macos")]
fn ditto(from: &Path, to: &Path) -> Result<()> {
    let mut cmd = std::process::Command::new("ditto");
    cmd.arg(from).arg(to);
    super::status(cmd)
}

#[cfg(target_os = "macos")]
fn copy_licenses(app: &Path) -> Result<()> {
    let dest = app.join("Contents/Resources/licenses");
    std::fs::create_dir_all(&dest)?;
    let root = super::root();
    for (from, name) in [
        ("LICENSE", "LICENSE"),
        ("NOTICE", "NOTICE"),
        ("packaging/macos/NDI-TERMS.txt", "NDI-TERMS.txt"),
        ("third_party/ograf/LICENSE", "OGraf-LICENSE"),
        (
            "fixtures/basketball-ograf-package/bball-scorebug/lib/fonts/OFL-Barlow.txt",
            "OFL-Barlow.txt",
        ),
        ("web/ui/fonts/OFL-Inter.txt", "OFL-Inter.txt"),
        (
            "web/ui/fonts/OFL-JetBrainsMono.txt",
            "OFL-JetBrainsMono.txt",
        ),
    ] {
        std::fs::copy(root.join(from), dest.join(name))
            .with_context(|| format!("copying licence {from}"))?;
    }
    let cef = super::cef_dir()?;
    std::fs::copy(cef.join("CREDITS.html"), dest.join("CREDITS.html"))
        .context("CEF export is missing CREDITS.html; cannot ship without Chromium credits")?;
    // The exporter includes CEF's full BSD notice in the generated version header, but not
    // the distribution's top-level LICENSE.txt. Extract its leading comment verbatim.
    let header = std::fs::read_to_string(cef.join("include/cef_version.h"))?;
    let license = header
        .split("// ---------------------------------------------------------------------------")
        .next()
        .context("CEF copyright header missing")?;
    if !license.contains("Redistribution and use") || !license.contains("Marshall A. Greenblatt") {
        bail!("CEF version header has no complete BSD copyright notice");
    }
    std::fs::write(dest.join("CEF-LICENSE.txt"), license)?;
    // `xtask licences` is a graph gate, not a text exporter. Resolve the actual pinned
    // jpeg-encoder source through Cargo rather than assuming a registry/cache pathname.
    let out = super::cargo()
        .args(["metadata", "--locked", "--format-version", "1"])
        .output()?;
    if !out.status.success() {
        bail!(
            "cargo metadata for licence texts failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let metadata: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let packages = metadata["packages"]
        .as_array()
        .context("cargo metadata packages missing")?;
    let jpeg = packages
        .iter()
        .find(|p| p["name"] == "jpeg-encoder")
        .context("jpeg-encoder absent from locked metadata")?;
    let source = Path::new(
        jpeg["manifest_path"]
            .as_str()
            .context("jpeg-encoder manifest path missing")?,
    )
    .parent()
    .context("jpeg-encoder manifest parent missing")?;
    for name in ["LICENSE-IJG", "LICENSE-MIT", "LICENSE-APACHE"] {
        std::fs::copy(source.join(name), dest.join(name))?;
    }
    Ok(())
}

/// Each helper is signed explicitly; signing never uses --deep. All are built from the
/// renderer binary, but only the V8/GPU paths require JIT (Robin foundations C18, R6).
#[cfg(target_os = "macos")]
const HELPERS: [(&str, &str); 5] = [
    ("Helper (GPU)", "helper-gpu.plist"),
    ("Helper (Renderer)", "helper-renderer.plist"),
    ("Helper (Plugin)", "helper-plugin.plist"),
    ("Helper (Alerts)", "helper-alerts.plist"),
    ("Helper", "helper.plist"),
];

#[cfg(target_os = "macos")]
fn sign(app: &Path) -> Result<()> {
    use std::io::Read;
    fn one(path: &Path, entitlements: Option<&str>) -> Result<()> {
        let mut cmd = std::process::Command::new("codesign");
        cmd.args(["--force", "--sign", "-"]);
        if let Some(name) = entitlements {
            cmd.arg("--entitlements").arg(
                super::root()
                    .join("packaging/macos/entitlements")
                    .join(name),
            );
        }
        cmd.arg(path);
        super::status(cmd)
    }
    let renderer = app.join("Contents/Frameworks/noplayout-renderer.app");
    let frameworks = renderer.join("Contents/Frameworks");
    let files = bundle_files(app)?;
    // Sign every real Mach-O leaf, including CEF's dylibs, before any containing bundle.
    for file in &files {
        let path = app.join(file);
        let meta = std::fs::symlink_metadata(&path)?;
        if !meta.is_file() {
            continue;
        }
        let mut magic = [0; 4];
        if std::fs::File::open(&path)?.read_exact(&mut magic).is_ok()
            && matches!(
                magic,
                [0xcf, 0xfa, 0xed, 0xfe]
                    | [0xce, 0xfa, 0xed, 0xfe]
                    | [0xca, 0xfe, 0xba, 0xbe]
                    | [0xca, 0xfe, 0xba, 0xbf]
            )
        {
            one(&path, None)?;
        }
    }
    let mut frameworks_to_sign: Vec<_> = files
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e == "framework"))
        .collect();
    frameworks_to_sign.sort_by_key(|f| std::cmp::Reverse(f.components().count()));
    for file in frameworks_to_sign {
        one(&app.join(file), None)?;
    }
    for (suffix, entitlement) in HELPERS {
        one(
            &frameworks.join(format!("noplayout-renderer {suffix}.app")),
            Some(entitlement),
        )?;
    }
    one(&renderer, Some("renderer.plist"))?;
    one(app, None)?;
    let mut verify = std::process::Command::new("codesign");
    verify
        .args(["--verify", "--deep", "--strict", "--verbose=2"])
        .arg(app);
    super::status(verify)
}

#[cfg(target_os = "macos")]
pub(super) fn build(release: bool) -> Result<()> {
    if !cfg!(target_arch = "aarch64") {
        bail!("dmg currently packages macOS arm64 only");
    }
    super::web()?;
    // Build fresh web assets before the app embeds them; no tauri-cli or signing identity.
    let mut build = super::cargo();
    build.args([
        "build",
        "--locked",
        "-p",
        "noplayout-app",
        "-p",
        "noplayout-core",
        "-p",
        "noplayout-output",
    ]);
    if release {
        build.arg("--release");
    }
    super::status(build)?;
    let renderer_exe = super::bundle(release)?;
    super::licences()?;
    let profile = super::profile_dir(release);
    let stage = profile.join("dmg-stage");
    if stage.exists() {
        std::fs::remove_dir_all(&stage)?;
    }
    let app = stage.join("noPlayout.app");
    let contents = app.join("Contents");
    std::fs::create_dir_all(contents.join("MacOS"))?;
    std::fs::create_dir_all(contents.join("Resources"))?;
    std::fs::create_dir_all(contents.join("Frameworks"))?;
    for exe in ["noplayout-app", "noplayout-engine", "noplayout-output"] {
        ditto(&profile.join(exe), &contents.join("MacOS").join(exe))?;
    }
    let renderer_app = renderer_exe
        .ancestors()
        .nth(3)
        .context("renderer bundle layout changed")?;
    ditto(
        renderer_app,
        &contents.join("Frameworks/noplayout-renderer.app"),
    )?;
    ditto(
        &super::root().join("web/dist/host"),
        &contents.join("Resources/host"),
    )?;
    let config: serde_json::Value = serde_json::from_slice(&std::fs::read(
        super::root().join("crates/noplayout-app/tauri.conf.json"),
    )?)?;
    let version = env!("CARGO_PKG_VERSION"); // inherited from workspace.package.version
    let icon = super::root()
        .join("crates/noplayout-app")
        .join(icon_path(&config)?);
    ditto(
        &icon,
        &contents
            .join("Resources")
            .join(icon.file_name().context("icon filename missing")?),
    )?;
    std::fs::write(contents.join("Info.plist"), app_plist(&config, version)?)?;
    copy_licenses(&app)?;
    let files = validate_bundle(&app)?;
    println!(
        "xtask: NDI absence PASS: {} bundle entries checked; no libndi*/Processing.NDI* (E-011)",
        files.len()
    );
    sign(&app)?;
    // Recheck after signing, immediately before creating the image.
    let files = validate_bundle(&app)?;
    std::fs::write(
        profile.join("dmg-bundle-files.txt"),
        files
            .iter()
            .map(|f| format!("{}\n", f.display()))
            .collect::<String>(),
    )?;
    std::os::unix::fs::symlink("/Applications", stage.join("Applications"))?;
    let image = profile.join(format!("noPlayout-{version}-arm64.dmg"));
    let mut create = std::process::Command::new("hdiutil");
    create
        .args([
            "create",
            "-ov",
            "-format",
            "UDZO",
            "-volname",
            "noPlayout",
            "-srcfolder",
        ])
        .arg(&stage)
        .arg(&image);
    super::status(create)?;
    println!("xtask: DMG at {}", image.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tree(PathBuf);
    impl Tree {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "noplayout-dmg-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn file(&self, path: &str) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"fixture").unwrap();
        }
    }
    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn bundle_file_list_is_recursive_relative_and_sorted() {
        let tree = Tree::new();
        tree.file("Contents/Resources/licenses/NOTICE");
        tree.file("Contents/MacOS/noplayout-app");
        let files = bundle_files(&tree.0).unwrap();
        assert!(files.contains(&PathBuf::from("Contents/MacOS/noplayout-app")));
        assert!(files.contains(&PathBuf::from("Contents/Resources/licenses/NOTICE")));
        assert!(files.windows(2).all(|pair| pair[0] < pair[1]));
        check_no_ndi(&files).unwrap();
    }

    #[test]
    fn ndi_absence_check_rejects_runtime_names_in_fake_trees() {
        for name in [
            "libndi.dylib",
            "libndi.so.6",
            "Processing.NDI.Lib.x64.dll",
            "LIBNDI.DYLIB",
        ] {
            let tree = Tree::new();
            tree.file(&format!("Contents/Frameworks/nested/{name}"));
            assert!(
                check_no_ndi(&bundle_files(&tree.0).unwrap()).is_err(),
                "accepted {name}"
            );
        }
    }

    #[test]
    fn required_bundle_files_fail_closed() {
        let tree = Tree::new();
        tree.file("Contents/MacOS/noplayout-app");
        assert!(validate_bundle(&tree.0).is_err());
        for file in REQUIRED_FILES {
            tree.file(file);
        }
        validate_bundle(&tree.0).unwrap();
        std::fs::remove_file(tree.0.join("Contents/Resources/licenses/CREDITS.html")).unwrap();
        assert!(validate_bundle(&tree.0).is_err());
    }

    #[test]
    fn plist_rejects_missing_config_and_version_drift() {
        assert!(app_plist(&serde_json::json!({}), "1.0.0").is_err());
        assert!(app_plist(&serde_json::json!({"version":"2.0.0"}), "1.0.0").is_err());
    }

    #[test]
    #[cfg(unix)]
    fn bundle_rejects_external_and_broken_links_but_keeps_internal_aliases() {
        let tree = Tree::new();
        for file in REQUIRED_FILES {
            tree.file(file);
        }
        let alias = tree.0.join("Contents/Resources/alias");
        std::os::unix::fs::symlink("licenses/NOTICE", &alias).unwrap();
        validate_bundle(&tree.0).unwrap();
        std::fs::remove_file(&alias).unwrap();
        std::os::unix::fs::symlink("licenses/missing", &alias).unwrap();
        assert!(validate_bundle(&tree.0).is_err());
        std::fs::remove_file(&alias).unwrap();
        let outside = Tree::new();
        outside.file("external");
        std::os::unix::fs::symlink(outside.0.join("external"), &alias).unwrap();
        assert!(validate_bundle(&tree.0).is_err());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn native_plists_and_all_helper_entitlements_parse() {
        let tree = Tree::new();
        let config: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(
                super::super::root().join("crates/noplayout-app/tauri.conf.json"),
            )
            .unwrap(),
        )
        .unwrap();
        std::fs::write(
            tree.0.join("Info.plist"),
            app_plist(&config, env!("CARGO_PKG_VERSION")).unwrap(),
        )
        .unwrap();
        let mut cmd = std::process::Command::new("plutil");
        cmd.arg("-lint").arg(tree.0.join("Info.plist"));
        for (_, file) in HELPERS.into_iter().chain([("renderer", "renderer.plist")]) {
            cmd.arg(
                super::super::root()
                    .join("packaging/macos/entitlements")
                    .join(file),
            );
        }
        assert!(cmd.status().unwrap().success());
    }

    #[test]
    fn plist_uses_config_identity_workspace_version_and_escapes_xml() {
        let config = serde_json::json!({
            "productName": "no & <Playout>", "identifier": "org.noplayout.app",
            "bundle": {"icon": ["icons/icon.png", "icons/icon.icns"]}
        });
        let text = app_plist(&config, "1.2.3").unwrap();
        assert!(text.contains("<string>no &amp; &lt;Playout&gt;</string>"));
        assert!(text.contains("<string>org.noplayout.app</string>"));
        assert!(text.contains("<string>icon.icns</string>"));
        assert_eq!(text.matches("<string>1.2.3</string>").count(), 2);
        assert!(text.contains("<string>noplayout-app</string>"));
    }
}
