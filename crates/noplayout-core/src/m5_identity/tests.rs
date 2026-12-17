use super::*;
use serde_json::{Value, json};
fn valid() -> Value {
    json!({"format":"m5-identity-registry/1","documents":[{"documentId":"real-doc","fixture":6,"segments":{"real-in":1,"real-out":2}}]})
}
fn accepts(value: Value) -> bool {
    Registry::parse(&serde_json::to_vec(&value).unwrap()).is_ok()
}
#[test]
fn golden_registry_and_empty_registry_parse() {
    let registry = Registry::parse(include_bytes!(
        "../../../../fixtures/designed/identity/registry.example.json"
    ))
    .unwrap();
    assert_eq!(registry.documents[1].fixture, 8);
    assert!(accepts(
        json!({"format":"m5-identity-registry/1","documents":[]})
    ));
}
#[test]
fn unknown_keys_are_refused_at_both_record_levels() {
    let mut value = valid();
    value["extra"] = json!(1);
    assert!(!accepts(value));
    let mut value = valid();
    value["documents"][0]["extra"] = json!(1);
    assert!(!accepts(value));
}
#[test]
fn format_is_exact_and_required() {
    let mut value = valid();
    value["format"] = json!("m5-identity-registry/2");
    assert!(!accepts(value));
    let mut value = valid();
    value.as_object_mut().unwrap().remove("format");
    assert!(!accepts(value));
}
#[test]
fn duplicate_document_ids_are_refused() {
    let mut value = valid();
    let duplicate = value["documents"][0].clone();
    value["documents"].as_array_mut().unwrap().push(duplicate);
    assert!(!accepts(value));
}
#[test]
fn duplicate_segment_bytes_within_one_document_are_refused() {
    let mut value = valid();
    value["documents"][0]["segments"]["real-out"] = json!(1);
    assert!(!accepts(value));
}
#[test]
fn fixture_byte_range_is_one_through_eight() {
    for invalid in [
        json!(0),
        json!(9),
        json!(256),
        json!(-1),
        json!(1.5),
        json!("1"),
    ] {
        let mut value = valid();
        value["documents"][0]["fixture"] = invalid;
        assert!(!accepts(value));
    }
    for fixture in 1..=8 {
        let mut value = valid();
        value["documents"][0]["fixture"] = json!(fixture);
        assert!(accepts(value));
    }
}
#[test]
fn segment_byte_range_is_one_through_255() {
    for invalid in [json!(0), json!(256), json!(-1), json!(1.5), json!("1")] {
        let mut value = valid();
        value["documents"][0]["segments"]["real-in"] = invalid;
        assert!(!accepts(value));
    }
    let mut value = valid();
    value["documents"][0]["segments"]["real-in"] = json!(255);
    assert!(accepts(value));
}
#[test]
fn segment_bytes_can_repeat_across_different_documents() {
    let mut value = valid();
    let mut other = value["documents"][0].clone();
    other["documentId"] = json!("another-doc");
    value["documents"].as_array_mut().unwrap().push(other);
    assert!(accepts(value));
}
