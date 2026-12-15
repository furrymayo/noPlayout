//! Native Studio proof. The Python driver authors through Edit HTTP and runs isolated real
//! engines; this Rust target decodes only the output process's unchanged BGRA dump bytes.
use noplayout_oracle::m5::{self, Pixels};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path, process::Command};

fn read_json(path: &Path) -> Result<Value, String> {
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
fn verify(root: &Path) -> Result<Value, String> {
    let inputs = read_json(&root.join("native-inputs.json"))?;
    let mut verdicts = vec![];
    for case in inputs["runs"].as_array().ok_or("missing native runs")? {
        let dir = Path::new(case["directory"].as_str().ok_or("missing directory")?);
        let observations = read_json(&dir.join("observations.json"))?;
        let index = dir.join(observations["index"].as_str().ok_or("missing index")?);
        let text = fs::read_to_string(&index).map_err(|e| e.to_string())?;
        let end = observations["endK"]
            .as_u64()
            .ok_or("missing window boundary")?;
        let mut frames = 0;
        let mut warmup = 0;
        let mut times = BTreeSet::new();
        for line in text.lines() {
            let row: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
            let k = row["k"].as_u64().ok_or("missing output slot")?;
            if k > end {
                continue;
            } // Explicit pre-teardown window fixed before evidence read.
            if row["width"] != 1920
                || row["height"] != 1080
                || row["bpp"] != 4
                || row["crop"] != json!([[0, 0, 512, 32]])
            {
                return Err(format!("unexpected real output geometry at slot {k}"));
            }
            let bytes = fs::read(
                index
                    .parent()
                    .unwrap()
                    .join("fill")
                    .join(format!("{k:08}.raw")),
            )
            .map_err(|e| e.to_string())?;
            if bytes.len() != 512 * 32 * 4 {
                return Err("cropped BGRA size differs".into());
            }
            let pixels = Pixels {
                bgra: &bytes,
                width: 512,
                height: 32,
            };
            if !case["positive"].as_bool().ok_or("missing case mode")? {
                if bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[..3] != [0, 0, 0])
                    || m5::decode_patch(pixels).is_ok()
                {
                    return Err(format!(
                        "ordinary runtime painted the reserved patch region at slot {k}"
                    ));
                }
                frames += 1;
                continue;
            }
            let patch = match m5::decode_patch(pixels) {
                Ok(patch) => patch,
                Err(_) if frames == 0 => {
                    warmup += 1;
                    continue;
                } // Initial unpainted slots retained, never mistaken for decoded media.
                Err(error) => {
                    return Err(format!(
                        "patch disappeared/corrupted after first decoded paint at slot {k}: {error}"
                    ));
                }
            };
            // Fixture zero is an intentionally decoded NEGATIVE control, never a judge expectation.
            if u64::from(patch.fixture) != case["fixture"].as_u64().unwrap()
                || u64::from(patch.revision) != inputs["revision"].as_u64().unwrap()
                || !observations["actions"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(patch.action))
            {
                return Err(format!(
                    "wrong real registry/revision/action identity at slot {k}: {patch:?}"
                ));
            }
            let samples = observations["samples"]
                .as_array()
                .ok_or("missing evaluated samples")?;
            let found = samples.iter().any(|sample| {
                let segment = if patch.fixture == 0 || sample["segmentId"].is_null() {
                    Some(0)
                } else {
                    inputs["segments"][sample["segmentId"].as_str().unwrap_or("")].as_u64()
                };
                sample["action"] == patch.action
                    && segment == Some(u64::from(patch.segment))
                    && sample["timeMs"].as_f64().is_some_and(|ms| {
                        ms.is_finite() && ms >= 0.0 && (ms * 1000.0).round() == patch.time_us as f64
                    })
            });
            if !found {
                return Err(format!(
                    "slot {k}: decoded microseconds/segment/action do not equal an actual evaluation sample: {patch:?}"
                ));
            }
            times.insert(patch.time_us);
            frames += 1;
        }
        if frames < 10 || (case["positive"] == true && times.len() < 2) {
            return Err(format!(
                "native proof is vacuous: frames={frames}, distinct evaluated times={}",
                times.len()
            ));
        }
        verdicts.push(json!({"fixture":case["fixture"],"positive":case["positive"],"decodedOrBlackFrames":frames,"initialUnpaintedSlotsRetained":warmup,"distinctEvaluationTimes":times.len()}));
    }
    if verdicts.len() != 3 {
        return Err("native registered/unregistered/ordinary cases not all exercised".into());
    }
    Ok(json!(verdicts))
}

fn png_bgra(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    let decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(fs::read(path).map_err(|e| e.to_string())?),
        png::Limits {
            bytes: 64 * 1024 * 1024,
        },
    );
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buffer = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("PNG output exceeds bound")?
    ];
    let frame = reader.next_frame(&mut buffer).map_err(|e| e.to_string())?;
    if frame.bit_depth != png::BitDepth::Eight {
        return Err("native PNG must be 8-bit".into());
    }
    let mut bgra = Vec::with_capacity(frame.width as usize * frame.height as usize * 4);
    match frame.color_type {
        png::ColorType::Rgba => {
            for p in buffer[..frame.buffer_size()].as_chunks::<4>().0 {
                bgra.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
            }
        }
        png::ColorType::Rgb => {
            for p in buffer[..frame.buffer_size()].as_chunks::<3>().0 {
                bgra.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
        _ => return Err("unexpected native PNG color type".into()),
    }
    Ok((bgra, frame.width, frame.height))
}

fn verify_editor(root: &Path) -> Result<Value, String> {
    let inputs = read_json(&root.join("native-inputs.json"))?;
    let mut verdicts = Vec::new();
    for case in inputs["runs"].as_array().ok_or("missing native cases")? {
        let dir = Path::new(case["directory"].as_str().ok_or("missing case directory")?);
        let data = read_json(&dir.join("editor-observations.json"))?;
        let captures = data["captures"]
            .as_array()
            .ok_or("editor captures absent")?;
        if captures.len() != 5 {
            return Err("five named editor captures including dirty draft required".into());
        }
        let mut times = BTreeSet::new();
        for row in captures {
            let receipt = &row["receipt"];
            let (bgra, width, height) =
                png_bgra(Path::new(row["png"].as_str().ok_or("missing real PNG")?))?;
            if width != 1920 || height != 1080 {
                return Err("native editor raster differs".into());
            }
            let pixels = Pixels {
                bgra: &bgra,
                width,
                height,
            };
            if case["positive"] == false {
                for y in 0..32_usize {
                    for x in 0..512_usize {
                        if bgra[(y * width as usize + x) * 4..][..3] != [0, 0, 0] {
                            return Err("ordinary editor reserved RGB is not black".into());
                        }
                    }
                }
                if m5::decode_patch(pixels).is_ok() || receipt.get("m5IdentityAction").is_some() {
                    return Err("ordinary editor enabled identity".into());
                }
                continue;
            }
            let decoded = m5::decode_patch(pixels)?;
            let action = receipt["m5IdentityAction"]
                .as_u64()
                .ok_or("capture action receipt absent")?;
            let fixture = row
                .get("fixture")
                .unwrap_or(&case["fixture"])
                .as_u64()
                .ok_or("expected fixture absent")?;
            let segment = if fixture == 0 {
                0
            } else {
                inputs["segments"][receipt["segmentId"]
                    .as_str()
                    .ok_or("capture segment absent")?]
                .as_u64()
                .ok_or("capture segment not registered")?
            };
            let ms = receipt["timeMs"]
                .as_f64()
                .ok_or("capture evaluation time absent")?;
            if !ms.is_finite()
                || ms < 0.0
                || u64::from(decoded.fixture) != fixture
                || u64::from(decoded.segment) != segment
                || u64::from(decoded.revision) != inputs["revision"].as_u64().unwrap()
                || u64::from(decoded.action) != action
                || row["expectedAction"] != action
                || (row["name"] != "editor-dirty" && data["initialAction"] != action)
                || decoded.time_us != (ms * 1000.0).round() as u64
            {
                return Err(format!(
                    "editor pixels differ from real capture/evaluation identity: {decoded:?}"
                ));
            }
            times.insert(decoded.time_us);
        }
        if case["positive"] == true && times.len() < 3 {
            return Err("editor time proof is vacuous".into());
        }
        if data["afterCR1"]["paused"] != false {
            return Err("existing CR1 did not resume".into());
        }
        verdicts.push(json!({"fixture":case["fixture"],"positive":case["positive"],"captures":captures.len(),"distinctDecodedTimes":times.len(),"editorAction":data["initialAction"],"afterSeekResume":true}));
    }
    if verdicts.len() != 3 {
        return Err("both ordinary and hook editor cases required".into());
    }
    Ok(json!(verdicts))
}

#[test]
#[ignore = "real CEF on Studio; requires quiet-window, built web/CEF bundle, frozen ordinary and test-hook engines"]
fn r9_program_patch_decodes_from_the_same_evaluation_sample() {
    run_native(false);
}

#[test]
#[ignore = "real CEF on Studio; requires quiet-window and both frozen engine variants"]
fn r11_both_planes_bind_real_identity_and_ordinary_refuses_both() {
    run_native(true);
}

fn run_native(editor: bool) {
    let base = std::env::var_os("NOPLAYOUT_IDENTITY_EVIDENCE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = base.join(format!("identity-native-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let log = fs::File::create(root.join("driver.log")).unwrap();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut driver = Command::new("python3");
    driver
        .arg(repo.join("scripts/m5/identity_native.py"))
        .arg("--output")
        .arg(root.join("native"));
    if editor {
        driver.arg("--editor");
    }
    let output = driver.stdout(log.try_clone().unwrap()).stderr(log).status();
    let result = match output {
        Ok(status) if status.success() => verify(&root.join("native")).and_then(|program| {
            if editor {
                Ok(json!({"program":program,"editor":verify_editor(&root.join("native"))?}))
            } else {
                Ok(program)
            }
        }),
        other => Err(format!(
            "native driver failed: {other:?}; retained {}",
            root.display()
        )),
    };
    let receipt = json!({"head":option_env!("NOPLAYOUT_BUILD_HEAD"),"cases":[{"name":if editor {"r11_both_planes_bind_real_identity_and_ordinary_refuses_both"}else{"r9_program_patch_decodes_from_the_same_evaluation_sample"},"verdict":if result.is_ok(){"PASS"}else{"FAIL"},"detail":match &result {Ok(value)=>value.to_string(),Err(error)=>error.clone()}}]});
    fs::write(
        root.join("receipt.json"),
        serde_json::to_vec_pretty(&receipt).unwrap(),
    )
    .unwrap();
    println!(
        "native identity receipt: {}",
        root.join("receipt.json").display()
    );
    assert!(result.is_ok(), "{}", result.unwrap_err());
}
