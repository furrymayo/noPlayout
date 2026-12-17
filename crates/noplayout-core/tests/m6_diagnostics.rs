//! PLAN §2.11 / M6-Mac task 4: content and day-boundary audit. These use the public bundle
//! builder; the HTTP and mounted UI checks cover delivery/clipboard separately.
use noplayout_core::{diagnostics::*, health::HealthState, settings::*};
use serde_json::json;

#[test]
fn versions_and_health_snapshot_survive_with_settings_and_status_redacted() {
    let mut h = HealthState::new().snapshot();
    h.renderer.cef_version = Some("cef-audit".into());
    h.renderer.chromium_version = Some("chromium-audit".into());
    h.ndi.runtime.version = Some("ndi-audit".into());
    h.renderer.detail = Some("detail token=SECRET_m6-query".into());
    let mut doc = Settings::default();
    doc.server.port = 9123;
    doc.server.access_token = Some("SECRET_m6-access".into());
    let mut status = SettingsStatus::default();
    status.rejected.push(Rejected {
        file: "settings.json".into(),
        reason: "Bearer SECRET_m6-bearer".into(),
        at: "2026-12-16T00:00:00Z".into(),
    });
    let s = SettingsSnapshot {
        document: doc,
        rev: 42,
        status,
    };
    let b = bundle(&h, Some(&s), &["SECRET_m6-access"], None);
    assert!(b.generated_at_utc_ms > 0);
    assert_eq!(b.versions.engine, env!("CARGO_PKG_VERSION"));
    assert_eq!(b.versions.os, std::env::consts::OS);
    assert_eq!(b.versions.arch, std::env::consts::ARCH);
    assert_eq!(b.versions.cef.as_deref(), Some("cef-audit"));
    assert_eq!(b.versions.chromium.as_deref(), Some("chromium-audit"));
    assert_eq!(b.versions.ndi_runtime.as_deref(), Some("ndi-audit"));
    assert_eq!(b.settings["server"]["port"], 9123);
    assert_eq!(b.settings["server"]["accessToken"], json!({"set": true}));
    let mut expected_health = serde_json::to_value(&h).unwrap();
    redact_value(&mut expected_health, &["SECRET_m6-access"], None);
    assert_eq!(b.health, expected_health);
    assert_eq!(b.health["renderer"]["detail"], "detail token=[redacted]");
    assert_eq!(
        b.settings_status["rejected"][0]["reason"],
        "Bearer [redacted]"
    );
    let text = serde_json::to_string(&b).unwrap();
    for secret in ["SECRET_m6-access", "SECRET_m6-query", "SECRET_m6-bearer"] {
        assert!(!text.contains(secret));
    }
}

#[test]
fn rosstalk_health_logs_each_new_failure_once_not_counter_updates() {
    let h = HealthState::new();
    let mut ross = noplayout_core::health::RossTalkHealth {
        enabled: false,
        port: 7788,
        state: "failed".into(),
        reason: Some("Port 7788 is in use by another program.".into()),
        tcp_clients: 0,
        last_command_at: None,
        unknown_count: 0,
    };
    h.publish_rosstalk(ross.clone());
    for i in 1..4 {
        ross.unknown_count = i;
        h.publish_rosstalk(ross.clone());
    }
    assert_eq!(h.snapshot().events.len(), 1);
    assert_eq!(
        h.snapshot().events[0].text,
        ross.reason.as_ref().unwrap().as_str()
    );
    ross.state = "listening".into();
    ross.reason = None;
    h.publish_rosstalk(ross.clone());
    assert_eq!(h.snapshot().events.len(), 1);
    ross.state = "failed".into();
    ross.port = 7789;
    ross.reason = Some("Port 7789 is in use by another program.".into());
    h.publish_rosstalk(ross);
    assert_eq!(h.snapshot().events.len(), 2);
    assert_eq!(
        h.snapshot().events[1].tone,
        noplayout_core::health::EventTone::Error
    );
}

#[test]
fn newest_daily_log_tops_up_to_five_hundred_across_midnight_ignoring_other_files() {
    let dir = std::env::temp_dir().join(format!("np-m6-midnight-{}", noplayout_core::new_token()));
    std::fs::create_dir_all(&dir).unwrap();
    let previous: String = (0..600).map(|i| format!("yesterday {i}\n")).collect();
    std::fs::write(dir.join("engine.2026-12-16.log"), previous).unwrap();
    std::fs::write(
        dir.join("engine.2026-12-17.log"),
        "today 0\ntoday 1\ntoday 2\n",
    )
    .unwrap();
    std::fs::write(dir.join("engine.2026-12-18.txt"), "not a log\n").unwrap();
    std::fs::write(dir.join("renderer.2026-12-18.log"), "not engine\n").unwrap();
    let b = bundle(&HealthState::new().snapshot(), None, &[], Some(&dir));
    assert_eq!(b.log.len(), 500);
    assert_eq!(b.log[0], "yesterday 103");
    assert_eq!(&b.log[497..], ["today 0", "today 1", "today 2"]);
    assert_eq!(tail_log(&dir, 0), Vec::<String>::new());
    std::fs::write(dir.join("engine.2026-12-17.log"), "").unwrap();
    assert_eq!(tail_log(&dir, 1), ["yesterday 599"]);
    std::fs::remove_dir_all(dir).unwrap();
}
