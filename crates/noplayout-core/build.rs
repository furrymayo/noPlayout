//! Embed the Designed runtime artifact (ADR 0144/0150): `web/dist/designed/runtime.mjs` is
//! copied into `OUT_DIR` ONLY when `runtime.sources.json` matches both the artifact bytes and
//! every declared source input byte-for-byte. Anything else embeds the explicit
//! `UNAVAILABLE` sentinel, which `editor::runtime` reports and export refuses. No fallback.
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const SENTINEL: &str = "UNAVAILABLE: Designed runtime artifact missing or stale\n";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn fresh_runtime(repo: &Path, dist: &Path) -> Option<Vec<u8>> {
    fresh_artifact(
        repo,
        dist,
        "runtime.sources.json",
        "runtime.mjs",
        "createDesignedRuntime",
    )
}

fn fresh_artifact(
    repo: &Path,
    dist: &Path,
    manifest_name: &str,
    artifact_name: &str,
    symbol: &str,
) -> Option<Vec<u8>> {
    let manifest = std::fs::read(dist.join(manifest_name)).ok()?;
    let manifest: serde_json::Value = serde_json::from_slice(&manifest).ok()?;
    if manifest["formatVersion"] != 1 {
        return None;
    }
    for input in manifest["inputs"].as_array()? {
        let path = input["path"].as_str()?;
        if path.contains("..") || path.starts_with('/') {
            return None;
        }
        let source = repo.join(path);
        println!("cargo:rerun-if-changed={}", source.display());
        let bytes = std::fs::read(&source).ok()?;
        if input["byteLength"].as_u64()? != bytes.len() as u64
            || input["sha256"].as_str()? != hex(&Sha256::digest(&bytes))
        {
            return None;
        }
    }
    let artifact = &manifest["artifact"];
    if artifact["path"] != artifact_name {
        return None;
    }
    let bytes = std::fs::read(dist.join(artifact_name)).ok()?;
    if artifact["byteLength"].as_u64()? != bytes.len() as u64
        || artifact["sha256"].as_str()? != hex(&Sha256::digest(&bytes))
    {
        return None;
    }
    let code = std::str::from_utf8(&bytes).ok()?;
    if code.contains("UNAVAILABLE") || !code.contains(symbol) {
        return None;
    }
    Some(bytes)
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(noplayout_m5_identity)");
    println!("cargo:rerun-if-env-changed=NOPLAYOUT_M5_TEST_HOOKS");
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dist = repo.join("web/dist/designed");
    println!(
        "cargo:rerun-if-changed={}",
        dist.join("runtime.mjs").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        dist.join("runtime.sources.json").display()
    );
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let bytes = fresh_runtime(&repo, &dist).unwrap_or_else(|| SENTINEL.as_bytes().to_vec());
    std::fs::write(out.join("designed-runtime.mjs"), bytes).expect("write embedded runtime");
    if std::env::var("NOPLAYOUT_M5_TEST_HOOKS").as_deref() == Ok("1") {
        println!("cargo:rustc-cfg=noplayout_m5_identity");
        println!(
            "cargo:rerun-if-changed={}",
            dist.join("identity.js").display()
        );
        println!(
            "cargo:rerun-if-changed={}",
            dist.join("identity.sources.json").display()
        );
        let hook = fresh_artifact(
            &repo,
            &dist,
            "identity.sources.json",
            "identity.js",
            "noplayoutM5Identity",
        )
        .expect("M5 test-hook helper missing/stale; run the normal web build first");
        std::fs::write(out.join("m5-identity.js"), hook).expect("write test-only identity helper");
    }
}
