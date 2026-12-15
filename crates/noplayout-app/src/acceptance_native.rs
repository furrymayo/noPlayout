//! Feature-only native-transfer evidence bridge. No path or executable from JS.
use super::*;

fn guard(window: &tauri::WebviewWindow, state: &ScenarioRun) -> Result<(), &'static str> {
    if window.label() != "main"
        || state.id != "native-transfer"
        || !state
            .inputs
            .as_ref()
            .is_some_and(|p| p.starts_with("/Users/Shared/noplayout-kit-m5/work"))
    {
        return Err("native acceptance requires the isolated installed M5 kit");
    }
    Ok(())
}
pub(super) fn complete(state: &ScenarioRun) -> bool {
    state.directory.join("native-events.jsonl").is_file()
        && ["before", "cancel", "folder", "zip", "exists", "reveal"]
            .iter()
            .all(|op| {
                let path = state.directory.join(format!("native-check-{op}.response"));
                fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 1024)
                    && fs::read(path)
                        .ok()
                        .is_some_and(|bytes| manual_response(1, &bytes) == Ok(true))
            })
}
pub(super) fn valid_row(row: &serde_json::Value) -> bool {
    let Some(object) = row.as_object() else {
        return false;
    };
    if object.keys().any(|k| {
        !["kind", "atMs", "apiRttMs", "paints", "takeSeq", "takeAckMs"].contains(&k.as_str())
    }) {
        return false;
    }
    let kind = row["kind"].as_str().unwrap_or("");
    if ![
        "sample",
        "baseline-start",
        "baseline-end",
        "cancel-start",
        "cancel-end",
        "folder-start",
        "folder-end",
        "zip-start",
        "zip-end",
        "exists-start",
        "exists-end",
        "reveal-start",
        "reveal-end",
    ]
    .contains(&kind)
    {
        return false;
    }
    let number = |key: &str| row[key].as_f64().is_some_and(|n| n.is_finite() && n >= 0.0);
    number("atMs")
        && (kind != "sample" || ["apiRttMs", "paints", "takeSeq"].iter().all(|k| number(k)))
        && object.iter().all(|(k, _)| k == "kind" || number(k))
}
pub(super) fn emit(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ScenarioRun>,
    row: serde_json::Value,
) -> Result<(), &'static str> {
    guard(&window, &state)?;
    if !super::native_row_valid(&row) {
        return Err("invalid native observation");
    }
    let path = state.directory.join("native-events.jsonl");
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file() || m.len() > 4 * 1024 * 1024) {
        return Err("native observation log refused");
    }
    let mut bytes = serde_json::to_vec(&row).map_err(|_| "native observation encoding failed")?;
    bytes.push(b'\n');
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|_| "native observation retention failed")
}
pub(super) async fn ready(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ScenarioRun>,
) -> Result<PickerReceipt, &'static str> {
    guard(&window, &state)?;
    let directory = state.directory.clone();
    tauri::async_runtime::spawn_blocking(move || {
        manual_picker(directory, "native-ready".into(), "native-ready")
    })
    .await
    .map_err(|_| "native setup failed")?
}
pub(super) async fn check(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ScenarioRun>,
    op: String,
    writing_seen: bool,
    named_exists: bool,
) -> Result<(), &'static str> {
    guard(&window, &state)?;
    if !["before", "cancel", "folder", "zip", "exists", "reveal"].contains(&op.as_str()) {
        return Err("unknown native checkpoint");
    }
    let directory = state.directory.clone();
    tauri::async_runtime::spawn_blocking(move|| {
        let bytes=serde_json::to_vec(&serde_json::json!({"requestId":1,"op":op,"writingSeen":writing_seen,"namedExists":named_exists})).map_err(|_|"native checkpoint encoding failed")?;
        let pending=directory.join(format!("native-check-{op}.pending"));
        fs::OpenOptions::new().write(true).create_new(true).open(&pending).and_then(|mut f|f.write_all(&bytes)).map_err(|_|"native checkpoint already exists")?;
        fs::rename(pending,directory.join(format!("native-check-{op}.json"))).map_err(|_|"native checkpoint publication failed")?;
        let response=directory.join(format!("native-check-{op}.response"));let started=std::time::Instant::now();
        while started.elapsed()<std::time::Duration::from_secs(250) {
            if response.exists() {
                let metadata=fs::symlink_metadata(&response).map_err(|_|"native response missing")?;
                if !metadata.is_file() || metadata.len()>1024 {return Err("native response refused");}
                if !manual_response(1,&fs::read(response).map_err(|_|"native response read failed")?)? {return Err("native checkpoint failed; see retained audit");}
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Err("native checkpoint response missing")
    }).await.map_err(|_|"native checkpoint task failed")?
}
