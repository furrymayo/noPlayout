//! M5 acceptance-only NDI transport. No renderer/output-clock code and no fabricated frames.
use noplayout_frames::clock::{self, Rate};
use noplayout_ndi::{Frame, Grafton, GraftonRuntime, PixelFormat, Runtime, SenderConfig};
use noplayout_oracle::m5;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[path = "m5_ndi_transport/buffer.rs"]
mod buffer;
#[path = "m5_capture_pair/receipt_io.rs"]
mod receipt_io;

fn probe() -> Result<Value, String> {
    match Grafton::new().detect_runtime() {
        Ok(runtime) => Ok(
            json!({"verdict":"NDI_RUNTIME_AVAILABLE","runtimePath":runtime.ndi().info().library_path().map(|p|p.to_string_lossy().into_owned()).unwrap_or_else(||"statically linked; no dynamic runtime path".into()),"version":runtime.version()}),
        ),
        Err(missing) if !missing.searched.is_empty() => Ok(
            json!({"verdict":"NDI_RUNTIME_ABSENT","runtimePath":null,"searched":missing.searched,"message":missing.detail}),
        ),
        Err(missing) => Err(missing.detail),
    }
}
fn split_bgra(pixels: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    if !pixels.len().is_multiple_of(4) {
        return Err("reference BGRA is not whole pixels".into());
    }
    let mut fill = Vec::with_capacity(pixels.len());
    let mut key = Vec::with_capacity(pixels.len());
    for p in pixels.as_chunks::<4>().0 {
        fill.extend_from_slice(&[p[0], p[1], p[2], 255]);
        key.extend_from_slice(&[p[3], p[3], p[3], 255]);
    }
    Ok((fill, key))
}
fn atomic(path: &Path, value: &Value) -> Result<(), String> {
    receipt_io::json(
        path.parent().ok_or("receipt parent missing")?,
        path.file_name()
            .and_then(|n| n.to_str())
            .ok_or("receipt name missing")?,
        value,
    )
}
fn text<'a>(plan: &'a Value, key: &str) -> Result<&'a str, String> {
    plan[key]
        .as_str()
        .ok_or_else(|| format!("missing transport {key}"))
}
fn root(plan: &Value) -> Result<PathBuf, String> {
    let root = PathBuf::from(text(plan, "out")?);
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    Ok(root)
}
fn name(plan: &Value) -> Result<&str, String> {
    let name = text(plan, "source")?;
    if !name.starts_with("NOPLAYOUT M5 ") {
        return Err("refusing an unowned NDI source name".into());
    }
    Ok(name)
}
fn packed_bgra(frame: noplayout_ndi::ReceivedFrame) -> Result<Vec<u8>, String> {
    if frame.width != 1920
        || frame.height != 1080
        || (frame.rate_num, frame.rate_den) != (60_000, 1001)
    {
        return Err("NDI raster/rate differs from the frozen raster".into());
    }
    if ![u32::from_le_bytes(*b"BGRA"), u32::from_le_bytes(*b"BGRX")].contains(&frame.fourcc) {
        return Err(format!("unexpected NDI FourCC {}", frame.fourcc));
    }
    if frame.data.len() != 1920 * 1080 * 4 {
        return Err("invalid NDI packed frame extent".into());
    }
    Ok(frame.data)
}
fn eligible(pixels: &[u8], plan: &Value) -> bool {
    let Ok(patch) = m5::decode_patch(m5::Pixels {
        width: 1920,
        height: 1080,
        bgra: pixels,
    }) else {
        return false;
    };
    if Some(u64::from(patch.fixture)) != plan["fixture"].as_u64()
        || Some(u64::from(patch.revision)) != plan["revision"].as_u64()
        || Some(u64::from(patch.segment)) != plan["segment"].as_u64()
    {
        return false;
    }
    if let Some(exact) = plan["exactTimeUs"].as_u64() {
        return patch.time_us == exact;
    }
    let target = plan["targetTimeUs"].as_u64().unwrap_or(1_000_000);
    // The existing END rule, not a wider NDI window. Pixel identity is still judged separately.
    patch.time_us <= target && (target - patch.time_us) * 60_000 <= 1_000_000 * 1001
}
fn receive(plan: &Value, runtime: &GraftonRuntime) -> Result<Value, String> {
    let root = root(plan)?;
    let source = name(plan)?;
    let stop = PathBuf::from(text(plan, "stop")?);
    let mut receivers = Vec::new();
    for plane in ["FILL", "KEY"] {
        let source = runtime
            .find_source(&format!("{source} {plane}"), Duration::from_secs(10))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("NDI source missing: {source} {plane}"))?;
        receivers.push(runtime.receiver(source).map_err(|e| e.to_string())?);
    }
    let mut stream = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(root.join("frames.jsonl"))
        .map_err(|e| e.to_string())?;
    atomic(
        &root.join("ready.json"),
        &json!({"ready":true,"source":source}),
    )?;
    let started = Instant::now();
    let mut active = false;
    let mut count = 0u64;
    let mut windows = buffer::Buffer::default();
    while !stop.exists() {
        if let Some(path) = plan["programSelection"].as_str() {
            let path = Path::new(path);
            if path.is_file() {
                if fs::metadata(path).map_err(|e| e.to_string())?.len() > 64 * 1024 {
                    return Err("oversized program selection receipt".into());
                }
                let selected: Vec<Value> =
                    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let expected: Vec<m5::Patch> = selected
                    .iter()
                    .map(|s| serde_json::from_value(s["decoded"].clone()))
                    .collect::<Result<_, _>>()
                    .map_err(|e| e.to_string())?;
                if Some(expected.len()) == plan["targets"].as_array().map(Vec::len)
                    && windows.complete(&expected)
                {
                    atomic(
                        &root.join("candidates-ready.json"),
                        &json!({"verdict":"CAPTURED_NOT_JUDGED","selected":expected}),
                    )?;
                    break;
                }
            }
        }
        if started.elapsed() > Duration::from_secs(90) {
            return Err("NDI acquisition exceeded the existing 90-second transport bound".into());
        }
        for (index, receiver) in receivers.iter_mut().enumerate() {
            if let Some(frame) = receiver
                .capture_video(Duration::from_millis(1))
                .map_err(|e| e.to_string())?
            {
                let timecode = frame.timecode_100ns;
                let metadata = frame.metadata.clone();
                let pixels = packed_bgra(frame)?;
                if plan.get("targets").is_some() {
                    let keep = index == 0 && buffer::eligible(&pixels, plan)?;
                    windows.push(
                        index,
                        timecode,
                        pixels,
                        json!(metadata),
                        keep,
                        (&root, &mut stream),
                    )?;
                    count = windows.count;
                    continue;
                }
                if index == 0 {
                    active |= eligible(&pixels, plan)
                }
                if !active {
                    continue;
                }
                if count >= 128 {
                    return Err("NDI raw spool reached its 128-frame cap; retained acquisition is not a pass".into());
                }
                let path = format!("{count:08}.raw");
                fs::write(root.join(&path), &pixels).map_err(|e| e.to_string())?;
                writeln!(stream,"{}",json!({"plane":if index==0{"FILL"}else{"KEY"},"path":path,"timecode":timecode,"metadata":metadata,"width":1920,"height":1080,"stride":7680,"bytes":pixels.len()})).map_err(|e|e.to_string())?;
                stream.flush().map_err(|e| e.to_string())?;
                count += 1;
            }
        }
    }
    let counters: Vec<Value> = receivers.iter().enumerate().map(|(index, receiver)| {
        match receiver.inner().connection_stats() {
            Ok(stats) => json!({"plane":if index==0{"FILL"}else{"KEY"},"videoFramesReceived":stats.video_frames_received(),"videoFramesDropped":stats.video_frames_dropped(),"diagnosticOnly":true}),
            Err(_) => json!({"plane":if index==0{"FILL"}else{"KEY"},"status":"UNAVAILABLE","videoFramesDropped":null,"diagnosticOnly":true}),
        }
    }).collect();
    Ok(
        json!({"verdict":"CAPTURED_NOT_JUDGED","frames":count,"source":source,"sdkCounters":counters}),
    )
}
fn reference(plan: &Value, runtime: &GraftonRuntime) -> Result<Value, String> {
    let root = root(plan)?;
    let source = name(plan)?;
    let stop = PathBuf::from(text(plan, "stop")?);
    let go = PathBuf::from(text(plan, "go")?);
    let mut pixels = fs::read(text(plan, "programFill")?).map_err(|e| e.to_string())?;
    let alpha = fs::read(text(plan, "programKey")?).map_err(|e| e.to_string())?;
    if pixels.len() != 1920 * 1080 * 4 || alpha.len() != 1920 * 1080 {
        return Err("reference is not the retained unshaped program FILL/KEY".into());
    }
    for (p, a) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(alpha) {
        p[3] = a;
    }
    let (fill, key) = split_bgra(&pixels)?;
    let planes = [fill, key];
    let mut senders = Vec::new();
    for plane in ["FILL", "KEY"] {
        senders.push(
            runtime
                .create_sender(&SenderConfig {
                    name: format!("{source} {plane}"),
                    rate_num: 60_000,
                    rate_den: 1001,
                })
                .map_err(|e| e.to_string())?,
        );
    }
    atomic(
        &root.join("ready.json"),
        &json!({"ready":true,"source":source}),
    )?;
    let rate = Rate::P5994;
    let began = Instant::now();
    let mut k = 0u64;
    while !stop.exists() {
        if began.elapsed() > Duration::from_secs(90) {
            return Err("reference transport exceeded the existing 90-second bound".into());
        }
        if !go.exists() {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        for (sender, data) in senders.iter_mut().zip(&planes) {
            let frame = Frame {
                width: 1920,
                height: 1080,
                format: PixelFormat::Bgrx,
                rate_num: rate.num,
                rate_den: rate.den,
                timecode_100ns: clock::tc_k(0, k, rate),
                metadata: String::new(),
                data: data.clone(),
            };
            let _displaced = sender.submit(frame).map_err(|e| e.to_string())?;
        }
        k += 1;
        std::thread::sleep(Duration::from_nanos(1_001_000_000_000 / 60_000));
    }
    for sender in &mut senders {
        let _released = sender.reclaim();
    }
    Ok(
        json!({"verdict":"SENT_NOT_JUDGED","slots":k,"source":source,"input":"retained actual unshaped program FILL/KEY; no identity stamping"}),
    )
}
fn raw(root: &Path, row: &Value) -> Result<Vec<u8>, String> {
    let name = text(row, "path")?;
    if Path::new(name).components().count() != 1
        || !Path::new(name)
            .components()
            .all(|p| matches!(p, std::path::Component::Normal(_)))
    {
        return Err("unsafe NDI capture entry".into());
    }
    let path = root.join(name);
    let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() != 1920 * 1080 * 4
    {
        return Err("invalid retained NDI raster".into());
    }
    fs::read(path).map_err(|e| e.to_string())
}
fn normalize_received(plan: &Value) -> Result<Value, String> {
    let capture = Path::new(text(plan, "capture")?);
    let out = root(plan)?;
    let expected: m5::Patch =
        serde_json::from_value(plan["expected"].clone()).map_err(|e| e.to_string())?;
    let rows: Vec<Value> = fs::read_to_string(capture.join("frames.jsonl"))
        .map_err(|e| e.to_string())?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    let mut chosen = None;
    for row in rows.iter().filter(|r| r["plane"] == "FILL") {
        let pixels = raw(capture, row)?;
        if m5::decode_patch(m5::Pixels {
            width: 1920,
            height: 1080,
            bgra: &pixels,
        })
        .ok()
            == Some(expected)
        {
            chosen = Some((row, pixels));
            break;
        }
    }
    let (fill, pixels) = chosen.ok_or("no NDI FILL matches the retained program identity/time")?;
    let tc = fill["timecode"]
        .as_i64()
        .ok_or("NDI FILL timecode missing")?;
    let key = rows
        .iter()
        .find(|r| r["plane"] == "KEY" && r["timecode"].as_i64() == Some(tc))
        .ok_or("the FIRST matching NDI FILL has no exact-timecode KEY; no replacement selected")?;
    let key_pixels = raw(capture, key)?;
    let image = |bgra| m5::Pixels {
        width: 1920,
        height: 1080,
        bgra,
    };
    let normalized = m5::normalize(
        image(&pixels),
        Some(image(&key_pixels)),
        true,
        false,
        tc,
        Some(tc),
    )?;
    receipt_io::write_with(&out, "normalized.bgra", |f| f.write_all(&normalized))?;
    Ok(
        json!({"verdict":"PREPARED_NOT_JUDGED","fill":fill,"key":key,"decoded":expected,"normalization":"existing m5::normalize, separate unshaped FILL/KEY at exact timecode"}),
    )
}
#[test]
#[ignore = "explicit kit-owned transport entry; never a software qualification row"]
fn m5_ndi_transport_entry() {
    let plan: Value = serde_json::from_slice(
        &fs::read(std::env::var_os("NOPLAYOUT_M5_NDI_PLAN").expect("NDI plan path"))
            .expect("read NDI plan"),
    )
    .expect("parse NDI plan");
    let output = root(&plan).expect("NDI result root");
    if plan["mode"] == "normalize" {
        let result = normalize_received(&plan).expect("actual received raster normalization");
        atomic(&output.join("result.json"), &result).expect("normalization receipt");
        println!("M5_NDI_JSON {result}");
        return;
    }
    if matches!(plan["mode"].as_str(), Some("receive" | "reference")) {
        name(&plan).expect("owned source before runtime/network activity");
    }
    let availability = probe().expect("probe NDI runtime");
    println!("M5_NDI_RUNTIME {availability}");
    atomic(&output.join("runtime.json"), &availability).expect("runtime receipt");
    if plan["mode"] == "probe" || availability["verdict"] == "NDI_RUNTIME_ABSENT" {
        return;
    }
    let runtime = Grafton::new().detect_runtime().expect("probed NDI runtime");
    let result = match plan["mode"].as_str() {
        Some("receive") => receive(&plan, &runtime),
        Some("reference") => reference(&plan, &runtime),
        _ => Err("unknown NDI transport mode".into()),
    };
    let result = result.unwrap_or_else(|error| json!({"verdict":"FAIL","error":error}));
    atomic(&output.join("result.json"), &result).expect("transport receipt");
    assert_ne!(result["verdict"], "FAIL", "{result}");
}
#[test]
fn runtime_probe_needs_no_capture_inputs_and_names_loaded_or_searched_locations() {
    let value =
        probe().expect("actual runtime probe must report availability without capture files");
    assert!(
        value["runtimePath"].is_string()
            || value["searched"].as_array().is_some_and(|a| !a.is_empty())
    );
}
#[test]
fn plain_reference_preserves_rgb_and_actual_alpha_without_painting_identity() {
    let (fill, key) = split_bgra(&[2, 4, 6, 8, 9, 10, 11, 12]).unwrap();
    assert_eq!(fill, [2, 4, 6, 255, 9, 10, 11, 255]);
    assert_eq!(key, [8, 8, 8, 255, 12, 12, 12, 255]);
    assert!(split_bgra(&[1, 2, 3]).is_err());
}
#[test]
fn generated_unit_normalization_binds_first_fill_exact_key_and_never_changes_raw() {
    let directory =
        std::env::temp_dir().join(format!("m5-ndi-normalization-unit-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(directory.clone());
    let expected = m5::Patch {
        fixture: 1,
        revision: 1,
        segment: 1,
        action: 2,
        time_us: 1_000_000,
    };
    let mut fill = vec![128u8; 1920 * 1080 * 4];
    m5::paint_patch(&mut fill, 1920, 1080, expected).unwrap();
    let key = vec![255u8; fill.len()];
    fs::write(directory.join("fill.raw"), &fill).unwrap();
    fs::write(directory.join("key.raw"), &key).unwrap();
    let row = |plane: &str, path: &str, timecode: i64| json!({"plane":plane,"path":path,"timecode":timecode});
    let first = row("FILL", "fill.raw", 1);
    let later = row("FILL", "fill.raw", 2);
    let later_key = row("KEY", "key.raw", 2);
    let write_rows = |rows: &[Value]| {
        fs::write(
            directory.join("frames.jsonl"),
            rows.iter().map(|r| format!("{r}\n")).collect::<String>(),
        )
        .unwrap()
    };
    let out = directory.join("normalized");
    let plan = json!({"capture":directory,"out":out,"expected":expected});
    write_rows(&[first.clone(), later.clone(), later_key.clone()]);
    assert!(
        normalize_received(&plan)
            .unwrap_err()
            .contains("FIRST matching")
    );
    assert!(!out.join("normalized.bgra").exists());
    write_rows(&[first, row("KEY", "key.raw", 1), later, later_key]);
    let result = normalize_received(&plan).unwrap();
    assert_eq!(result["fill"]["timecode"], 1);
    let normalized = fs::read(out.join("normalized.bgra")).unwrap();
    assert_eq!(
        m5::decode_patch(m5::Pixels {
            bgra: &normalized,
            width: 1920,
            height: 1080
        })
        .unwrap(),
        expected
    );
    assert_eq!(fs::read(directory.join("fill.raw")).unwrap(), fill);
    assert_eq!(fs::read(directory.join("key.raw")).unwrap(), key);
}
