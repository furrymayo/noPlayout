//! One compiled bootstrap scenario in the actual embedded UI. No engine or live-profile access.
//! This is a driver spike, NOT F1–F7 authoring evidence (ADR 0166).
use serde::{Deserialize, Serialize};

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

use tauri::Manager;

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
