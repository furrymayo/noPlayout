//! E-058 tripwire, run by cargo test on every lane. Not an alias analysis or paint proof.
use anyhow::{Result, ensure};
use noplayout_core::recovery::{Declaration, sidecar};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    file: String,
    line: usize,
    /// One-based UTF-8 byte column, distinguishes repeated patterns on the SAME line.
    column: usize,
    pattern: String,
    sha256: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    #[serde(flatten)]
    occurrence: Occurrence,
    #[serde(default)]
    timer: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Audit {
    version: u64,
    line_hash: String,
    excluded: BTreeMap<String, String>,
    occurrences: Vec<Entry>,
}
const HASH_RULE: &str = "SHA256 of complete source line as UTF-8 bytes, excluding LF and optional preceding CR; no other trimming";

// Conservative token scan includes comments/strings; no whole-file whitelist. Includes CSS
// animation/transition families and Web Animations iterations even with whitespace or vendor
// prefixes. Calls through aliases are outside this tripwire's claim (PLAN §2.13.3a).
fn patterns(line: &str) -> Vec<(usize, String)> {
    let mut matches = Vec::new();
    let bytes = line.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        if bytes[pos].is_ascii_alphabetic() || bytes[pos] == b'_' {
            let start = pos;
            while pos < bytes.len() && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_') {
                pos += 1;
            }
            let token = &line[start..pos];
            let pattern = match token {
                "setTimer"
                | "setRepeat"
                | "setTimeout"
                | "setInterval"
                | "requestAnimationFrame"
                | "Date"
                | "iterations"
                | "animate" => Some(token),
                "performance"
                    if line[pos..].trim_start().starts_with('.')
                        && line[pos..].trim_start()[1..]
                            .trim_start()
                            .starts_with("now") =>
                {
                    Some("performance.now")
                }
                s if s.to_ascii_lowercase().starts_with("animation") => Some("CSS animation"),
                s if s.to_ascii_lowercase().starts_with("transition") => Some("CSS transition"),
                "keyframes" if start > 0 && bytes[start - 1] == b'@' => Some("CSS animation"),
                _ => None,
            };
            if let Some(pattern) = pattern {
                matches.push((start + 1, pattern.to_string()));
            }
        } else {
            pos += 1;
        }
    }
    matches
}
fn files(root: &Path) -> Result<Vec<String>> {
    fn walk(root: &Path, at: &Path, out: &mut Vec<String>) -> Result<()> {
        for e in fs::read_dir(at)? {
            let e = e?;
            let meta = fs::symlink_metadata(e.path())?;
            ensure!(!meta.file_type().is_symlink(), "fixture link");
            if meta.is_dir() {
                walk(root, &e.path(), out)?;
            } else {
                out.push(
                    e.path()
                        .strip_prefix(root)?
                        .to_str()
                        .unwrap()
                        .replace('\\', "/"),
                );
            }
        }
        Ok(())
    }
    let mut out = vec![];
    walk(root, root, &mut out)?;
    out.sort();
    Ok(out)
}
fn scan(root: &Path, excluded: &BTreeMap<String, String>) -> Result<Vec<Occurrence>> {
    let mut out = vec![];
    for file in files(root)? {
        if excluded.contains_key(&file) {
            continue;
        }
        if !matches!(
            Path::new(&file).extension().and_then(|s| s.to_str()),
            Some("mjs" | "js" | "html" | "css")
        ) {
            continue;
        }
        let source = fs::read_to_string(root.join(&file))?;
        for (n, line) in source.lines().enumerate() {
            for (column, pattern) in patterns(line) {
                out.push(Occurrence {
                    file: file.clone(),
                    line: n + 1,
                    column,
                    pattern,
                    sha256: Sha256::digest(line.as_bytes())
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect(),
                });
            }
        }
    }
    out.sort();
    Ok(out)
}
fn validate(
    root: &Path,
    audit: &Audit,
    declarations: &BTreeMap<String, Declaration>,
) -> Result<()> {
    ensure!(
        audit.version == 1 && audit.line_hash == HASH_RULE,
        "audit version/hash rule"
    );
    ensure!(
        audit.excluded
            == BTreeMap::from([(
                "preview.html".to_string(),
                "Development preview only; no OGraf host loads it".to_string()
            )]),
        "only preview.html may be excluded, by name and reason"
    );
    let mut listed = BTreeSet::new();
    let mut used = BTreeSet::new();
    let declared: BTreeSet<_> = declarations
        .iter()
        .flat_map(|(graphic, d)| {
            d.timers()
                .into_iter()
                .map(move |t| format!("{graphic}/{}", t.id))
        })
        .collect();
    for e in &audit.occurrences {
        ensure!(
            listed.insert(e.occurrence.clone()),
            "duplicate audit occurrence"
        );
        ensure!(
            e.timer.is_some() != e.reason.is_some(),
            "exactly one timer or reason required"
        );
        if let Some(timer) = &e.timer {
            ensure!(declared.contains(timer), "unknown timer reference {timer}");
            let graphic = timer.split('/').next().unwrap();
            ensure!(
                e.occurrence.file.starts_with(&format!("{graphic}/")),
                "timer mapped outside its graphic"
            );
            used.insert(timer.clone());
        }
        if let Some(reason) = &e.reason {
            ensure!(!reason.trim().is_empty(), "empty audit reason");
        }
    }
    let scanned = scan(root, &audit.excluded)?;
    ensure!(
        listed == scanned.into_iter().collect(),
        "unlisted, missing, stale or hash-changed timer occurrence"
    );
    ensure!(used == declared, "unused timer declaration");
    Ok(())
}
fn package() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/basketball-ograf-package")
}
fn audit() -> Audit {
    serde_json::from_slice(&fs::read(package().join("noplayout.recovery.audit.json")).unwrap())
        .unwrap()
}
fn declarations() -> BTreeMap<String, Declaration> {
    sidecar(&fs::read(package().join("noplayout.recovery.json")).unwrap()).unwrap()
}

#[test]
fn basketball_audit_has_every_occurrence_and_every_declared_timer() {
    validate(&package(), &audit(), &declarations()).unwrap();
}
#[test]
fn basketball_original_paths_and_complete_bytes_are_unchanged_only_two_sidecars_are_extra() {
    let root = package();
    let sums = fs::read_to_string(root.parent().unwrap().join("SHA256SUMS.basketball")).unwrap();
    let mut expected = BTreeSet::new();
    for line in sums.lines() {
        let (hash, path) = line.split_once("  ").unwrap();
        // The original checksum list explicitly uses ./; preserve it on disk, compare
        // its relative path components against the inventory without changing the list.
        let path = path.strip_prefix("./").unwrap_or(path);
        assert!(expected.insert(path.to_string()), "duplicate checksum path");
        assert_eq!(
            Sha256::digest(fs::read(root.join(path)).unwrap())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            hash,
            "{path}"
        );
    }
    expected.insert("noplayout.recovery.json".into());
    expected.insert("noplayout.recovery.audit.json".into());
    assert_eq!(
        files(&root).unwrap().into_iter().collect::<BTreeSet<_>>(),
        expected
    );
}
/// A temp dir removed when dropped, so a failing assertion cannot leave it behind.
struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> TempDir {
        let p = std::env::temp_dir().join(format!("{prefix}-{}", noplayout_core::new_token()));
        fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn temp_dir_is_removed_on_panic() {
    let path = std::sync::Mutex::new(PathBuf::new());
    let r = std::panic::catch_unwind(|| {
        let dir = TempDir::new("audit-guard");
        *path.lock().unwrap() = dir.0.clone();
        panic!("planted failure");
    });
    assert!(r.is_err());
    let p = path.into_inner().unwrap();
    assert!(
        !p.as_os_str().is_empty() && !p.exists(),
        "{p:?} left behind"
    );
}

#[test]
fn audit_rejects_planted_unlisted_timer_and_unused_declaration_and_corrupt_entries() {
    // Declared first and bound for the whole test: dropped last, also on a panic.
    let dir = TempDir::new("audit");
    let root = dir.0.clone();
    for path in files(&package()).unwrap() {
        fs::create_dir_all(root.join(&path).parent().unwrap()).unwrap();
        fs::copy(package().join(&path), root.join(path)).unwrap();
    }
    let a = audit();
    let d = declarations();
    validate(&root, &a, &d).unwrap();
    fs::write(root.join("planted.js"), "setInterval(() => {}, 10);\n").unwrap();
    assert!(
        validate(&root, &a, &d)
            .unwrap_err()
            .to_string()
            .contains("unlisted")
    );
    fs::remove_file(root.join("planted.js")).unwrap();
    let mut unused = d.clone();
    unused.insert("unused".into(), Declaration::parse(serde_json::json!({"time":{"timers":[{"id":"unused","kind":"timer","label":"unused","startedBy":{"actions":["playAction"]}}]}})).unwrap());
    assert!(
        validate(&root, &a, &unused)
            .unwrap_err()
            .to_string()
            .contains("unused")
    );
    let mut bad = a.clone();
    bad.occurrences.push(bad.occurrences[0].clone());
    assert!(validate(&root, &bad, &d).is_err());
    let mut bad = a.clone();
    bad.occurrences.remove(0);
    assert!(validate(&root, &bad, &d).is_err());
    let mut bad = a.clone();
    bad.occurrences[0].occurrence.sha256 = "stale".into();
    assert!(validate(&root, &bad, &d).is_err());
    let mut bad = a;
    bad.occurrences[0].timer = Some("bball-scorebug/unknown".into());
    bad.occurrences[0].reason = None;
    assert!(validate(&root, &bad, &d).is_err());
    drop(dir);
    assert!(!root.exists());
}
#[test]
fn scan_preserves_identical_lines_and_same_line_occurrences_and_covers_pattern_families() {
    for pattern in [
        "setTimer",
        "setRepeat",
        "setTimeout",
        "setInterval",
        "requestAnimationFrame",
        "performance . now",
        "new Date",
        "iterations: Infinity",
        "animation-duration: 2s",
        "transition: opacity 1s",
        "style.animationDuration",
        "@keyframes spin",
        "el.animate(",
    ] {
        assert!(!patterns(pattern).is_empty(), "{pattern}");
    }
    assert_eq!(patterns("setTimeout(f); setTimeout(g)").len(), 2);
    let a = audit();
    let duplicate_lines: Vec<_> = a
        .occurrences
        .iter()
        .filter(|e| {
            e.occurrence.file == "bball-scorebug/lib/ograf-base.mjs"
                && e.occurrence.pattern == "requestAnimationFrame"
        })
        .collect();
    assert_eq!(duplicate_lines.len(), 2);
    assert_ne!(
        duplicate_lines[0].occurrence.line,
        duplicate_lines[1].occurrence.line
    );
}
#[test]
fn probe_static_has_no_patterns_and_timed_stays_undeclared() {
    let root = package().parent().unwrap().join("recovery-probe");
    assert!(
        scan(&root.join("probe-static"), &BTreeMap::new())
            .unwrap()
            .is_empty()
    );
    assert!(
        !scan(&root.join("probe-timed"), &BTreeMap::new())
            .unwrap()
            .is_empty()
    );
    assert!(!root.join("probe-timed/noplayout.recovery.json").exists());
    let static_decl =
        sidecar(&fs::read(root.join("probe-static/noplayout.recovery.json")).unwrap()).unwrap();
    assert!(static_decl["noplayout-probe-static"].timers().is_empty());
    let timed_manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("probe-timed/probe-timed.ograf.json")).unwrap())
            .unwrap();
    assert!(timed_manifest.get("v_noplayout").is_none());
    // The paint-level false-`time: none` negative control is the conformance case
    // `recovery/probe-timed-false-declaration-caught`.
}
#[test]
#[ignore]
fn dump_scan() {
    let ex = BTreeMap::from([("preview.html".to_string(), String::new())]);
    println!(
        "{}",
        serde_json::to_string(&scan(&package(), &ex).unwrap()).unwrap()
    );
}
