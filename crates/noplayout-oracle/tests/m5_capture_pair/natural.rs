//! Acceptance-only bounded rolling capture; never draws/re-times a pixel.
#[path = "paint_pairing.rs"]
mod paint_pairing_tests;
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
        "{\"k\":1,\"inc\":1,\"paintSeq\":1,\"paintedAt\":1,\"width\":1,\"height\":1,\"bpp\":1}\n",
    )
    .unwrap();
    let row = json!({"k":1,"inc":1,"paintSeq":1,"paintedAt":1,"width":1,"height":1,"bpp":4});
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
        let mut keys = Vec::new();
        let complete = text.rfind('\n').map_or("", |end| &text[..end]);
        for line in complete.lines().filter(|s| !s.is_empty()) {
            let value: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
            if keys
                .last()
                .is_some_and(|previous: &Value| previous["k"].as_u64() >= value["k"].as_u64())
            {
                return Err(
                    "non-increasing KEY index cannot prove nearest paint observation".into(),
                );
            }
            keys.push(value);
        }
        if let Some(value) = super::paint_pair::nearest(row, &keys)? {
            let other = number(&value, "k")?;
            let frontier = number(keys.last().ok_or("missing KEY frontier")?, "k")?;
            // Ordered publication proves when no unseen closer slot can win.
            // At the unchanged bound, the observed candidate set is closed.
            let stable = other >= k
                || u128::from(frontier) + 1 >= u128::from(k) + u128::from(k.abs_diff(other));
            let size = |meta: &Value| -> Result<u64, String> {
                number(meta, "width")?
                    .checked_mul(number(meta, "height")?)
                    .and_then(|n| n.checked_mul(meta["bpp"].as_u64()?))
                    .ok_or("raw plane size overflow".into())
            };
            let fill_len = fs::metadata(base.join(format!("fill/{k:08}.raw")))
                .ok()
                .map(|m| m.len());
            let key_len = fs::metadata(base.join(format!("key/{other:08}.raw")))
                .ok()
                .map(|m| m.len());
            if (stable || Instant::now() >= deadline)
                && fill_len == Some(size(row)?)
                && key_len == Some(size(&value)?)
            {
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
    let other = number(&key, "k")?;
    fs::copy(
        base.join(format!("key/{other:08}.raw")),
        target.join("program.key"),
    )
    .map_err(|e| e.to_string())?;
    let epoch: Value =
        serde_json::from_slice(&fs::read(base.join("epoch.json")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let pairing = super::paint_pair::receipt(row, &key, &epoch)?;
    let meta = json!({"fill":row,"key":key,"pairing":pairing,"selection":"first qualifying frame in ordered complete FILL index"});
    fs::write(
        target.join("program.json"),
        serde_json::to_vec_pretty(&meta).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    Ok(meta)
}

fn eligible(time: u64, target: u64, duration: u64, num: u64, den: u64) -> bool {
    time <= duration
        && if target == 0 {
            time <= ENTRY_FIRST_PAINT_MAX_US
        } else {
            u128::from(time.abs_diff(target)) * u128::from(num) <= 1_000_000 * u128::from(den)
        }
}

// Harness only: K2g renderer-healthy no-paint bound (E-057/ADR0068), parent r17.
const ENTRY_FIRST_PAINT_MAX_US: u64 = 250_000;

// R18 coverage only, same K2g bound; no product timing constant or judge change.
const INTERIOR_LATE_MAX_US: u64 = 250_000;

fn lower_reached(time: u64, target: u64, num: u64, den: u64) -> bool {
    time >= target || u128::from(target - time) * u128::from(num) <= 1_000_000 * u128::from(den)
}

fn acquisition(
    time: u64,
    target: u64,
    duration: u64,
    num: u64,
    den: u64,
    next: Option<u64>,
) -> bool {
    if num == 0 || den == 0 || target > duration || time > duration {
        return false;
    }
    if target == 0 || target == duration {
        return eligible(time, target, duration, num, den);
    }
    lower_reached(time, target, num, den)
        && u128::from(time) <= u128::from(target) + u128::from(INTERIOR_LATE_MAX_US)
        && next.is_none_or(|n| {
            time < n && u128::from(n - time) * u128::from(num) > 1_000_000 * u128::from(den)
        })
}

#[test]
fn interior_coverage_bound_is_inclusive_and_end_target_stays_r17() {
    assert!(acquisition(
        10_250_000,
        10_000_000,
        65_000_000,
        60_000,
        1_001,
        Some(65_000_000)
    ));
    assert!(!acquisition(
        10_250_001,
        10_000_000,
        65_000_000,
        60_000,
        1_001,
        Some(65_000_000)
    ));
    assert!(acquisition(
        9_983_317, 10_000_000, 65_000_000, 60_000, 1_001, None
    ));
    assert!(!acquisition(
        9_983_316, 10_000_000, 65_000_000, 60_000, 1_001, None
    ));
    assert!(!acquisition(
        64_980_000, 65_000_000, 65_000_000, 60_000, 1_001, None
    ));
    assert!(!acquisition(
        65_000_001, 65_000_000, 65_000_000, 60_000, 1_001, None
    ));
}

#[test]
fn next_lower_edge_is_strict_and_interiors_cannot_share_a_frame() {
    assert!(acquisition(
        748_999,
        500_000,
        1_000_000,
        1_000,
        1,
        Some(750_000)
    ));
    assert!(!acquisition(
        749_000,
        500_000,
        1_000_000,
        1_000,
        1,
        Some(750_000)
    ));
    assert!(!acquisition(
        749_001,
        500_000,
        1_000_000,
        1_000,
        1,
        Some(750_000)
    ));
    for time in 733_000..=750_000 {
        assert!(
            !(acquisition(time, 500_000, 1_000_000, 60_000, 1_001, Some(750_000))
                && acquisition(time, 750_000, 1_000_000, 60_000, 1_001, Some(1_000_000)))
        );
    }
}

#[test]
fn live_selector_selects_interior_upper_bound_but_refuses_the_next_microsecond() {
    assert_eq!(
        entry_vector(10_250_000, 60_000, 1_001, &[10_000_000]).unwrap()["selected"][0]["decoded"]["timeUs"],
        10_250_000
    );
    assert!(entry_vector(10_250_001, 60_000, 1_001, &[10_000_000]).is_err());
}

#[test]
fn duplicate_interior_targets_cannot_reuse_one_frame() {
    assert!(entry_vector(500_000, 60_000, 1_001, &[500_000, 500_000]).is_err());
}

fn action(root: &Path) -> Result<u64, String> {
    let sender: Value =
        serde_json::from_slice(&entry(root, "sender-receipt.json")?).map_err(|e| e.to_string())?;
    super::positive_entry(&sender)?;
    number(&sender["response"]["dispatched"], "seq")
}

fn matches(p: m5::Patch, plan: &Value, applied_action: u64) -> Result<bool, String> {
    Ok(u64::from(p.fixture) == number(plan, "fixture")?
        && u64::from(p.revision) == number(plan, "revision")?
        && u64::from(p.segment) == number(plan, "segment")?
        && u64::from(p.action) == applied_action)
}

fn entry_control(root: &Path, plan: &Value) -> Result<Value, String> {
    // Closed diagnostic replay: recorded decode failures are not regenerated.
    // Verify the first matching recorded identity against the ORIGINAL raw pair.
    if plan["targets"][0] != 0 {
        return Err("entry control requires the original zero target".into());
    }
    let applied_action = action(root)?;
    let bytes = entry(root, "retained-trace.jsonl")?;
    let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    let mut last = None;
    for line in text.lines() {
        let row: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let k = number(&row, "k")?;
        if last.is_some_and(|old| k <= old) {
            return Err("non-increasing retained trace".into());
        }
        last = Some(k);
        if row.get("decoded").is_none() {
            if row["decodeError"].as_str().is_none() {
                return Err("retained trace has no recorded decode outcome".into());
            }
            continue;
        }
        let p: m5::Patch =
            serde_json::from_value(row["decoded"].clone()).map_err(|e| e.to_string())?;
        if !matches(p, plan, applied_action)? {
            continue;
        }
        if !eligible(
            p.time_us,
            0,
            number(plan, "durationUs")?,
            number(plan, "rateNum")?,
            number(plan, "rateDen")?,
        ) {
            return Err("STOP: first matching retained entry is outside the entry bound".into());
        }
        let meta: Value =
            serde_json::from_slice(&entry(root, "program.json")?).map_err(|e| e.to_string())?;
        if meta["fill"]["k"] != k || meta["key"]["k"] != k || meta["fill"]["tc"] != row["tc"] {
            return Err("retained trace/raw pair binding differs".into());
        }
        let (raw, width, height) = super::program(root, &meta)?;
        if (width, height) != (1920, 1080)
            || m5::decode_patch(Pixels {
                bgra: &raw,
                width,
                height,
            })? != p
        {
            return Err("retained raw identity differs from recorded trace".into());
        }
        return Ok(
            json!({"verdict":"SELECTED_NOT_JUDGED","diagnosticOnly":true,"pixelJudged":false,"selected":[{"k":k,"targetUs":0,"decoded":p,"firstPaintOffsetUs":p.time_us}]}),
        );
    }
    Err("STOP: retained trace has no matching decodable entry".into())
}

fn interior_control(root: &Path, plan: &Value) -> Result<Value, String> {
    let target = number(plan, "controlTargetUs")?;
    let targets = plan["targets"]
        .as_array()
        .ok_or("missing original targets")?;
    let index = targets
        .iter()
        .position(|t| t.as_u64() == Some(target))
        .ok_or("control target not in frozen plan")?;
    let next = targets.get(index + 1).and_then(Value::as_u64);
    let num = number(plan, "rateNum")?;
    let den = number(plan, "rateDen")?;
    let duration = number(plan, "durationUs")?;
    let applied_action = action(root)?;
    let bytes = entry(root, "retained-trace.jsonl")?;
    let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    let mut last = None;
    for line in text.lines() {
        let row: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let k = number(&row, "k")?;
        if last.is_some_and(|old| k <= old) {
            return Err("non-increasing retained trace".into());
        }
        last = Some(k);
        if row.get("decoded").is_none() {
            if row["decodeError"].as_str().is_none() {
                return Err("missing recorded decode outcome".into());
            }
            continue;
        }
        let p: m5::Patch =
            serde_json::from_value(row["decoded"].clone()).map_err(|e| e.to_string())?;
        if !matches(p, plan, applied_action)? || !lower_reached(p.time_us, target, num, den) {
            continue;
        }
        if !acquisition(p.time_us, target, duration, num, den, next) {
            return Err("STOP: first retained interior candidate outside declared coverage".into());
        }
        let meta: Value =
            serde_json::from_slice(&entry(root, "program.json")?).map_err(|e| e.to_string())?;
        if meta["fill"]["k"] != k || meta["key"]["k"] != k || meta["fill"]["tc"] != row["tc"] {
            return Err("retained trace/raw binding differs".into());
        }
        let (raw, width, height) = super::program(root, &meta)?;
        if (width, height) != (1920, 1080)
            || m5::decode_patch(Pixels {
                bgra: &raw,
                width,
                height,
            })? != p
        {
            return Err("retained raw identity differs".into());
        }
        return Ok(
            json!({"verdict":"SELECTED_NOT_JUDGED","diagnosticOnly":true,"pixelJudged":false,"selected":[{"k":k,"targetUs":target,"nextTargetUs":next,"decoded":p}]}),
        );
    }
    Err("STOP: no matching retained interior candidate".into())
}

fn paint_control(root: &Path, plan: &Value) -> Result<Value, String> {
    let target = number(plan, "controlTargetUs")?;
    let action = action(root)?;
    let trace = entry(root, "retained-trace.jsonl")?;
    let mut last = None;
    for line in std::str::from_utf8(&trace)
        .map_err(|e| e.to_string())?
        .lines()
    {
        let row: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let k = number(&row, "k")?;
        if last.is_some_and(|previous| k <= previous) {
            return Err("non-increasing retained FILL trace".into());
        }
        last = Some(k);
        if row.get("decoded").is_none() {
            continue;
        }
        let p: m5::Patch =
            serde_json::from_value(row["decoded"].clone()).map_err(|e| e.to_string())?;
        if !matches(p, plan, action)?
            || !lower_reached(
                p.time_us,
                target,
                number(plan, "rateNum")?,
                number(plan, "rateDen")?,
            )
        {
            continue;
        }
        if !acquisition(
            p.time_us,
            target,
            number(plan, "durationUs")?,
            number(plan, "rateNum")?,
            number(plan, "rateDen")?,
            None,
        ) {
            return Err("retained first FILL outside acquisition coverage".into());
        }
        let base = root.join("dump");
        let fill_text = fs::read_to_string(base.join("fill.jsonl")).map_err(|e| e.to_string())?;
        let fills: Vec<Value> = fill_text
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        let fill = fills
            .iter()
            .find(|f| f["k"] == k)
            .ok_or("original FILL index observation absent")?;
        for field in ["tc", "inc", "paintSeq", "paintedAt"] {
            if fill[field] != row[field] {
                return Err("retained trace/FILL metadata differ".into());
            }
        }
        let meta = save_pair(root, &base, fill, "selected")?;
        let (raw, width, height) = super::program(&root.join("selected"), &meta)?;
        if m5::decode_patch(Pixels {
            bgra: &raw,
            width,
            height,
        })? != p
        {
            return Err("retained raw identity differs".into());
        }
        return Ok(
            json!({"verdict":"SELECTED_NOT_JUDGED","diagnosticOnly":true,"pixelJudged":false,"selected":[{"targetUs":target,"decoded":p,"pair":meta}]}),
        );
    }
    Err("no eligible retained FILL".into())
}

#[test]
fn entry_bound_is_inclusive_and_does_not_widen_interior_targets() {
    assert!(!eligible(250_001, 0, 65_000_000, 60_000, 1_001));
    assert!(eligible(250_000, 0, 65_000_000, 60_000, 1_001));
    assert!(eligible(36_823, 0, 65_000_000, 60_000, 1_001));
    assert!(eligible(9_983_317, 10_000_000, 65_000_000, 60_000, 1_001));
    assert!(!eligible(9_983_316, 10_000_000, 65_000_000, 60_000, 1_001));
    assert!(!eligible(10_016_684, 10_000_000, 65_000_000, 60_000, 1_001));
}

fn entry_vector(time_us: u64, num: u64, den: u64, targets: &[u64]) -> Result<Value, String> {
    // Generated unit vector, never native/NDI or acceptance pixel evidence.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let nonce = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "m5-entry-unit-{}-{nonce}-{}",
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
    let base = root.join("dump");
    fs::create_dir_all(base.join("fill")).unwrap();
    fs::create_dir(base.join("key")).unwrap();
    let patch = m5::Patch {
        fixture: 4,
        revision: 1,
        action: 2,
        segment: 1,
        time_us,
    };
    let mut fill = vec![0; 1920 * 1080 * 4];
    m5::paint_patch(&mut fill, 1920, 1080, patch).unwrap();
    fs::write(base.join("fill/00000001.raw"), fill).unwrap();
    fs::write(base.join("key/00000001.raw"), vec![255; 1920 * 1080]).unwrap();
    let row = json!({"k":1,"tc":77,"inc":1,"paintSeq":1,"paintedAt":1,"width":1920,"height":1080,"bpp":4,"crop":[[0,0,1920,1080]]});
    fs::write(
        base.join("epoch.json"),
        json!({"monoNs":1,"utc100ns":1,"rateNum":num,"rateDen":den}).to_string(),
    )
    .unwrap();
    let mut key = row.clone();
    key["bpp"] = json!(1);
    fs::write(base.join("fill.jsonl"), format!("{row}\n")).unwrap();
    fs::write(base.join("key.jsonl"), format!("{key}\n")).unwrap();
    fs::write(
        root.join("selector.json"),
        json!({"fixture":4,"revision":1,"segment":1,"durationUs":65000000,"targets":targets,"rateNum":num,"rateDen":den,"index":"dump/fill.jsonl"}).to_string(),
    )
    .unwrap();
    fs::write(
        root.join("sender-receipt.json"),
        json!({"entryMode":"natural","request":{"op":"command","command":{"cmd":"play","skipAnimation":false}},"response":{"dispatched":{"seq":2},"result":{"seq":2,"statusCode":200}}}).to_string(),
    )
    .unwrap();
    select(&root)
}

#[test]
fn matching_entry_at_250000_is_selected_by_live_selector() {
    let value = entry_vector(250_000, 60_000, 1_001, &[0]).unwrap();
    assert_eq!(value["verdict"], "SELECTED_NOT_JUDGED");
    assert_eq!(value["selected"][0]["decoded"]["timeUs"], 250_000);
}

#[test]
fn matching_entry_at_250001_stops_even_at_one_frame_per_second() {
    assert!(entry_vector(250_001, 1, 1, &[0]).is_err());
}

#[test]
fn entry_overlap_keeps_the_same_first_eligible_interior_frame() {
    let value = entry_vector(250_000, 60_000, 1_001, &[0, 250_000]).unwrap();
    let selected = value["selected"].as_array().unwrap();
    assert_eq!(selected.len(), 2);
    assert_eq!(
        selected[0]["pair"]["fill"]["k"],
        selected[1]["pair"]["fill"]["k"]
    );
    assert_eq!(selected[1]["targetUs"], 250_000);
}

pub fn select(root: &Path) -> Result<Value, String> {
    let plan: Value =
        serde_json::from_slice(&entry(root, "selector.json")?).map_err(|e| e.to_string())?;
    if plan["entryControl"] == true {
        return entry_control(root, &plan);
    }
    if plan["interiorControl"] == true {
        return interior_control(root, &plan);
    }
    if plan["paintControl"] == true {
        return paint_control(root, &plan);
    }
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
        || targets
            .windows(2)
            .any(|w| w[0].as_u64().unwrap() >= w[1].as_u64().unwrap())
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
    // The publisher atomically seals the real dispatch receipt while output is
    // queued. Bind its action before processing the ordered index; never infer it.
    while !root.join("sender-receipt.json").is_file() {
        if Instant::now() >= deadline {
            return Err("natural dispatch receipt missing within existing 90s bound".into());
        }
        thread::sleep(Duration::from_millis(2));
    }
    let applied_action = action(root)?;
    let mut first_paint = None;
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
            Ok(p) => {
                json!({"k":k,"tc":row["tc"],"decoded":p,"inc":row["inc"],"paintSeq":row["paintSeq"],"paintedAt":row["paintedAt"]})
            }
            Err(e) => json!({"k":k,"tc":row["tc"],"decodeError":e}),
        };
        writeln!(trace, "{record}").map_err(|e| e.to_string())?;
        trace.flush().map_err(|e| e.to_string())?;
        if let Ok(p) = decoded
            && matches(p, &plan, applied_action)?
        {
            if first_paint.is_none() {
                first_paint = Some(p.time_us);
                fs::write(
                    root.join("first-paint.json"),
                    json!({"firstPaintOffsetUs":p.time_us,"decoded":p,"k":k,"tc":row["tc"]})
                        .to_string(),
                )
                .map_err(|e| e.to_string())?;
            }
            loop {
                let target = targets[current].as_u64().unwrap();
                let next = targets.get(current + 1).and_then(Value::as_u64);
                if acquisition(p.time_us, target, duration, num, den, next) {
                    let name = format!("target-{current:02}");
                    let meta = save_pair(root, base, &row, &name)?;
                    selected.push(json!({"directory":name,"targetUs":target,"nextTargetUs":next,"decoded":p,"pair":meta,"firstPaintOffsetUs":first_paint}));
                    fs::write(
                        root.join("selection.json"),
                        serde_json::to_vec_pretty(&selected).unwrap(),
                    )
                    .map_err(|e| e.to_string())?;
                    current += 1;
                    if current == targets.len() {
                        return Ok(json!({"selected":selected,"verdict":"SELECTED_NOT_JUDGED"}));
                    }
                    // R17 entry overlap is the sole reuse exception. Distinct
                    // interiors are separated by strict next-lower-edge bounds.
                    if target == 0 {
                        continue;
                    }
                    break;
                } else if lower_reached(p.time_us, target, num, den) {
                    save_pair(root, base, &row, "missed-target")?;
                    let stop = json!({"verdict":"STOP","reason":"first natural candidate outside frozen acquisition coverage","targetUs":target,"nextTargetUs":next,"firstTooLate":p,"k":k});
                    fs::write(
                        root.join("selection-stop.json"),
                        serde_json::to_vec_pretty(&stop).unwrap(),
                    )
                    .map_err(|e| e.to_string())?;
                    return Err(stop.to_string());
                }
                break;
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
