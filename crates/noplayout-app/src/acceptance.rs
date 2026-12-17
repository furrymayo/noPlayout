//! Feature-only scenarios in the actual embedded UI; never a live profile.
//! Bootstrap is engine-free; native transfer uses only its isolated show through ordinary APIs.
//! Driver/tooling evidence is NOT F1–F7 authoring or physical M2 qualification (ADR 0166).
use serde::{Deserialize, Serialize};
#[path = "acceptance_native.rs"]
mod native;
use native::valid_row as native_row_valid;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Row {
    index: usize,
    target: String,
    kind: String,
    status: String,
    elapsed_ms: f64,
    observed: String,
    reason: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Report {
    scenario: String,
    evidence: String,
    passed: bool,
    rows: Vec<Row>,
}
impl Report {
    fn valid(&self) -> bool {
        self.scenario == "bootstrap"
            && self.evidence == "real-tauri-shell-gestures"
            && self.rows.len() <= 3
            && self.rows.iter().all(|r| {
                r.index < 3
                    && ["show-menu-button", "show-menu"].contains(&r.target.as_str())
                    && ["click", "expect"].contains(&r.kind.as_str())
                    && ["passed", "failed"].contains(&r.status.as_str())
                    && r.elapsed_ms.is_finite()
                    && (0.0..=60_000.0).contains(&r.elapsed_ms)
                    && r.observed.len() <= 1024
                    && r.reason.as_ref().is_none_or(|s| s.len() <= 256)
            })
            && (!self.passed
                || (self.rows.len() == 3 && self.rows.iter().all(|r| r.status == "passed")))
    }
}

#[tauri::command]
fn m5_acceptance_finish(window: tauri::WebviewWindow, report: Report) -> Result<(), &'static str> {
    if window.label() != "main" || !report.valid() {
        return Err("invalid bootstrap result");
    }
    println!(
        "M5_BOOTSTRAP {}",
        serde_json::to_string(&report).map_err(|_| "result encoding failed")?
    );
    window.app_handle().exit(if report.passed { 0 } else { 1 });
    Ok(())
}

pub(super) fn bootstrap() {
    let mut context = tauri::generate_context!();
    // No persistent WKWebView storage, no engine, no discovery, no settings/token reads.
    // The same compiled App/controls/handlers are loaded; only the shell gesture spike runs.
    context.config_mut().identifier = "org.noplayout.m5.bootstrap".into();
    for window in &mut context.config_mut().app.windows {
        window.incognito = true;
    }
    let app = tauri::Builder::default()
        .append_invoke_initialization_script("window.__NOPLAYOUT_M5_BOOTSTRAP__ = true;")
        .invoke_handler(tauri::generate_handler![m5_acceptance_finish])
        .setup(|app| {
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(30));
                eprintln!("M5 bootstrap exceeded its 30 second operation bound");
                handle.exit(2);
            });
            Ok(())
        })
        .build(context)
        .expect("M5 bootstrap window creation failed");
    app.run(|_, _| {});
}

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

const SCENARIOS: &[&str] = &[
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F4-linked",
    "behaviours",
    "native-transfer",
];
const EXPORT_LIMIT: usize = 2 * 1024 * 1024;

/// Observe D15's real native ZIP in the explicit run inputs. No arbitrary path/IPC.
fn retain_native_export(inputs: &Path, directory: &Path, id: &str) -> Result<(), &'static str> {
    use std::io::Read;
    if !SCENARIOS.contains(&id) || id == "native-transfer" {
        return Err("unknown authoring export");
    }
    let source = inputs.join("native-destination/M5-fixture.zip");
    if source.canonicalize().map_err(|_| "native ZIP missing")? != source {
        return Err("native ZIP symlink refused");
    }
    let metadata = fs::symlink_metadata(&source).map_err(|_| "native ZIP missing")?;
    if !metadata.is_file() || metadata.len() > EXPORT_LIMIT as u64 {
        return Err("native ZIP exceeds capture bound");
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let mut bytes = Vec::new();
    options
        .open(source)
        .map_err(|_| "native ZIP open failed")?
        .take(EXPORT_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "native ZIP read failed")?;
    if bytes.len() > EXPORT_LIMIT || zip::ZipArchive::new(std::io::Cursor::new(&bytes)).is_err() {
        return Err("native ZIP is invalid");
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join(format!("{id}.zip")))
        .and_then(|mut file| file.write_all(&bytes))
        .map_err(|_| "native ZIP retention failed")
}

#[derive(Clone)]
pub(super) struct ScenarioRun {
    id: String,
    directory: PathBuf,
    inputs: Option<PathBuf>,
    automatic_picker: Arc<AtomicBool>,
}

/// No live-profile fallback. A test scenario needs an explicitly isolated, existing root.
fn scenario_sandbox(path: &Path, scratch: &Path) -> Result<PathBuf, &'static str> {
    let canonical = path
        .canonicalize()
        .map_err(|_| "scenario sandbox missing")?;
    let scratch = scratch
        .canonicalize()
        .map_err(|_| "task scratch unavailable")?;
    let kit_work = Path::new("/Users/Shared/noplayout-kit-m5/work");
    let in_scratch = canonical
        .strip_prefix(&scratch)
        .ok()
        .and_then(|p| p.components().next())
        .is_some_and(|part| part.as_os_str().to_string_lossy().starts_with("m5-"));
    if !canonical.is_dir() || (!in_scratch && !canonical.starts_with(kit_work)) {
        return Err("scenario root is outside the isolated M5 sandbox");
    }
    Ok(canonical)
}

pub(super) fn requested_run() -> Option<ScenarioRun> {
    let args: Vec<_> = std::env::args().collect();
    let at = args.iter().position(|a| a == "--m5-scenario")?;
    let checked = || -> Result<ScenarioRun, &'static str> {
        let id = args
            .get(at + 1)
            .filter(|id| SCENARIOS.contains(&id.as_str()))
            .ok_or("unknown compiled M5 scenario")?
            .clone();
        let data =
            std::env::var_os("NOPLAYOUT_DATA_DIR").ok_or("explicit M5 data sandbox required")?;
        let scratch = std::env::temp_dir();
        let data = scenario_sandbox(Path::new(&data), &scratch)?;
        let directory = data.join("m5-acceptance");
        fs::create_dir(&directory)
            .map_err(|_| "M5 result directory already exists or cannot be created")?;
        let inputs = std::env::var_os("NOPLAYOUT_M5_INPUTS")
            .map(|p| scenario_sandbox(Path::new(&p), &scratch))
            .transpose()?;
        Ok(ScenarioRun {
            id,
            directory,
            inputs,
            automatic_picker: Arc::new(AtomicBool::new(false)),
        })
    };
    Some(checked().unwrap_or_else(|error| {
        eprintln!("M5 scenario refused: {error}");
        std::process::exit(2)
    }))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ScenarioReport {
    scenario: String,
    evidence: String,
    status: String,
    reason: Option<String>,
    actions: Vec<serde_json::Value>,
}

#[tauri::command]
fn m5_scenario_finish(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ScenarioRun>,
    report: ScenarioReport,
) -> Result<(), &'static str> {
    let encoded = serde_json::to_vec(&report).map_err(|_| "invalid scenario result")?;
    let passed = report.status == "passed";
    if window.label() != "main"
        || report.scenario != state.id
        || report.evidence != "real-tauri-control-sequence"
        || !["passed", "failed", "blocked"].contains(&report.status.as_str())
        || report.actions.len() > 2048
        || encoded.len() > 256 * 1024
        || (passed && state.id == "native-transfer" && !native::complete(&state))
        || (passed
            && state.id != "native-transfer"
            && (report
                .actions
                .last()
                .is_none_or(|a| a["action"]["target"] != "u2-export-download")))
    {
        return Err("invalid or incomplete scenario result");
    }
    if passed && state.id != "native-transfer" {
        retain_native_export(
            state.inputs.as_deref().ok_or("owned inputs missing")?,
            &state.directory,
            &state.id,
        )?;
        if !state.directory.join(format!("{}.zip", state.id)).is_file() {
            return Err("native ZIP retention missing");
        }
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(state.directory.join("result.json"))
        .and_then(|mut file| file.write_all(&encoded))
        .map_err(|_| "result retention failed")?;
    println!("M5_SCENARIO {}", String::from_utf8_lossy(&encoded));
    window.app_handle().exit(if passed { 0 } else { 1 });
    Ok(())
}

fn decode_export(text: &str) -> Result<Vec<u8>, &'static str> {
    if text.len() > EXPORT_LIMIT.div_ceil(3) * 4 || !text.len().is_multiple_of(4) {
        return Err("export exceeds capture bound or malformed base64");
    }
    let value = |c: u8| -> Result<u32, &'static str> {
        match c {
            b'A'..=b'Z' => Ok(u32::from(c - b'A')),
            b'a'..=b'z' => Ok(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Ok(u32::from(c - b'0') + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("invalid export base64"),
        }
    };
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let count = text.len() / 4;
    for (index, block) in text.as_bytes().as_chunks::<4>().0.iter().enumerate() {
        let padding = usize::from(block[3] == b'=') + usize::from(block[2] == b'=');
        if padding > 0 && index + 1 != count || block[2] == b'=' && block[3] != b'=' {
            return Err("invalid export padding");
        }
        let a = value(block[0])?;
        let b = value(block[1])?;
        let c = if block[2] == b'=' {
            0
        } else {
            value(block[2])?
        };
        let d = if block[3] == b'=' {
            0
        } else {
            value(block[3])?
        };
        if padding == 2 && b & 15 != 0 || padding == 1 && c & 3 != 0 {
            return Err("noncanonical export base64");
        }
        let bits = (a << 18) | (b << 12) | (c << 6) | d;
        out.push((bits >> 16) as u8);
        if padding < 2 {
            out.push((bits >> 8) as u8);
        }
        if padding == 0 {
            out.push(bits as u8);
        }
    }
    if out.len() > EXPORT_LIMIT || !out.starts_with(b"PK\x03\x04") {
        return Err("captured download is not a bounded ZIP");
    }
    Ok(out)
}

#[tauri::command]
fn m5_native_emit(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ScenarioRun>,
    row: serde_json::Value,
) -> Result<(), &'static str> {
    native::emit(window, state, row)
}
#[tauri::command]
async fn m5_native_ready(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ScenarioRun>,
) -> Result<PickerReceipt, &'static str> {
    native::ready(window, state).await
}
#[tauri::command]
async fn m5_native_check(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ScenarioRun>,
    op: String,
    writing_seen: bool,
    named_exists: bool,
) -> Result<(), &'static str> {
    native::check(window, state, op, writing_seen, named_exists).await
}

#[tauri::command]
fn m5_export_capture(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ScenarioRun>,
    base64: String,
) -> Result<(), &'static str> {
    if window.label() != "main" {
        return Err("wrong scenario window");
    }
    let bytes = decode_export(&base64)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(state.directory.join(format!("{}.zip", state.id)))
        .and_then(|mut file| file.write_all(&bytes))
        .map_err(|_| "export capture retention failed")
}

#[tauri::command]
async fn m5_picker_preflight(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ScenarioRun>,
) -> Result<bool, &'static str> {
    if window.label() != "main" || state.inputs.is_none() {
        return Err("owned picker inputs not staged");
    }
    let script = state.directory.join("picker-preflight.applescript");
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&script)
        .and_then(|mut f| f.write_all(include_bytes!("../../../scripts/m5/picker.applescript")))
        .map_err(|_| "picker preflight staging failed")?;
    let automatic = state.automatic_picker.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let ready = std::process::Command::new("/usr/bin/osascript")
            .arg(script)
            .arg("preflight")
            .output()
            .is_ok_and(|o| o.status.success());
        automatic.store(ready, Ordering::Relaxed);
        Ok(ready)
    })
    .await
    .map_err(|_| "picker preflight task failed")?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PickerReceipt {
    path: &'static str,
    request_id: u64,
}

fn manual_response(request_id: u64, bytes: &[u8]) -> Result<bool, &'static str> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields, rename_all = "camelCase")]
    struct Reply {
        request_id: u64,
        confirmed: bool,
    }
    let reply: Reply = serde_json::from_slice(bytes).map_err(|_| "invalid manual picker reply")?;
    if reply.request_id != request_id {
        return Err("manual picker reply identity differs");
    }
    Ok(reply.confirmed)
}

fn manual_picker(
    directory: PathBuf,
    asset: String,
    filename: &str,
) -> Result<PickerReceipt, &'static str> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let bytes =
        serde_json::to_vec(&serde_json::json!({"requestId":id,"asset":asset,"filename":filename}))
            .map_err(|_| "manual picker encoding failed")?;
    let pending = directory.join(format!("manual-request-{id}.pending"));
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&pending)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|_| "manual picker request retention failed")?;
    fs::rename(pending, directory.join(format!("manual-request-{id}.json")))
        .map_err(|_| "manual picker request publication failed")?;
    let response = directory.join(format!("manual-response-{id}.json"));
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(250) {
        if response.exists() {
            let metadata =
                fs::symlink_metadata(&response).map_err(|_| "manual picker reply missing")?;
            if !metadata.is_file() || metadata.len() > 1024 {
                return Err("manual picker reply refused");
            }
            let reply = fs::read(&response).map_err(|_| "manual picker reply read failed")?;
            if !manual_response(id, &reply)? {
                return Err("manual file selection cancelled");
            }
            return Ok(PickerReceipt {
                path: "manual",
                request_id: id,
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err("manual file selection not confirmed before operation bound")
}

#[tauri::command]
async fn m5_picker(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ScenarioRun>,
    asset: String,
) -> Result<PickerReceipt, &'static str> {
    if window.label() != "main" {
        return Err("wrong scenario window");
    }
    let filename = match asset.as_str() {
        "image-a" => "image-a.png",
        "image-b" => "image-b.png",
        "reference" => "reference.png",
        "reference-video" => "reference.mp4",
        "forbidden-font" => "forbidden.ttf",
        "invalid-package" => "invalid.zip",
        "coded-package" => "coded.zip",
        "native-destination" | "native-cancel" if state.id == "native-transfer" => {
            "native-destination"
        }
        _ => return Err("unknown compiled input asset"),
    };
    let inputs = state
        .inputs
        .as_ref()
        .ok_or("native picker inputs not staged")?;
    let file = inputs.join(filename);
    if fs::symlink_metadata(&file)
        .map_err(|_| "compiled picker input missing")?
        .file_type()
        .is_symlink()
        || !(if asset.starts_with("native-") {
            file.is_dir()
        } else {
            file.is_file()
        })
    {
        return Err("picker input refused");
    }
    let script = state.directory.join("picker.applescript");
    if !script.exists() {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&script)
            .and_then(|mut f| f.write_all(include_bytes!("../../../scripts/m5/picker.applescript")))
            .map_err(|_| "picker script staging failed")?;
    }
    let automatic = state.automatic_picker.load(Ordering::Relaxed);
    let directory = state.directory.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let output = if automatic {
            std::process::Command::new("/usr/bin/osascript")
                .arg(script)
                .arg(std::process::id().to_string())
                .arg(file)
                .args(if asset == "native-cancel" {
                    vec!["cancel"]
                } else if asset == "native-destination" {
                    vec!["folder"]
                } else {
                    vec![]
                })
                .output()
                .ok()
        } else {
            None
        };
        let receipt = if output.is_some_and(|o| o.status.success()) {
            PickerReceipt {
                path: "system-events",
                request_id: 0,
            }
        } else {
            manual_picker(directory, asset.clone(), filename)?
        };
        println!(
            "M5_PICKER_PATH {}",
            serde_json::json!({"asset":asset,"path":receipt.path,"requestId":receipt.request_id})
        );
        Ok(receipt)
    })
    .await
    .map_err(|_| "native picker task failed")?
}

pub(super) fn attach(
    builder: tauri::Builder<tauri::Wry>,
    run: Option<ScenarioRun>,
    ordinary: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static,
) -> tauri::Builder<tauri::Wry> {
    let Some(run) = run else {
        return builder.invoke_handler(ordinary);
    };
    let init = format!(
        "window.__NOPLAYOUT_M5_SCENARIO__ = {};",
        serde_json::to_string(&run.id).expect("compiled id")
    );
    let handler: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
        m5_scenario_finish,
        m5_export_capture,
        m5_picker,
        m5_picker_preflight,
        m5_native_ready,
        m5_native_emit,
        m5_native_check
    ];
    let operation_seconds = if run.id == "native-transfer" {
        1200
    } else {
        300
    };
    builder
        .manage(run)
        .append_invoke_initialization_script(init)
        .invoke_handler(move |invoke| {
            if [
                "m5_scenario_finish",
                "m5_export_capture",
                "m5_picker",
                "m5_picker_preflight",
                "m5_native_ready",
                "m5_native_emit",
                "m5_native_check",
            ]
            .contains(&invoke.message.command())
            {
                handler(invoke)
            } else {
                ordinary(invoke)
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(operation_seconds));
                handle.exit(2);
            });
            Ok(())
        })
}

use tauri::Manager;

#[cfg(test)]
mod scenario_tests {
    use super::*;
    #[test]
    fn native_export_retention_requires_real_owned_zip_and_never_overwrites() {
        let root = std::env::temp_dir().join(format!(
            "m5-retain-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let inputs = root.join("inputs");
        let output = root.join("result");
        fs::create_dir_all(inputs.join("native-destination")).unwrap();
        fs::create_dir(&output).unwrap();
        assert!(retain_native_export(&inputs, &output, "F1").is_err());
        fs::write(
            inputs.join("native-destination/M5-fixture.zip"),
            b"not a ZIP",
        )
        .unwrap();
        assert!(retain_native_export(&inputs, &output, "F1").is_err());
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        archive
            .start_file(
                "synthetic-test-vector.txt",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        archive
            .write_all(b"retention unit vector; NOT authoring acceptance")
            .unwrap();
        let bytes = archive.finish().unwrap().into_inner();
        fs::write(inputs.join("native-destination/M5-fixture.zip"), &bytes).unwrap();
        retain_native_export(&inputs, &output, "F1").unwrap();
        assert_eq!(fs::read(output.join("F1.zip")).unwrap(), bytes);
        assert!(retain_native_export(&inputs, &output, "F1").is_err());
        assert!(retain_native_export(&inputs, &output, "../escape").is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn native_rows_allow_only_bounded_sanitized_observations() {
        assert!(native_row_valid(
            &serde_json::json!({"kind":"sample","atMs":100,"apiRttMs":2,"paints":10,"takeSeq":3})
        ));
        assert!(!native_row_valid(
            &serde_json::json!({"kind":"sample","atMs":100,"token":"not-a-real-token"})
        ));
        assert!(!native_row_valid(
            &serde_json::json!({"kind":"eval","atMs":100})
        ));
        assert!(!native_row_valid(
            &serde_json::json!({"kind":"sample","atMs":100,"apiRttMs":-1,"paints":10,"takeSeq":3})
        ));
    }

    #[test]
    fn manual_reply_is_strict_and_bound_to_the_owned_request() {
        assert_eq!(
            manual_response(4, br#"{"requestId":4,"confirmed":true}"#),
            Ok(true)
        );
        assert_eq!(
            manual_response(4, br#"{"requestId":4,"confirmed":false}"#),
            Ok(false)
        );
        assert!(manual_response(4, br#"{"requestId":3,"confirmed":true}"#).is_err());
        assert!(manual_response(4, br#"{"requestId":4,"confirmed":true,"eval":"x"}"#).is_err());
    }
    #[test]
    fn export_decoder_checks_zip_shape_bounds_and_padding() {
        assert_eq!(decode_export("UEsDBA==").unwrap(), b"PK\x03\x04");
        for bad in ["", "UEsDBA=", "UEsDBB==", "UEsDBA==AAAA", "@@==", "AAAA"] {
            assert!(decode_export(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn scenario_root_refuses_live_and_unknown_directories() {
        let scratch = std::env::temp_dir();
        assert!(scenario_sandbox(&scratch, &scratch).is_err());
        assert!(scenario_sandbox(Path::new("/missing-m5-directory"), &scratch).is_err());
        assert!(!SCENARIOS.contains(&"eval"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_other_scenarios_and_false_success() {
        let mut report = Report {
            scenario: "bootstrap".into(),
            evidence: "real-tauri-shell-gestures".into(),
            passed: false,
            rows: vec![],
        };
        assert!(report.valid());
        report.passed = true;
        assert!(!report.valid());
        report.passed = false;
        report.scenario = "arbitrary-script".into();
        assert!(!report.valid());
    }
}
