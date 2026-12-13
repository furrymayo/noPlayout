//! Package R recovery fixtures (PLAN §2.13.6, ADR 0149 §8, ADR 0153): the checkpoint-probe
//! document must stay a valid Designed document for the engine, because the probe is a
//! test-only wrapper over the real runtime, never a fork or a hand-written graphic.
use noplayout_core::designed::{Element, parse_document};

const PROBE: &[u8] = include_bytes!("../../../fixtures/designed/checkpoint-probe/document.json");

#[test]
fn checkpoint_probe_document_is_a_valid_designed_document_with_three_bound_counters() {
    let document = parse_document(PROBE).expect("checkpoint-probe document validates");
    assert_eq!(document.id, "noplayout-checkpoint-probe");
    // One Number field per latch key, each driving one rectangle's width: a number -> number
    // binding both validators accept, visible as a bar whose width is the effect count.
    let fields: Vec<&str> = document.fields.iter().map(|f| f.id()).collect();
    assert_eq!(fields, ["a", "b", "c"]);
    for key in ["a", "b", "c"] {
        let bound = document.elements.iter().any(|e| match e {
            Element::Rectangle(r) => r.bindings.values().any(|b| b.field_id == key),
            _ => false,
        });
        assert!(bound, "field {key} drives a rectangle");
    }
    // No fonts, assets or custom actions: the probe's `probe_bump` and reject-restore hooks live
    // in the wrapper, so a normal export of this document carries no test hook.
    assert!(document.fonts.is_empty());
    assert!(document.assets.is_empty());
    assert!(document.actions.is_empty());
}
