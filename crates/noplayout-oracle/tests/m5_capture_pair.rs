//! K acceptance-only bridge: real output FILL/KEY and native editor PNG, no painting.
use noplayout_oracle::m5::{self, Patch, Pixels};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Component, Path},
};

#[path = "m5_capture_pair/natural.rs"]
mod natural;
#[path = "m5_capture_pair/paint_pair.rs"]
mod paint_pair;
#[path = "m5_capture_pair/receipt_io.rs"]
mod receipt_io;

fn positive_entry(receipt: &Value) -> Result<(), String> {
    if receipt["entryMode"] != "natural" {
        return Err(
            "judge positive requires natural entry receipt; explicitCut/missing refused".into(),
        );
    }
    let request = &receipt["request"];
    let command = &request["command"];
    let response = &receipt["response"];
    let seq = response["dispatched"]["seq"].as_u64();
    if request["op"] != "command"
        || !matches!(command["cmd"].as_str(), Some("play" | "stop"))
        || command["skipAnimation"] != false
        || response["result"]["statusCode"] != 200
        || seq.is_none_or(|v| u32::try_from(v).is_err())
        || response["result"]["seq"].as_u64() != seq
    {
        return Err(
            "natural entry requires successful real non-cut request/dispatch/result".into(),
        );
    }
    Ok(())
}

#[test]
fn positive_refuses_missing_and_explicit_cut_receipts() {
    for receipt in [
        Value::Null,
        json!({}),
        json!({"entryMode":"explicitCut"}),
        json!({"entryMode":"natural"}),
        json!({"entryMode":"natural","response":{"result":{"statusCode":504}}}),
    ] {
        assert!(positive_entry(&receipt).unwrap_err().contains("natural"));
    }
    positive_entry(&json!({"entryMode":"natural","request":{"op":"command","command":{"cmd":"play","skipAnimation":false}},"response":{"dispatched":{"seq":7},"result":{"seq":7,"statusCode":200}}})).unwrap();
}

fn entry(root: &Path, name: &str) -> Result<Vec<u8>, String> {
    if name.is_empty()
        || !Path::new(name)
            .components()
            .all(|p| matches!(p, Component::Normal(_)))
    {
        return Err("unsafe capture path".into());
    }
    let path = root.join(name);
    if fs::symlink_metadata(&path)
        .map_err(|e| e.to_string())?
        .file_type()
        .is_symlink()
    {
        return Err("symlink capture refused".into());
    }
    if fs::metadata(&path).map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024 {
        return Err("capture exceeds bound".into());
    }
    fs::read(path).map_err(|e| e.to_string())
}
fn number(value: &Value, key: &str) -> Result<u64, String> {
    value[key]
        .as_u64()
        .ok_or_else(|| format!("missing integer {key}"))
}
fn program(root: &Path, meta: &Value) -> Result<(Vec<u8>, u32, u32), String> {
    let f = &meta["fill"];
    let k = &meta["key"];
    let width = u32::try_from(number(f, "width")?).map_err(|e| e.to_string())?;
    let height = u32::try_from(number(f, "height")?).map_err(|e| e.to_string())?;
    let paint_token = paint_pair::normalization_token(meta)?;
    if width != 1920
        || height != 1080
        || k["width"] != f["width"]
        || k["height"] != f["height"]
        || (paint_token.is_none() && (k["tc"] != f["tc"] || k["k"] != f["k"]))
        || f["bpp"] != 4
        || k["bpp"] != 1
        || f["crop"] != json!([[0, 0, 1920, 1080]])
        || k["crop"] != f["crop"]
    {
        return Err("FILL/KEY geometry/timecode/crop mismatch".into());
    }
    let fill = entry(root, "program.fill")?;
    let key = entry(root, "program.key")?;
    if key.len() != width as usize * height as usize {
        return Err("KEY length differs".into());
    }
    let key_bgra: Vec<u8> = key.iter().flat_map(|v| [*v, *v, *v, 255]).collect();
    let pixels = |bgra| Pixels {
        bgra,
        width,
        height,
    };
    let normalized = m5::normalize(
        pixels(&fill),
        Some(pixels(&key_bgra)),
        true,
        false,
        paint_token.unwrap_or(number(f, "tc")? as i64),
        Some(paint_token.unwrap_or(number(k, "tc")? as i64)),
    )?;
    Ok((normalized, width, height))
}
fn png(root: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    let decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(entry(root, "editor.png")?),
        png::Limits {
            bytes: 64 * 1024 * 1024,
        },
    );
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("PNG output exceeds bound")?
    ];
    let frame = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    if frame.bit_depth != png::BitDepth::Eight || frame.color_type != png::ColorType::Rgba {
        return Err("native PNG must be RGBA8".into());
    }
    let bgra: Vec<u8> = buf[..frame.buffer_size()]
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    let pixels = Pixels {
        bgra: &bgra,
        width: frame.width,
        height: frame.height,
    };
    let normalized = m5::normalize(pixels, None, false, false, 0, None)?;
    Ok((normalized, frame.width, frame.height))
}
fn run(root: &Path, mode: &str) -> Result<Value, String> {
    if mode == "select" {
        return natural::select(root);
    }
    if mode != "decode" {
        let sender: Value = serde_json::from_slice(&entry(root, "sender-receipt.json")?)
            .map_err(|e| e.to_string())?;
        positive_entry(&sender)?;
    }
    let meta: Value =
        serde_json::from_slice(&entry(root, "program.json")?).map_err(|e| e.to_string())?;
    let (program, width, height) = program(root, &meta)?;
    let pixels = |bgra| Pixels {
        bgra,
        width,
        height,
    };
    let decoded = m5::decode_patch(pixels(&program))?;
    if mode == "decode" {
        return Ok(json!({"decoded":decoded,"width":width,"height":height}));
    }
    let input: Value =
        serde_json::from_slice(&entry(root, "sample.json")?).map_err(|e| e.to_string())?;
    let receipt: Value =
        serde_json::from_slice(&entry(root, "editor-receipt.json")?).map_err(|e| e.to_string())?;
    let action = u32::try_from(number(&receipt, "m5IdentityAction")?).map_err(|e| e.to_string())?;
    let expected: Patch =
        serde_json::from_value(input["expected"].clone()).map_err(|e| e.to_string())?;
    let sender: Value =
        serde_json::from_slice(&entry(root, "sender-receipt.json")?).map_err(|e| e.to_string())?;
    if u64::from(expected.action) != number(&sender["response"]["dispatched"], "seq")? {
        return Err("expected program action differs from actual sender dispatch receipt".into());
    }
    let (editor, ew, eh) = png(root)?;
    if (ew, eh) != (width, height) {
        return Err("editor/program raster mismatch".into());
    }
    if mode == "prepare" {
        use std::io::Write;
        receipt_io::write_with(root, "program.bgra", |f| f.write_all(&program))?;
        receipt_io::write_with(root, "editor.bgra", |f| f.write_all(&editor))?;
        return Ok(
            json!({"verdict":"PREPARED_NOT_JUDGED","decoded":decoded,"width":width,"height":height}),
        );
    }
    let report = m5::judge(
        pixels(&editor),
        pixels(&program),
        None,
        expected,
        action,
        number(&input, "targetUs")?,
        u32::try_from(number(&input, "rateNum")?).map_err(|e| e.to_string())?,
        u32::try_from(number(&input, "rateDen")?).map_err(|e| e.to_string())?,
    )?;
    let verdict = report.lossless_passed();
    let out = json!({"verdict":if verdict{"PASS"}else{"FAIL"},"mode":"Studio lossless pair preflight, NOT four-plane or NDI qualification","expectedEditorAction":action,"lossless":report});
    receipt_io::json(root, "lossless-result.json", &out)?;
    Ok(out)
}
#[test]
#[ignore = "real captured pixels only; K invokes with an owned capture directory after quiet gate"]
fn native_capture_receipt_pair() {
    let root = std::env::var_os("NOPLAYOUT_M5_PAIR_DIR").expect("owned capture directory required");
    let mode = std::env::var("NOPLAYOUT_M5_PAIR_MODE").unwrap_or_else(|_| "pair".into());
    let result = run(Path::new(&root), &mode).unwrap();
    println!("M5_CAPTURE_JSON {result}");
    if mode != "decode" && mode != "select" && mode != "prepare" {
        assert_eq!(
            result["verdict"], "PASS",
            "actual lossless editor/program mismatch retained"
        );
    }
}
