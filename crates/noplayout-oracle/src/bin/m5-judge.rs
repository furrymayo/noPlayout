//! Offline executable M5 judge. Input: one capture directory with sample.json and raw BGRA.
//! D-063 lossless is binding; NDI absolute is informational, differential is binding.
use noplayout_oracle::m5::{self, Patch, Pixels};
use serde::Deserialize;
use std::{
    io::Read,
    path::{Component, Path},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Sample {
    width: u32,
    height: u32,
    rate_num: u32,
    rate_den: u32,
    target_us: u64,
    expected: Patch,
    expected_editor_action: u32,
    encoding: String,
    editor: String,
    program: String,
    ndi: String,
    reference: String,
}
fn bytes(root: &Path, name: &str, limit: u64) -> Result<Vec<u8>, String> {
    let path = Path::new(name);
    if name.is_empty()
        || !path.components().all(|c| matches!(c, Component::Normal(_)))
        || name.contains(['\\', ':'])
    {
        return Err("unsafe capture entry".into());
    }
    let mut current = root.to_path_buf();
    for part in path.components() {
        current.push(part);
        if std::fs::symlink_metadata(&current)
            .map_err(|_| "capture entry missing")?
            .file_type()
            .is_symlink()
        {
            return Err("symlink capture refused".into());
        }
    }
    let mut out = Vec::new();
    std::fs::File::open(current)
        .map_err(|_| "capture open failed")?
        .take(limit + 1)
        .read_to_end(&mut out)
        .map_err(|_| "capture read failed")?;
    if out.len() as u64 > limit {
        return Err("capture entry exceeds bound".into());
    }
    Ok(out)
}
fn run() -> Result<bool, String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 1 {
        return Err("usage: m5-judge <capture-directory>".into());
    }
    let root = Path::new(&args[0]);
    if std::fs::symlink_metadata(root)
        .map_err(|_| "capture directory missing")?
        .file_type()
        .is_symlink()
    {
        return Err("symlink capture directory refused".into());
    }
    let sample: Sample = serde_json::from_slice(&bytes(root, "sample.json", 16384)?)
        .map_err(|_| "invalid sample manifest")?;
    if sample.encoding != "premultiplied-bgra8" {
        return Err("explicit premultiplied BGRA8 required".into());
    }
    let pixels_count = u64::from(sample.width) * u64::from(sample.height);
    if pixels_count == 0 || pixels_count > 16777216 {
        return Err("invalid raster size".into());
    }
    let size = pixels_count * 4;
    let editor = bytes(root, &sample.editor, size)?;
    let program = bytes(root, &sample.program, size)?;
    let ndi = bytes(root, &sample.ndi, size)?;
    let reference = bytes(root, &sample.reference, size)?;
    let pixels = |bgra| Pixels {
        bgra,
        width: sample.width,
        height: sample.height,
    };
    let lossless = m5::judge(
        pixels(&editor),
        pixels(&program),
        None,
        sample.expected,
        sample.expected_editor_action,
        sample.target_us,
        sample.rate_num,
        sample.rate_den,
    )?;
    let received = m5::judge(
        pixels(&editor),
        pixels(&ndi),
        Some(pixels(&reference)),
        sample.expected,
        sample.expected_editor_action,
        sample.target_us,
        sample.rate_num,
        sample.rate_den,
    )?;
    let passed = lossless.lossless_passed() && received.ndi_verdict == "PASS";
    println!(
        "{}",
        serde_json::json!({"verdict":if passed{"PASS"}else{"FAIL"},"policy":"D-063","lossless":lossless,"ndi":received})
    );
    Ok(passed)
}
fn main() {
    match run() {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(error) => {
            eprintln!("M5 judge FAIL: {error}");
            std::process::exit(2)
        }
    }
}
