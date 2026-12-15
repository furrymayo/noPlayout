//! Acceptance-only bounded rolling capture; never draws/re-times a pixel.
use super::{entry, number};
use noplayout_oracle::m5::{self, Pixels};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    thread,
    time::{Duration, Instant},
};

#[test]
fn partial_raw_files_cannot_be_selected_as_complete_pair() {
    let root = std::env::temp_dir().join(format!(
        "m5-pair-short-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    struct Remove(std::path::PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(root.clone());
    fs::create_dir(root.join("fill")).unwrap();
    fs::create_dir(root.join("key")).unwrap();
    fs::write(root.join("fill/00000001.raw"), [0, 0, 0]).unwrap();
    fs::write(root.join("key/00000001.raw"), [255]).unwrap();
    fs::write(
        root.join("key.jsonl"),
        "{\"k\":1,\"width\":1,\"height\":1,\"bpp\":1}\n",
    )
    .unwrap();
    let row = json!({"k":1,"width":1,"height":1,"bpp":4});
    assert!(
        save_pair(&root, &root, &row, "sample").is_err(),
        "metadata publication is not proof that the full raw write finished"
    );
}

fn save_pair(root: &Path, base: &Path, row: &Value, name: &str) -> Result<Value, String> {
    let k = number(row, "k")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let key = loop {
        let text = fs::read_to_string(base.join("key.jsonl")).map_err(|e| e.to_string())?;
        let mut found = None;
        let complete = text.rfind('\n').map_or("", |end| &text[..end]);
        for line in complete.lines().filter(|s| !s.is_empty()) {
            let value: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
            if value["k"] == row["k"] {
                found = Some(value);
                break;
            }
        }
        if let Some(value) = found {
            let size = |meta: &Value| -> Result<u64, String> {
                number(meta, "width")?
                    .checked_mul(number(meta, "height")?)
                    .and_then(|n| n.checked_mul(meta["bpp"].as_u64()?))
                    .ok_or("raw plane size overflow".into())
            };
            let fill_len = fs::metadata(base.join(format!("fill/{k:08}.raw")))
                .map_err(|e| e.to_string())?
                .len();
            let key_len = fs::metadata(base.join(format!("key/{k:08}.raw")))
                .map_err(|e| e.to_string())?
                .len();
            if fill_len == size(row)? && key_len == size(&value)? {
                break value;
            }
        }
        if Instant::now() >= deadline {
            return Err(
                "first selected FILL/KEY is not complete within existing 10s pair bound".into(),
            );
        }
        thread::sleep(Duration::from_millis(2));
    };
    let target = root.join(name);
    fs::create_dir(&target).map_err(|e| e.to_string())?;
    fs::copy(
        base.join(format!("fill/{k:08}.raw")),
        target.join("program.fill"),
    )
    .map_err(|e| e.to_string())?;
    fs::copy(
        base.join(format!("key/{k:08}.raw")),
        target.join("program.key"),
    )
    .map_err(|e| e.to_string())?;
    let meta = json!({"fill":row,"key":key,"selection":"first qualifying frame in ordered complete FILL index"});
    fs::write(
        target.join("program.json"),
        serde_json::to_vec_pretty(&meta).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    Ok(meta)
}

pub fn select(root: &Path) -> Result<Value, String> {
    let plan: Value =
        serde_json::from_slice(&entry(root, "selector.json")?).map_err(|e| e.to_string())?;
    let rel = plan["index"].as_str().ok_or("missing dump index")?;
    if !Path::new(rel)
        .components()
        .all(|p| matches!(p, std::path::Component::Normal(_)))
    {
        return Err("unsafe dump index".into());
    }
    let index = root.join(rel);
    let base = index.parent().ok_or("missing index parent")?;
    let mut reader = BufReader::new(fs::File::open(&index).map_err(|e| e.to_string())?);
    let mut trace = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("selection-trace.jsonl"))
        .map_err(|e| e.to_string())?;
    let targets = plan["targets"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("missing targets")?;
    let duration = number(&plan, "durationUs")?;
    let num = number(&plan, "rateNum")?;
    let den = number(&plan, "rateDen")?;
    if num == 0
        || den == 0
        || targets
            .iter()
            .any(|v| v.as_u64().is_none_or(|t| t > duration))
    {
        return Err("invalid declared targets/rate".into());
    }
    let mut current = 0;
    let mut selected = vec![];
    let mut pending = String::new();
    let mut last = None;
    let deadline = Instant::now() + Duration::from_secs(90); // existing API HTTP bound, not a product deadline
    println!("M5_SELECTOR_READY");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    while Instant::now() < deadline {
        let read = reader.read_line(&mut pending).map_err(|e| e.to_string())?;
        if read == 0 || !pending.ends_with('\n') {
            thread::sleep(Duration::from_millis(2));
            continue;
        }
        let row: Value = serde_json::from_str(&pending).map_err(|e| e.to_string())?;
        pending.clear();
        let k = number(&row, "k")?;
        if last.is_some_and(|old| k <= old) {
            return Err("non-increasing dumped frame index; cannot prove first sample".into());
        }
        last = Some(k);
        if row["width"] != 1920
            || row["height"] != 1080
            || row["bpp"] != 4
            || row["crop"] != json!([[0, 0, 1920, 1080]])
        {
            return Err("unexpected sampler raster/crop".into());
        }
        // Read the actual first 32 full rows only for patch decode. The selected
        // comparison retains the original complete full-raster FILL and KEY.
        let path = base.join(format!("fill/{k:08}.raw"));
        let mut prefix = vec![0; 1920 * 32 * 4];
        fs::File::open(&path)
            .and_then(|mut f| f.read_exact(&mut prefix))
            .map_err(|e| e.to_string())?;
        let decoded = m5::decode_patch(Pixels {
            bgra: &prefix,
            width: 1920,
            height: 32,
        });
        let record = match &decoded {
            Ok(p) => json!({"k":k,"tc":row["tc"],"decoded":p}),
            Err(e) => json!({"k":k,"tc":row["tc"],"decodeError":e}),
        };
        writeln!(trace, "{record}").map_err(|e| e.to_string())?;
        trace.flush().map_err(|e| e.to_string())?;
        if let Ok(p) = decoded
            && u64::from(p.fixture) == number(&plan, "fixture")?
            && u64::from(p.revision) == number(&plan, "revision")?
            && u64::from(p.segment) == number(&plan, "segment")?
        {
            let target = targets[current].as_u64().unwrap();
            let distance = u128::from(p.time_us.abs_diff(target)) * u128::from(num);
            if p.time_us <= duration && distance <= 1_000_000 * u128::from(den) {
                let name = format!("target-{current:02}");
                let meta = save_pair(root, base, &row, &name)?;
                selected.push(json!({"directory":name,"targetUs":target,"decoded":p,"pair":meta}));
                fs::write(
                    root.join("selection.json"),
                    serde_json::to_vec_pretty(&selected).unwrap(),
                )
                .map_err(|e| e.to_string())?;
                current += 1;
                if current == targets.len() {
                    return Ok(json!({"selected":selected,"verdict":"SELECTED_NOT_JUDGED"}));
                }
            } else if p.time_us > target && distance > 1_000_000 * u128::from(den) {
                save_pair(root, base, &row, "missed-target")?;
                let stop = json!({"verdict":"STOP","reason":"first natural frame passed fixed target window without an eligible sample","targetUs":target,"firstTooLate":p,"k":k});
                fs::write(
                    root.join("selection-stop.json"),
                    serde_json::to_vec_pretty(&stop).unwrap(),
                )
                .map_err(|e| e.to_string())?;
                return Err(stop.to_string());
            }
        }
        // Unselected rolling scratch is not a judged sample. Keep its ordered
        // decoded trace, not gigabytes of identical 60fps full-frame rasters.
        fs::remove_file(path).map_err(|e| e.to_string())?;
        let key = base.join(format!("key/{k:08}.raw"));
        if key.is_file() {
            fs::remove_file(key).map_err(|e| e.to_string())?;
        }
    }
    Err("natural sampler exceeded existing 90s API bound; no sample substitution".into())
}
