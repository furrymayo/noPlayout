//! "Copy diagnostics" (PLAN §2.11; UI.md §4 Diagnostics, §6): versions, the settings document
//! with its secrets removed, the last log lines with tokens redacted, the health snapshot. One
//! redaction function ([`redact_text`] / [`redact_value`]) serves the bundle and every other
//! place engine text reaches the operator's clipboard (settings-rejected "Details", R1-11).

use serde::Serialize;
use serde_json::{Map, Value};
use std::path::Path;

/// Log lines the bundle carries (PLAN §2.11 "last 500 log lines").
pub const LOG_LINES: usize = 500;

/// What `[redacted]` replaces.
pub const REDACTED: &str = "[redacted]";

/// JSON keys whose values are secrets wherever they appear (case-insensitive, substring).
const SECRET_KEY_PARTS: &[&str] = &[
    "token",
    "password",
    "passwd",
    "secret",
    "credential",
    "apikey",
    "api_key",
    "authorization",
];

/// Remove secrets from free text: `token=…` query values, `Bearer …` and
/// `x-noplayout-token: …` credentials, every explicitly known secret, and absolute home paths
/// reduced to `~`.
pub fn redact_text(text: &str, secrets: &[&str], home: Option<&Path>) -> String {
    let mut out = text.to_owned();
    for s in secrets {
        if !s.is_empty() {
            out = out.replace(s, REDACTED);
        }
    }
    if let Some(home) = home.and_then(|h| h.to_str()).filter(|h| h.len() > 1) {
        out = out.replace(home, "~");
    }
    out = redact_pattern(&out, "token=", |c| {
        !matches!(c, '&' | ' ' | '"' | '\'' | '\n' | '\r' | '>' | '<')
    });
    out = redact_pattern(&out, "Bearer ", |c| {
        !c.is_whitespace() && !matches!(c, '"' | '\'')
    });
    out = redact_pattern(&out, "Basic ", |c| {
        !c.is_whitespace() && !matches!(c, '"' | '\'')
    });
    out = redact_header(&out, crate::TOKEN_HEADER);
    out
}

/// Replace the run of `keep` characters after every `marker` with `[redacted]`.
fn redact_pattern(text: &str, marker: &str, keep: impl Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = find_ci(rest, marker) {
        let (head, tail) = rest.split_at(i);
        out.push_str(head);
        out.push_str(&tail[..marker.len()]);
        let after = &tail[marker.len()..];
        let n = after
            .chars()
            .take_while(|c| keep(*c))
            .map(char::len_utf8)
            .sum();
        if n > 0 {
            out.push_str(REDACTED);
        }
        rest = &after[n..];
    }
    out.push_str(rest);
    out
}

/// `<name>: <value>` in log text (headers), case-insensitive name.
fn redact_header(text: &str, name: &str) -> String {
    let marker = format!("{name}: ");
    redact_pattern(text, &marker, |c| {
        !c.is_whitespace() && !matches!(c, '"' | '\'' | ',')
    })
}

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    let lower = haystack.to_ascii_lowercase();
    lower.find(&needle.to_ascii_lowercase())
}

/// Remove secrets from a JSON document: values under secret-looking keys become `[redacted]`
/// (an `accessToken: null` stays `null` so "set or not" survives), and every string value goes
/// through [`redact_text`].
pub fn redact_value(value: &mut Value, secrets: &[&str], home: Option<&Path>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if is_secret_key(k) {
                    if !v.is_null() {
                        *v = Value::String(REDACTED.into());
                    }
                } else {
                    redact_value(v, secrets, home);
                }
            }
        }
        Value::Array(items) => {
            for v in items {
                redact_value(v, secrets, home);
            }
        }
        Value::String(s) => *s = redact_text(s, secrets, home),
        _ => {}
    }
}

fn is_secret_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    SECRET_KEY_PARTS.iter().any(|p| k.contains(p))
}

/// The settings document as the bundle and a LAN peer may see it: token fields removed
/// (R1-8, R1-11). `set` tells whether an access token exists without showing it.
pub fn settings_for_export(document: &crate::settings::Settings) -> Value {
    let mut v = serde_json::to_value(document).unwrap_or(Value::Null);
    let set = document.server.access_token.is_some();
    redact_value(&mut v, &[], None);
    if let Some(server) = v.get_mut("server").and_then(Value::as_object_mut) {
        server.insert("accessToken".into(), serde_json::json!({ "set": set }));
    }
    v
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Versions {
    pub engine: String,
    pub os: String,
    pub arch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cef: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chromium: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ndi_runtime: Option<String>,
}

/// The "Copy diagnostics" bundle (`GET /api/v1/diagnostics`).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Bundle {
    pub generated_at_utc_ms: u64,
    pub versions: Versions,
    /// The settings document with token fields removed; `null` before settings loaded.
    #[schema(value_type = Object)]
    pub settings: Value,
    /// Recovery status of the settings store (rejected files, warnings), redacted.
    #[schema(value_type = Object)]
    pub settings_status: Value,
    /// `GET /api/v1/health` as of now.
    #[schema(value_type = Object)]
    pub health: Value,
    /// The newest log lines, oldest first, redacted.
    pub log: Vec<String>,
}

/// The home directory used for diagnostic text redaction on Unix and Windows.
pub(crate) fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
}

/// Assemble the bundle. `secrets` are the exact values that must never appear (the access
/// token, the launch token); `log_dir` holds the daily rolling files.
pub fn bundle(
    health: &crate::health::Health,
    settings: Option<&crate::settings::SettingsSnapshot>,
    secrets: &[&str],
    log_dir: Option<&Path>,
) -> Bundle {
    let home = home_dir();
    let home = home.as_deref();
    let renderer = health
        .channels
        .iter()
        .filter_map(|c| c.renderer.as_ref())
        .chain(std::iter::once(&health.renderer))
        .find(|r| r.cef_version.is_some());
    let versions = Versions {
        engine: env!("CARGO_PKG_VERSION").into(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        cef: renderer.and_then(|r| r.cef_version.clone()),
        chromium: renderer.and_then(|r| r.chromium_version.clone()),
        ndi_runtime: health.ndi.runtime.version.clone(),
    };
    let mut health_value = serde_json::to_value(health).unwrap_or(Value::Null);
    redact_value(&mut health_value, secrets, home);
    let (settings_value, mut status) = match settings {
        Some(s) => (
            settings_for_export(&s.document),
            serde_json::to_value(&s.status).unwrap_or(Value::Null),
        ),
        None => (Value::Null, Value::Null),
    };
    redact_value(&mut status, secrets, home);
    let log = log_dir
        .map(|d| tail_log(d, LOG_LINES))
        .unwrap_or_default()
        .into_iter()
        .map(|l| redact_text(&l, secrets, home))
        .collect();
    Bundle {
        generated_at_utc_ms: crate::outputs::utc_ms(),
        versions,
        settings: settings_value,
        settings_status: status,
        health: health_value,
        log,
    }
}

/// The last `n` lines of the newest log file in `dir` (daily rolling `engine.<date>.log`).
pub fn tail_log(dir: &Path, n: usize) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("engine.") && n.ends_with(".log"))
        })
        .collect();
    // Daily names sort by date; the newest is last.
    files.sort();
    let mut lines: Vec<String> = vec![];
    for path in files.iter().rev() {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let mut chunk: Vec<String> = text.lines().map(str::to_owned).collect();
        chunk.extend(lines);
        lines = chunk;
        if lines.len() >= n {
            break;
        }
    }
    let skip = lines.len().saturating_sub(n);
    lines.split_off(skip)
}

/// Settings status (rejected files, reasons, degraded steps) as shown to the operator and
/// copied by "Details": redacted (R1-11).
pub fn settings_status_for_export(status: &crate::settings::SettingsStatus) -> Value {
    let mut v = serde_json::to_value(status).unwrap_or(Value::Null);
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from);
    redact_value(&mut v, &[], home.as_deref());
    v
}

/// `Map` helper for tests and callers building JSON by hand.
pub fn object(pairs: &[(&str, Value)]) -> Value {
    Value::Object(
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect::<Map<_, _>>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// ADR 0125 §7: the one redaction table.
    #[test]
    fn redaction_table() {
        let home = Path::new("/Users/someone");
        let secrets = ["user_token_000", "launch_token_111"];
        let rows: &[(&str, &str)] = &[
            // query tokens, any case, stop at the next delimiter
            (
                "GET /ws/monitor/1/program?token=abc123&x=1",
                "GET /ws/monitor/1/program?token=[redacted]&x=1",
            ),
            ("url ?Token=ZZZ end", "url ?Token=[redacted] end"),
            ("token= (empty)", "token= (empty)"),
            // headers and bearer credentials in logged text
            (
                "authorization: Bearer abc.def",
                "authorization: Bearer [redacted]",
            ),
            (
                "Authorization: Basic dXNlcjpwdw==",
                "Authorization: Basic [redacted]",
            ),
            (
                "x-noplayout-token: launch_token_111",
                "x-noplayout-token: [redacted]",
            ),
            (
                "X-NoPlayout-Token: zzz, next",
                "X-NoPlayout-Token: [redacted], next",
            ),
            // the exact secrets wherever they appear
            (
                "accepted user_token_000 from 192.0.2.1",
                "accepted [redacted] from 192.0.2.1",
            ),
            // home paths reduced to ~
            (
                "opened /Users/someone/Library/Application Support/noPlayout/settings.json",
                "opened ~/Library/Application Support/noPlayout/settings.json",
            ),
            // plain text untouched
            ("Main renderer restarted", "Main renderer restarted"),
        ];
        for (input, want) in rows {
            assert_eq!(redact_text(input, &secrets, Some(home)), *want, "{input}");
        }
        // JSON: secret-looking keys are blanked (null stays null), strings are redacted.
        let mut v = json!({
            "server": {"port": 8686, "accessToken": "user_token_000"},
            "none": {"accessToken": null},
            "ndi": {"sources": [{"name": "Board", "password": "pw", "apiKey": "k"}]},
            "sourceConnections": {"score": {"host": "h", "Secret-Thing": "s"}},
            "log": ["GET /x?token=q", "/Users/someone/x"],
            "n": 5
        });
        redact_value(&mut v, &secrets, Some(home));
        assert_eq!(v["server"]["accessToken"], REDACTED);
        assert_eq!(v["server"]["port"], 8686);
        assert!(v["none"]["accessToken"].is_null());
        assert_eq!(v["ndi"]["sources"][0]["password"], REDACTED);
        assert_eq!(v["ndi"]["sources"][0]["apiKey"], REDACTED);
        assert_eq!(v["ndi"]["sources"][0]["name"], "Board");
        assert_eq!(v["sourceConnections"]["score"]["Secret-Thing"], REDACTED);
        assert_eq!(v["log"][0], "GET /x?token=[redacted]");
        assert_eq!(v["log"][1], "~/x");
        assert_eq!(v["n"], 5);
    }

    /// R1-8 / R1-11: the exported settings never carry the token, only whether one is set.
    #[test]
    fn exported_settings_carry_set_flag_not_the_token() {
        let mut doc = crate::settings::Settings::default();
        assert_eq!(
            settings_for_export(&doc)["server"]["accessToken"],
            json!({"set": false})
        );
        doc.server.access_token = Some("user_token_000000".into());
        let v = settings_for_export(&doc);
        assert_eq!(v["server"]["accessToken"], json!({"set": true}));
        assert!(
            !serde_json::to_string(&v)
                .unwrap()
                .contains("user_token_000000")
        );
    }

    /// The fake log secret planted after `token=`. It must never occur by chance in the
    /// bundle, so it is not hex, decimal, UUID or base64 shaped: the bundle carries a random
    /// 32-hex `health.engine.epoch`, and the old `abc{i}` marker matched it about once in
    /// 2,260 runs.
    const LOG_SECRET: &str = "SECRET_zq-redact-me-";

    #[test]
    fn bundle_has_versions_redacted_settings_and_the_log_tail() {
        let dir = std::env::temp_dir().join(format!("np-diag-{}", crate::new_token()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("engine.2026-12-05.log"), "old1\nold2\n").unwrap();
        let newest: String = (0..600)
            .map(|i| format!("line {i} token={LOG_SECRET}{i}\n"))
            .collect();
        std::fs::write(dir.join("engine.2026-12-06.log"), newest).unwrap();
        std::fs::write(dir.join("other.txt"), "not a log\n").unwrap();
        let health = crate::health::HealthState::new().snapshot();
        let mut doc = crate::settings::Settings::default();
        doc.server.access_token = Some("user_token_000000".into());
        let snapshot = crate::settings::SettingsSnapshot {
            document: doc,
            rev: 7,
            status: crate::settings::SettingsStatus::default(),
        };
        let b = bundle(
            &health,
            Some(&snapshot),
            &["user_token_000000", "launch_token_111"],
            Some(&dir),
        );
        assert_eq!(b.versions.engine, env!("CARGO_PKG_VERSION"));
        // No planted secret anywhere in the bundle (settings, health, status, log).
        let text = serde_json::to_string(&b).unwrap();
        assert!(
            !text.contains("user_token_000000"),
            "the access token leaked: {text}"
        );
        assert!(
            !text.contains(LOG_SECRET),
            "a planted log token leaked: {text}"
        );
        assert_eq!(b.settings["server"]["accessToken"], json!({"set": true}));
        assert_eq!(b.log.len(), LOG_LINES);
        // Every kept line (100..=599) has its token redacted.
        for (k, line) in b.log.iter().enumerate() {
            assert_eq!(*line, format!("line {} token=[redacted]", k + 100));
        }
        // A short newest file is topped up from the previous day's file.
        std::fs::write(dir.join("engine.2026-12-06.log"), "new1\n").unwrap();
        assert_eq!(tail_log(&dir, 2), vec!["old2", "new1"]);
        assert_eq!(tail_log(&dir, 10), vec!["old1", "old2", "new1"]);
        assert!(tail_log(Path::new("/nonexistent-np"), 5).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
