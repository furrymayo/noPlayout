//! Dump-path row identity through the real `noplayout-oracle <dump-dir>` CLI (ADR 0110;
//! re-review round 2, R4): the observed frame geometry decides; `--size` may only confirm a
//! uniform dump. A mixed (HD + UHD, or FILL vs KEY) or empty dump has no identity and is judged
//! strictly, and an asserted `--size` never stands in for it. The pixels here are blank, so
//! every dump below fails overall; what is under test is the bar the judge selects, not a
//! passing output.

use noplayout_oracle::analyze::Spec;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

const HD: (u32, u32) = (1920, 1080);
const UHD: (u32, u32) = (3840, 2160);

/// A dump directory with blank frames: FILL frames of `fill` sizes, KEY frames of `key` sizes.
fn dump(dir: &Path, fill: &[(u32, u32)], key: &[(u32, u32)]) {
    for (plane, sizes) in [("fill", fill), ("key", key)] {
        if sizes.is_empty() && plane == "key" {
            continue;
        }
        std::fs::create_dir_all(dir.join(plane)).unwrap();
        let mut lines = String::new();
        for (k, &(w, h)) in sizes.iter().enumerate() {
            let tc = 17_000_000_000_000_000i64 + k as i64 * 166_833;
            lines.push_str(&format!(
                "{{\"k\":{k},\"tc\":{tc},\"width\":{w},\"height\":{h},\"bpp\":4}}\n"
            ));
            std::fs::write(
                dir.join(plane).join(format!("{k:08}.raw")),
                vec![0u8; (w * h * 4) as usize],
            )
            .unwrap();
        }
        std::fs::write(dir.join(format!("{plane}.jsonl")), lines).unwrap();
    }
}

/// Run the oracle on `dir` (mode A 60000/1001, no warm-up); `(exit code, report or None, stderr)`.
fn judge(dir: &Path, size: Option<&str>) -> (i32, Option<Value>, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_noplayout-oracle"));
    c.env_remove("NOPLAYOUT_ORACLE_FRAMES_OUT");
    // Judged for first air throughout: any strict bar below comes from the identity alone.
    c.env(noplayout_oracle::analyze::ENV_FIRST_AIR, "1");
    c.arg(dir)
        .args(["--mode", "A", "--rate", "60000/1001", "--warmup", "0"]);
    if let Some(s) = size {
        c.args(["--size", s]);
    }
    let o = c.output().unwrap();
    let stdout = String::from_utf8_lossy(&o.stdout);
    let report = stdout
        .lines()
        .last()
        .and_then(|l| serde_json::from_str(l).ok());
    (
        o.status.code().unwrap_or(-1),
        report,
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("np-dump-identity-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn bar(r: &Value) -> (&str, u64) {
    (
        r["repeatBar"].as_str().unwrap(),
        r["repeatCap"].as_u64().unwrap(),
    )
}

/// The exact first-air row: the D-038 bar only on a macOS arm64 judge (zero anywhere else).
fn hd_bar() -> (&'static str, u64) {
    if Spec::JUDGE_IS_MACOS_ARM64 {
        ("d038FirstAir", 3)
    } else {
        ("zero", 0)
    }
}

#[test]
fn mixed_hd_uhd_fill_is_strict_and_refuses_an_asserted_size() {
    let d = tmp("mixed");
    dump(&d, &[HD, UHD], &[]);
    let (code, r, _) = judge(&d, None);
    let r = r.expect("a report");
    assert_eq!(bar(&r), ("zero", 0), "mixed geometry: no identity, strict");
    assert_eq!(code, 1, "blank pixels fail overall");
    // The reviewer's control: --size 1920x1080 used to replace the missing identity and select
    // d038FirstAir / cap 3. It is now refused (usage error, no report).
    let (code, r, err) = judge(&d, Some("1920x1080"));
    assert_eq!(code, 2, "{err}");
    assert!(r.is_none());
    assert!(err.contains("more than one geometry"), "{err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn key_geometry_contradicting_the_fill_is_mixed() {
    let d = tmp("keymix");
    dump(&d, &[HD, HD], &[UHD, UHD]);
    let (_, r, _) = judge(&d, None);
    assert_eq!(bar(&r.expect("a report")), ("zero", 0));
    let (code, _, err) = judge(&d, Some("1920x1080"));
    assert_eq!(code, 2, "{err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn uniform_uhd_is_strict_and_a_contradicting_size_is_refused() {
    let d = tmp("uhd");
    dump(&d, &[UHD, UHD], &[]);
    let (_, r, _) = judge(&d, None);
    assert_eq!(bar(&r.expect("a report")), ("zero", 0));
    let (code, r, err) = judge(&d, Some("1920x1080"));
    assert_eq!(code, 2, "{err}");
    assert!(r.is_none());
    assert!(err.contains("does not match"), "{err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn empty_dump_never_takes_the_asserted_size() {
    let d = tmp("empty");
    dump(&d, &[], &[]);
    for size in [None, Some("1920x1080")] {
        let (code, r, err) = judge(&d, size);
        if let Some(r) = r {
            assert_eq!(bar(&r), ("zero", 0), "{size:?}");
            assert_ne!(code, 0, "an empty dump never passes");
        } else {
            assert_ne!(code, 0, "{err}");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn uniform_hd_is_the_row_with_or_without_a_confirming_size() {
    let d = tmp("hd");
    dump(&d, &[HD, HD], &[HD, HD]);
    for size in [None, Some("1920x1080")] {
        let (_, r, err) = judge(&d, size);
        assert_eq!(bar(&r.expect(&err)), hd_bar(), "{size:?}");
    }
    // Mode B and other rates at the exact geometry stay strict.
    for args in [
        ["--mode", "B"],
        ["--rate", "50/1"],
        ["--rate", "60/1"],
        ["--rate", "30000/1001"],
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_noplayout-oracle"))
            .env(noplayout_oracle::analyze::ENV_FIRST_AIR, "1")
            .env_remove("NOPLAYOUT_ORACLE_FRAMES_OUT")
            .arg(&d)
            .args(["--mode", "A", "--rate", "60000/1001", "--warmup", "0"])
            .args(args)
            .output()
            .unwrap();
        let r: Value =
            serde_json::from_str(String::from_utf8_lossy(&o.stdout).lines().last().unwrap())
                .unwrap();
        assert_eq!(bar(&r), ("zero", 0), "{args:?}");
    }
    // Not judged for first air: strict even at the exact identity.
    let o = Command::new(env!("CARGO_BIN_EXE_noplayout-oracle"))
        .env_remove(noplayout_oracle::analyze::ENV_FIRST_AIR)
        .env_remove("NOPLAYOUT_ORACLE_FRAMES_OUT")
        .arg(&d)
        .args([
            "--mode",
            "A",
            "--rate",
            "60000/1001",
            "--warmup",
            "0",
            "--size",
            "1920x1080",
        ])
        .output()
        .unwrap();
    let r: Value =
        serde_json::from_str(String::from_utf8_lossy(&o.stdout).lines().last().unwrap()).unwrap();
    assert_eq!(bar(&r), ("zero", 0));
    let _ = std::fs::remove_dir_all(&d);
}
