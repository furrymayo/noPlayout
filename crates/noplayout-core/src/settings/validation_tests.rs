use super::*;
use serde_json::{Value, json};
fn invalid(path: &str, value: Value) -> Vec<FieldError> {
    let mut doc = serde_json::to_value(Settings::default()).unwrap();
    *doc.pointer_mut(path).unwrap() = value;
    parse_document(doc).expect_err(path)
}
#[test]
fn channel_count_ids_names_formats_and_layers_are_validated() {
    for value in [json!([]), json!([null, null, null, null, null])] {
        assert!(!invalid("/channels", value).is_empty());
    }
    assert_eq!(
        invalid("/channels/0/id", json!("5"))[0].path,
        "/channels/0/id"
    );
    assert_eq!(
        invalid("/channels/0/name", json!("  "))[0].path,
        "/channels/0/name"
    );
    assert!(!invalid("/channels/0/format/rateDen", json!(0)).is_empty());
    for n in [0, 999] {
        assert!(!invalid("/channels/0/layers", json!(n)).is_empty());
    }
    let mut doc = Settings::default();
    let mut second = doc.channels[0].clone();
    second.name = " main ".into();
    doc.channels.push(second);
    let errs = validate(&doc);
    assert!(errs.iter().any(|e| e.path == "/channels/1/id"));
    assert!(errs.iter().any(|e| e.message == "Names must be unique"));
    doc.channels[1].id = "2".into();
    doc.channels[1].name = "Other".into();
    for (_, format) in crate::channelspec::FORMATS {
        doc.channels[0].format = format.into();
        assert!(validate(&doc).is_empty());
    }
}
#[test]
fn effective_ndi_names_include_suffixes_and_follow_renames_until_edited() {
    let mut doc = Settings::default();
    doc.channels[0].ndi.mode = NdiMode::Separate;
    let mut c = doc.channels[0].clone();
    c.id = "2".into();
    c.name = "Other".into();
    c.ndi.mode = NdiMode::FillAlpha;
    c.ndi.source_name = Some("NOPLAYOUT Main FILL".into());
    doc.channels.push(c);
    assert!(
        validate(&doc)
            .iter()
            .any(|e| e.message == "Another channel already uses this name.")
    );
    doc.channels[1].ndi.enabled = false;
    assert!(validate(&doc).is_empty());
    doc.channels[0].name = "Renamed".into();
    let spec = &to_channel_specs(&doc)[0];
    assert_eq!(spec.output.ndi.as_ref().unwrap().name, "NOPLAYOUT Renamed");
    assert_eq!(
        spec.output.ndi.as_ref().unwrap().fill_type,
        noplayout_proto::FillType::Shaped
    );
    assert!(!invalid("/channels/0/ndi/sourceName", json!("  ")).is_empty());
    assert!(!invalid("/channels/0/web/enabled", json!(true)).is_empty());
}
#[test]
fn ports_token_and_ui_diagnostics_rules_are_edge_validation() {
    for path in ["/server/port", "/rosstalk/port"] {
        for n in [0, 1023, 65536] {
            assert!(!invalid(path, json!(n)).is_empty());
        }
    }
    let mut doc = Settings::default();
    doc.rosstalk.enabled = true;
    doc.rosstalk.port = doc.server.port;
    assert!(validate(&doc).iter().any(|e| e.path == "/server/port"));
    for token in ["short", "contains space notallowed", &"a".repeat(129)] {
        assert!(!invalid("/server/accessToken", json!(token)).is_empty());
    }
    doc = Settings::default();
    doc.server.access_token = Some("ABC_abc-123456789".into());
    assert!(validate(&doc).is_empty());
    assert!(!invalid("/ui/uiScale", json!(0)).is_empty());
    assert!(!invalid("/diagnostics/logLevel", json!("verbose")).is_empty());
}
#[test]
fn unknown_fields_have_json_pointer_errors_but_opaque_sources_survive() {
    let mut doc = serde_json::to_value(Settings::default()).unwrap();
    doc["channels"][0]["ndi"]["typo"] = json!(true);
    let err = parse_document(doc).unwrap_err();
    assert_eq!(err[0].path, "/channels/0/ndi/typo");
    assert_eq!(
        invalid("/server/scope", json!("internet"))[0].path,
        "/server/scope"
    );
    assert_eq!(
        invalid("/server/port", json!(65536))[0].path,
        "/server/port"
    );
    assert_eq!(
        invalid("/channels/0/ndi/mode", json!("key"))[0].path,
        "/channels/0/ndi/mode"
    );
    assert_eq!(
        invalid("/channels/0/ndi/fillType", json!("wrong"))[0].path,
        "/channels/0/ndi/fillType"
    );
    assert_eq!(
        invalid("/hotkeys/bindings/take", json!([1]))[0].path,
        "/hotkeys/bindings/take/0"
    );
    assert!(!invalid("/schemaVersion", json!(2)).is_empty());
}
#[test]
fn hotkey_conflicts_reserved_entry_keys_canonical_codes_and_fixed_alternates() {
    let mut doc = Settings::default();
    doc.hotkeys
        .bindings
        .insert("take".into(), vec!["ArrowRight".into()]);
    assert!(
        validate(&doc)
            .iter()
            .any(|e| e.message == "→ is already NEXT STEP")
    );
    for key in [
        "Digit0",
        "Numpad9",
        "Enter",
        "NumpadEnter",
        "Backspace",
        "Shift+Ctrl+KeyA",
        "KeyAA",
        "F25",
        "Ctrl+Space",
        "Ctrl+Shift+Space",
    ] {
        assert!(
            !invalid("/hotkeys/bindings/take", json!([key])).is_empty(),
            "{key}"
        );
    }
    for key in ["Ctrl+Enter", "Alt+KeyA", "Meta+F12", "NumpadAdd"] {
        doc = Settings::default();
        doc.hotkeys
            .bindings
            .insert("sendPending".into(), vec![key.into()]);
        assert!(validate(&doc).is_empty(), "{key}");
    }
    doc.hotkeys.bindings.insert("unknown".into(), vec![]);
    assert!(!validate(&doc).is_empty());
}
