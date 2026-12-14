//! A0 contract tests, not renderer/export/API implementation tests.
use noplayout_core::designed::{Document, SCHEMA, api, parse_document};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const FIXTURE: &[u8] = include_bytes!("../../../fixtures/designed/contract-example/document.json");
fn fixture() -> Value {
    serde_json::from_slice(FIXTURE).unwrap()
}
// JSON has one mathematical number type: serde_json distinguishes 25 from 25.0 internally.
// Compare exact IEEE-754 values (NO epsilon/tolerance) while preserving every key/array/string.
fn json_numbers(value: Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(values) => Value::Array(values.into_iter().map(json_numbers).collect()),
        Value::Object(values) => Value::Object(
            values
                .into_iter()
                .map(|(k, v)| (k, json_numbers(v)))
                .collect(),
        ),
        value => value,
    }
}
fn rejects(edit: impl FnOnce(&mut Value)) {
    let mut value = fixture();
    edit(&mut value);
    assert!(
        parse_document(&serde_json::to_vec(&value).unwrap()).is_err(),
        "accepted invalid contract candidate"
    );
}

#[test]
fn complete_fixture_schema_and_lossless_serde_roundtrip() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert!(validator.is_valid(&fixture()));
    let document = parse_document(FIXTURE).unwrap();
    document.validate().unwrap();
    assert_eq!(document.step_count(), 2);
    assert_eq!(
        json_numbers(serde_json::to_value(&document).unwrap()),
        json_numbers(fixture())
    );
    assert_eq!(
        parse_document(&serde_json::to_vec(&document).unwrap()).unwrap(),
        document
    );
    let roundtrip: Document = serde_json::from_value(fixture()).unwrap();
    roundtrip.validate().unwrap();
}

#[test]
fn version_is_checked_before_unknown_fields_or_deserialization() {
    for version in [0, 2, 100] {
        let bytes =
            serde_json::to_vec(&json!({"formatVersion": version, "newerFeature": true})).unwrap();
        let error = parse_document(&bytes).unwrap_err();
        assert_eq!(error.code, "unsupportedVersion");
    }
    rejects(|v| {
        v["surprise"] = json!(true);
    });
    rejects(|v| {
        v["elements"][0]["properties"]["surprise"] = json!(true);
    });
    rejects(|v| {
        v.as_object_mut().unwrap().remove("formatVersion");
    });
}

#[test]
fn parents_and_ids_are_referential_not_just_strings() {
    rejects(|v| v["elements"][1]["parentId"] = json!("missing"));
    rejects(|v| v["elements"][0]["parentId"] = json!("title"));
    rejects(|v| v["elements"][0]["parentId"] = json!("root"));
    rejects(|v| {
        let mut group = v["elements"][0].clone();
        group["id"] = json!("other");
        group["parentId"] = json!("root");
        v["elements"][0]["parentId"] = json!("other");
        v["elements"].as_array_mut().unwrap().push(group);
    });
    rejects(|v| v["elements"][1]["id"] = json!("root"));
    rejects(|v| v["fields"][1]["id"] = json!("headline"));
    rejects(|v| v["actions"][0]["id"] = json!("v_noplayout_checkpoint"));
}

#[test]
fn tracks_enforce_time_value_and_easing_domains() {
    rejects(|v| v["segments"][0]["tracks"][0]["keyframes"][1]["timeMs"] = json!(501));
    rejects(|v| v["segments"][0]["tracks"][0]["keyframes"][1]["timeMs"] = json!(0));
    rejects(|v| v["segments"][0]["tracks"][0]["keyframes"][0]["timeMs"] = json!(-1));
    rejects(|v| v["segments"][0]["tracks"][0]["property"] = json!("assetHash"));
    rejects(|v| v["segments"][0]["tracks"][0]["keyframes"][0]["value"] = json!("not a number"));
    rejects(|v| {
        v["segments"][1]["tracks"][0]["keyframes"][0]["easing"] =
            json!({"kind":"cubic-bezier","controlPoints":[1.1,0,0.5,1]})
    });
    rejects(|v| v["segments"][1]["tracks"][1]["keyframes"][0]["easing"] = json!({"kind":"linear"}));
    rejects(|v| v["segments"][2]["kind"] = json!("step"));
    rejects(|v| v["updateTransitions"][0]["segmentId"] = json!("missing"));
    let mut doc = parse_document(FIXTURE).unwrap();
    doc.raster.frame_rate.numerator = 0;
    assert!(doc.validate().is_err());
    doc.raster.frame_rate.numerator = 60000;
    if let noplayout_core::designed::Element::Group(group) = &mut doc.elements[0] {
        group.transform.x = f64::INFINITY;
    }
    assert!(doc.validate().is_err());
}

#[test]
fn binding_selectors_and_typed_defaults_are_checked() {
    rejects(|v| v["elements"][2]["bindings"]["x"] = json!({"fieldId":"names"}));
    rejects(|v| v["elements"][2]["bindings"]["x"] = json!({"fieldId":"names","index":0}));
    rejects(|v| v["elements"][2]["bindings"]["text"] = json!({"fieldId":"names"}));
    rejects(|v| v["elements"][2]["bindings"]["text"] = json!({"fieldId":"names","index":9}));
    rejects(|v| {
        v["elements"][2]["bindings"]["text"] =
            json!({"fieldId":"names","index":0,"itemProperty":"name"})
    });
    rejects(|v| v["elements"][2]["bindings"]["text"] = json!({"fieldId":"headline","index":0}));
    rejects(|v| v["elements"][2]["bindings"]["text"] = json!({"fieldId":"missing"}));
    rejects(|v| v["fields"][1]["default"] = json!("ten"));
    rejects(|v| v["fields"][1]["min"] = json!(70000));
    rejects(|v| v["fields"][5]["default"] = json!("not-a-choice"));
    rejects(|v| v["fields"][6]["default"] = json!([42]));
    rejects(|v| v["actions"][1]["value"] = json!(false));
    rejects(|v| v["elements"][4]["properties"]["valueField"] = json!("headline"));
}

/// D1 (2026-12-13): `valueUnit` is additive and optional; absent reads as milliseconds.
#[test]
fn clock_value_unit_is_optional_strict_and_needs_a_value_field() {
    fn clock(v: &mut Value) -> &mut Value {
        &mut v["elements"][4]["properties"]
    }
    let document = parse_document(FIXTURE).unwrap();
    let noplayout_core::designed::Element::Clock(e) = &document.elements[4] else {
        panic!("fixture element 4 is the clock");
    };
    assert_eq!(e.properties.value_unit, None, "absent means milliseconds");
    for unit in ["ms", "s"] {
        let mut v = fixture();
        clock(&mut v)["valueUnit"] = json!(unit);
        let bytes = serde_json::to_vec(&v).unwrap();
        let d = parse_document(&bytes).unwrap();
        let noplayout_core::designed::Element::Clock(e) = &d.elements[4] else {
            panic!()
        };
        assert_eq!(
            serde_json::to_value(e.properties.value_unit).unwrap(),
            json!(unit)
        );
        // Lossless: the unit is written back exactly, never defaulted into the document.
        assert_eq!(
            serde_json::to_value(&d).unwrap()["elements"][4]["properties"]["valueUnit"],
            json!(unit)
        );
    }
    rejects(|v| clock(v)["valueUnit"] = json!("seconds"));
    rejects(|v| clock(v)["valueUnit"] = json!("S"));
    rejects(|v| clock(v)["valueUnit"] = json!(1000));
    rejects(|v| {
        clock(v)["valueUnit"] = json!("s");
        clock(v).as_object_mut().unwrap().remove("valueField");
    });
    // Internal clocks may not name a unit either: there is no value field to read.
    rejects(|v| {
        let p = clock(v);
        p["valueUnit"] = json!("s");
        p["source"] = json!("internal");
        p.as_object_mut().unwrap().remove("valueField");
    });
}

#[test]
fn content_hash_portability_and_editor_only_contract() {
    rejects(|v| v["elements"][3]["properties"]["assetHash"] = json!("abc"));
    rejects(|v| v["elements"][2]["properties"]["style"]["font"]["hash"] = json!("A".repeat(64)));
    rejects(|v| v["assets"]["a".repeat(64)]["extension"] = json!("../png"));
    rejects(|v| v["fonts"][0]["hash"] = json!("c".repeat(64)));
    rejects(|v| v["editor"]["elements"]["missing"] = json!({"hidden":true,"locked":false}));
    let doc = parse_document(FIXTURE).unwrap();
    let runtime = doc.for_runtime();
    assert!(runtime.editor.is_none());
    assert_eq!(
        runtime.elements, doc.elements,
        "eye hiding must not affect runtime visibility"
    );
    let exported = serde_json::to_value(&runtime).unwrap();
    assert!(exported.get("editor").is_none());
    assert!(
        !exported.to_string().contains(&"d".repeat(64)),
        "reference never enters runtime document"
    );
    runtime.validate().unwrap();
}

#[test]
fn seven_field_gdd_mapping_uses_actual_vendored_names() {
    let doc = parse_document(FIXTURE).unwrap();
    let schema = doc.gdd_schema();
    let p = &schema["properties"];
    assert_eq!(p["headline"]["gddType"], "single-line");
    assert_eq!(p["elapsed"]["type"], "number");
    assert!(p["elapsed"].get("gddType").is_none());
    assert_eq!(p["enabled"]["type"], "boolean");
    assert!(p["enabled"].get("gddType").is_none());
    assert_eq!(p["accent"]["gddType"], "color-rrggbb");
    assert_eq!(p["accent"]["pattern"], "^#[0-9a-f]{6}$");
    assert_eq!(p["picture"]["gddType"], "file-path/image-path");
    assert_eq!(
        p["picture"]["default"],
        format!(
            "assets/{}.png",
            fixture()["fields"][4]["default"].as_str().unwrap()
        )
    );
    assert_eq!(p["alignment"]["gddType"], "select");
    assert_eq!(p["alignment"]["gddOptions"]["labels"]["left"], "Left");
    assert_eq!(p["names"]["type"], "array");
    assert!(p["names"].get("gddType").is_none());
    assert_eq!(p["names"]["items"]["gddType"], "single-line");
    assert_eq!(p["names"]["default"], json!(["Home", "Away"]));
    let data = json!({"headline":"Home","elapsed":65000,"enabled":true,"accent":"#123abc","picture":format!("assets/{}.png", fixture()["fields"][4]["default"].as_str().unwrap()),"alignment":"left","names":["Home","Away"]});
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert!(validator.is_valid(&data));
}

#[test]
fn api_wire_shapes_routes_and_existing_problem_convention() {
    let routes = serde_json::to_value(api::ROUTES).unwrap();
    let mut seen = BTreeSet::new();
    for route in routes.as_array().unwrap() {
        let path = route["path"].as_str().unwrap();
        assert!(path.starts_with("/api/v1/editor/"));
        assert!(seen.insert((route["method"].to_string(), path)));
    }
    assert!(
        api::ROUTES
            .iter()
            .any(|r| r.name == "documentSave" && r.if_match)
    );
    let request: api::PreviewCommand = serde_json::from_value(json!({"leaseId":"lease","documentRevision":4,"requestId":"req","editSequence":3,"draftHash":"d".repeat(64),"kind":"seek","segmentId":"in","timeMs":25})).unwrap();
    assert_eq!(
        json_numbers(serde_json::to_value(request).unwrap()),
        json_numbers(
            json!({"leaseId":"lease","documentRevision":4,"requestId":"req","editSequence":3,"draftHash":"d".repeat(64),"kind":"seek","segmentId":"in","timeMs":25})
        )
    );
    assert!(serde_json::from_value::<api::PreviewCommand>(json!({"leaseId":"lease","documentRevision":4,"requestId":"req","editSequence":3,"draftHash":"d".repeat(64),"kind":"pause","channel":1})).is_err());
    let problem = noplayout_core::http::problem::ApiProblem::invalid("Invalid document")
        .with_extra(
            "issues",
            json!([{"reasonCode":"schema","reason":"Invalid field","where":"fields"}]),
        );
    let wire = serde_json::to_value(problem).unwrap();
    assert_eq!(wire["type"], "about:blank");
    assert_eq!(wire["status"], 422);
    assert!(wire.get("issues").is_some());
}

#[test]
fn anchors_are_normalized() {
    rejects(|v| v["elements"][0]["transform"]["anchorX"] = json!(1.01));
    rejects(|v| {
        v["segments"][0]["tracks"][0]["property"] = json!("anchorY");
        v["segments"][0]["tracks"][0]["keyframes"][1]["value"] = json!(1.01);
    });
}

#[test]
fn coded_defaults_preserve_existing_gdd_objects() {
    let metadata = json!({"name":"Coded example","defaults":{"team":{"name":"Home"},"players":[{"name":"Player Name"}]}});
    let coded: api::CodedMetadata = serde_json::from_value(metadata.clone()).unwrap();
    assert_eq!(serde_json::to_value(coded).unwrap(), metadata);
}

#[test]
fn gdd_mapping_validates_against_vendored_recursive_schema() {
    struct GddRetriever;
    impl jsonschema::Retrieve for GddRetriever {
        fn retrieve(
            &self,
            uri: &jsonschema::Uri<String>,
        ) -> std::result::Result<Value, Box<dyn std::error::Error + Send + Sync>> {
            let source = match uri.as_str() {
                "https://ograf.ebu.io/v1/specification/json-schemas/gdd/object.json" => {
                    include_str!(
                        "../../../third_party/ograf/v1/specification/json-schemas/gdd/object.json"
                    )
                }
                "https://ograf.ebu.io/v1/specification/json-schemas/gdd/gdd-types.json" => {
                    include_str!(
                        "../../../third_party/ograf/v1/specification/json-schemas/gdd/gdd-types.json"
                    )
                }
                "https://ograf.ebu.io/v1/specification/json-schemas/gdd/basic-types.json" => {
                    include_str!(
                        "../../../third_party/ograf/v1/specification/json-schemas/gdd/basic-types.json"
                    )
                }
                _ => return Err(format!("non-vendored GDD reference: {uri}").into()),
            };
            Ok(serde_json::from_str(source)?)
        }
    }
    let gdd: Value = serde_json::from_str(include_str!(
        "../../../third_party/ograf/v1/specification/json-schemas/gdd/object.json"
    ))
    .unwrap();
    let validator = jsonschema::options()
        .with_draft(jsonschema::Draft::Draft202012)
        .with_retriever(GddRetriever)
        .build(&gdd)
        .unwrap();
    let document = parse_document(FIXTURE).unwrap();
    let mapped = document.gdd_schema();
    assert!(
        validator.is_valid(&mapped),
        "{:?}",
        validator.iter_errors(&mapped).collect::<Vec<_>>()
    );
    let mut broken = mapped;
    broken["properties"]["accent"]["pattern"] = json!("wrong");
    assert!(!validator.is_valid(&broken));
}

#[test]
fn contract_parity_payload() {
    let upload = api::FontUpload {
        file: vec![1],
        redistribution_confirmed: false,
    };
    assert!(!upload.redistribution_confirmed);
    assert_eq!(upload.file, vec![1]);
    let font_route = serde_json::to_value(api::ROUTES)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|route| route["name"] == "fontUpload")
        .unwrap()
        .clone();
    assert_eq!(font_route["request"], "FontUpload");
    let document = parse_document(FIXTURE).unwrap();
    let routes: Value = serde_json::from_str(include_str!(
        "../../../fixtures/designed/contracts/routes.json"
    ))
    .unwrap();
    let gdd: Value = serde_json::from_str(include_str!(
        "../../../fixtures/designed/contracts/gdd-schema.json"
    ))
    .unwrap();
    assert_eq!(serde_json::to_value(api::ROUTES).unwrap(), routes);
    assert_eq!(json_numbers(document.gdd_schema()), json_numbers(gdd));
    // Consumed by the evidence parity runner, comparing executable Rust and TS mappings.
    println!(
        "A0_PARITY_JSON={}",
        json!({"gdd":document.gdd_schema(),"routes":api::ROUTES})
    );
}

#[test]
fn r1_colour_interpolation_is_not_a_discrete_track() {
    let mut value = fixture();
    value["segments"][0]["tracks"][0]["elementId"] = json!("title");
    value["segments"][0]["tracks"][0]["property"] = json!("colour");
    value["segments"][0]["tracks"][0]["keyframes"][0]["value"] = json!("#000000");
    value["segments"][0]["tracks"][0]["keyframes"][1]["value"] = json!("#ffffff");
    parse_document(&serde_json::to_vec(&value).unwrap()).unwrap();
    rejects(|v| {
        v["segments"][1]["tracks"][1]["keyframes"][0]["easing"] = json!({"kind":"ease-out"})
    });
}

#[test]
fn r1_parse_and_collection_resource_caps() {
    let mut bytes = vec![b' '; 4 * 1024 * 1024];
    bytes.extend_from_slice(FIXTURE);
    assert!(parse_document(&bytes).is_err());
    for (key, limit) in [
        ("elements", 1024),
        ("fields", 256),
        ("segments", 128),
        ("actions", 256),
        ("fonts", 128),
    ] {
        rejects(|v| {
            let item = v[key][0].clone();
            v[key] = Value::Array(vec![item; limit + 1]);
        });
    }
    rejects(|v| v["name"] = json!("n".repeat(257)));
    rejects(|v| v["id"] = json!("i".repeat(129)));
    rejects(|v| v["fields"][0]["default"] = json!("x".repeat(65537)));
    rejects(|v| v["raster"]["width"] = json!(8193));
    rejects(|v| {
        v["raster"]["width"] = json!(8192);
        v["raster"]["height"] = json!(8192);
    });
    rejects(|v| v["segments"][0]["durationMs"] = json!(86400001));
}

#[test]
fn r1_parent_depth_and_keyframe_caps() {
    rejects(|v| {
        for n in 1..34 {
            let mut group = v["elements"][0].clone();
            group["id"] = json!(format!("g{n}"));
            group["parentId"] = json!(if n == 1 {
                "root".into()
            } else {
                format!("g{}", n - 1)
            });
            v["elements"].as_array_mut().unwrap().push(group);
        }
    });
    rejects(|v| {
        v["segments"][0]["durationMs"] = json!(5000);
        v["segments"][0]["tracks"][0]["keyframes"] = json!(
            (0..4097)
                .map(|n| json!({"timeMs":n,"value":1,"easing":{"kind":"linear"}}))
                .collect::<Vec<_>>()
        );
    });
}

#[test]
fn r1_font_metadata_can_be_unknown_without_invented_flags() {
    let mut value = fixture();
    value["fonts"][0]["mediaType"] = json!("font/woff2");
    value["fonts"][0]["extension"] = json!("woff2");
    value["fonts"][0]["embedding"] = json!({"verdict":"unknown","source":"unknown","licence":"unknown","reason":"Not inspected"});
    parse_document(&serde_json::to_vec(&value).unwrap()).unwrap();
    value["fonts"][0]["embedding"]["verdict"] = json!("allowed");
    assert!(parse_document(&serde_json::to_vec(&value).unwrap()).is_err());
}

#[test]
fn fixture_byte_identities_are_real_and_old_fixtures_are_untouched() {
    use sha2::{Digest, Sha256};
    let digest = |bytes: &[u8]| -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    };
    let copied = include_bytes!(
        "../../../fixtures/designed/contract-example/assets/9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3.png"
    );
    let original = include_bytes!(
        "../../../fixtures/basketball-ograf-package/bball-sponsor-bug/thumbnail-small.png"
    );
    assert_eq!(copied.as_slice(), original.as_slice());
    assert!(
        parse_document(FIXTURE)
            .unwrap()
            .assets
            .contains_key(&digest(copied))
    );
    let font = include_bytes!(
        "../../../fixtures/basketball-ograf-package/_dev/shared/fonts/barlow-latin-700-normal.woff2"
    );
    let notice = include_bytes!(
        "../../../fixtures/basketball-ograf-package/_dev/shared/fonts/OFL-Barlow.txt"
    );
    let document = parse_document(FIXTURE).unwrap();
    assert_eq!(document.fonts[0].hash, digest(font));
    assert_eq!(
        document.fonts[0].licence_hash.as_deref(),
        Some(digest(notice).as_str())
    );
}

#[test]
fn font_allowed_requires_both_provenance_and_licence_evidence() {
    rejects(|v| v["fonts"][0]["embedding"]["source"] = json!("unknown"));
    rejects(|v| v["fonts"][0]["embedding"]["licence"] = json!("unknown"));
    rejects(|v| v["fonts"][0]["extension"] = json!("ttf"));
}

#[test]
fn response_contracts_echo_correlated_identity_and_distinct_media() {
    let identity = json!({"leaseId":"lease","documentRevision":4,"requestId":"request","editSequence":3,"draftHash":"d".repeat(64)});
    let mut capture = identity.clone();
    capture.as_object_mut().unwrap().extend(json!({"sourceKind":"designed","hash":"e".repeat(64),"clean":true,"frameSeq":7,"segmentId":"in","timeMs":250,"raster":fixture()["raster"],"mediaType":"image/png","captureId":"capture","downloadUrl":"/api/v1/editor/captures/capture"}).as_object().unwrap().clone());
    let typed: api::CaptureResult = serde_json::from_value(capture.clone()).unwrap();
    assert_eq!(
        json_numbers(serde_json::to_value(typed).unwrap()),
        json_numbers(capture.clone())
    );
    capture["mediaType"] = json!("image/jpeg");
    assert!(serde_json::from_value::<api::CaptureResult>(capture).is_err());
    let mut state = identity;
    state.as_object_mut().unwrap().extend(json!({"sourceKind":"designed","state":"running","timeMs":250,"paused":true,"loop":false,"health":{"rssBytes":1000,"capFps":10,"cefVersion":"contract-test","priority":"utility","lagMs":12,"lastFailure":{"reasonCode":"renderFailed","reason":"Editor renderer stopped"}}}).as_object().unwrap().clone());
    let typed: api::PreviewStatus = serde_json::from_value(state.clone()).unwrap();
    assert_eq!(
        json_numbers(serde_json::to_value(typed).unwrap()),
        json_numbers(state)
    );
    let checklist = json!({"manifestValid":"pending","noExternalDependencies":"pass","thumbnailRendered":"warning","fontEmbedding":"fail"});
    let designed = json!({"jobId":"job","documentId":"document","documentRevision":4,"requestId":"request","checklist":checklist,"issues":[]});
    let coded = json!({"jobId":"job","graphicId":"graphic","graphicRevision":4,"requestId":"request","checklist":checklist,"issues":[]});
    for value in [designed, coded] {
        let state: api::ExportState = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(state).unwrap(), value);
    }
}

#[test]
fn draft_identity_and_portable_vs_local_ids_are_explicit() {
    let load = json!({"kind":"load","leaseId":"lease","documentRevision":0,"requestId":"request","editSequence":3,"document":fixture()});
    let command: api::PreviewCommand = serde_json::from_value(load.clone()).unwrap();
    assert_eq!(
        json_numbers(serde_json::to_value(command).unwrap()),
        json_numbers(load)
    );
    let envelope = json!({"id":"contract-example","document":fixture(),"revision":0});
    let resource: api::DocumentResource = serde_json::from_value(envelope.clone()).unwrap();
    assert_eq!(
        json_numbers(serde_json::to_value(resource).unwrap()),
        json_numbers(envelope)
    );
    let row = json!({"kind":"designed","id":"local-library-uuid","documentId":"contract-example","name":"Contract example","revision":0,"warnings":[],"usedInRundownItems":0});
    let summary: api::LibraryRow = serde_json::from_value(row.clone()).unwrap();
    assert_eq!(serde_json::to_value(summary).unwrap(), row);
}

#[test]
fn editor_frame_wire_constants_match_adr0145() {
    assert_eq!(api::EDITOR_FRAME_CREDIT, "next");
    assert_eq!(api::MAX_EDITOR_JPEG_BYTES, 4 * 1024 * 1024);
    assert_eq!(api::MAX_EDITOR_FRAME_TEXT_BYTES, 6 * 1024 * 1024);
}

#[test]
fn editor_frame_wire_json_is_inline_and_png_capture_is_a_separate_download() {
    // Schema-only payload: AA== is one zero byte, NOT a decodable JPEG.
    let frame = json!({"sourceKind":"designed","leaseId":"lease","documentRevision":0,
        "requestId":"request","editSequence":3,"draftHash":"d".repeat(64),
        "frameSeq":9,"segmentId":"in","timeMs":250,"raster":fixture()["raster"],
        "mediaType":"image/jpeg","frameUrl":"data:image/jpeg;base64,AA=="});
    let typed: api::MonitorFrame = serde_json::from_value(frame.clone()).unwrap();
    assert!(typed.frame_url.starts_with("data:image/jpeg;base64,"));
    let text = serde_json::to_string(&typed).unwrap();
    assert!(text.len() <= api::MAX_EDITOR_FRAME_TEXT_BYTES);
    assert_eq!(
        serde_json::from_str::<api::MonitorFrame>(&text).unwrap(),
        typed
    );
    assert_eq!(
        json_numbers(serde_json::to_value(&typed).unwrap()),
        json_numbers(frame.clone())
    );
    assert!(frame.get("downloadUrl").is_none());
    let mut capture = frame;
    let object = capture.as_object_mut().unwrap();
    object.remove("frameUrl");
    object.extend(
        json!({"mediaType":"image/png","hash":"e".repeat(64),"clean":true,
        "captureId":"capture","downloadUrl":"/api/v1/editor/captures/capture"})
        .as_object()
        .unwrap()
        .clone(),
    );
    let typed: api::CaptureResult = serde_json::from_value(capture.clone()).unwrap();
    assert_eq!(
        json_numbers(serde_json::to_value(typed).unwrap()),
        json_numbers(capture.clone())
    );
    assert!(capture.get("frameUrl").is_none());
    assert_eq!(capture["downloadUrl"], "/api/v1/editor/captures/capture");
    assert_eq!(
        api::ROUTES
            .iter()
            .find(|route| route.name == "captureDownload")
            .unwrap()
            .response,
        "PNG"
    );
    assert!(serde_json::from_value::<api::MonitorFrame>(capture).is_err());
}

#[test]
fn every_draft_mutation_requires_hash_and_sequence_and_events_echo_them() {
    let base = json!({"leaseId":"lease","documentRevision":0,"requestId":"request","editSequence":3,"draftHash":"d".repeat(64)});
    for extra in [
        json!({"kind":"seek","segmentId":"in","timeMs":250}),
        json!({"kind":"play","segmentId":"in"}),
        json!({"kind":"pause"}),
        json!({"kind":"loop","enabled":true}),
        json!({"kind":"setData","data":{"headline":"Preview only"}}),
        json!({"kind":"capture","format":"png","segmentId":"in","timeMs":250,"clean":true}),
    ] {
        let mut value = base.clone();
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let command: api::PreviewCommand = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(
            json_numbers(serde_json::to_value(command).unwrap()),
            json_numbers(value.clone())
        );
        for field in [
            "leaseId",
            "documentRevision",
            "requestId",
            "editSequence",
            "draftHash",
        ] {
            let mut incomplete = value.clone();
            incomplete.as_object_mut().unwrap().remove(field);
            assert!(
                serde_json::from_value::<api::PreviewCommand>(incomplete).is_err(),
                "missing {field}"
            );
        }
    }
    let mut frame = base.clone();
    // Schema-only base64 sample, not a decodable JPEG or a host fetch URL.
    frame.as_object_mut().unwrap().extend(json!({"sourceKind":"designed","frameSeq":9,"segmentId":"in","timeMs":250,"raster":fixture()["raster"],"mediaType":"image/jpeg","frameUrl":"data:image/jpeg;base64,AA=="}).as_object().unwrap().clone());
    let typed: api::MonitorFrame = serde_json::from_value(frame.clone()).unwrap();
    assert_eq!(
        json_numbers(serde_json::to_value(typed).unwrap()),
        json_numbers(frame)
    );
    let mut status = base;
    status.as_object_mut().unwrap().extend(
        json!({"sourceKind":"designed","state":"running","timeMs":250,"paused":true,"loop":false})
            .as_object()
            .unwrap()
            .clone(),
    );
    let event = json!({"kind":"editorPreview","rev":9,"epoch":"epoch","payload":status});
    let typed: api::EditorEvent = serde_json::from_value(event.clone()).unwrap();
    assert_eq!(
        json_numbers(serde_json::to_value(typed).unwrap()),
        json_numbers(event)
    );
    for kind in ["renew", "stop"] {
        let lifecycle = json!({"kind":kind,"leaseId":"lease","documentRevision":0,"requestId":"request","editSequence":0});
        let typed: api::PreviewCommand = serde_json::from_value(lifecycle.clone()).unwrap();
        assert_eq!(serde_json::to_value(typed).unwrap(), lifecycle);
    }
}

// Direct typed deserialization must not discard members before Document::validate reserializes.
fn assert_strict_tagged_document<T>(wire: Value, mut document: Value, pointer: &str)
where
    T: serde::de::DeserializeOwned + serde::Serialize,
{
    let typed: T = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(
        json_numbers(serde_json::to_value(typed).unwrap()),
        json_numbers(wire.clone())
    );
    *document.pointer_mut(pointer).unwrap() = wire.clone();
    let typed: Document = serde_json::from_value(document.clone()).unwrap();
    typed.validate().unwrap();
    assert_eq!(
        json_numbers(serde_json::to_value(typed).unwrap()),
        json_numbers(document.clone())
    );
    for member in ["surprise", "controlPoints", "multiline"] {
        let mut extra = wire.clone();
        extra[member] = json!(true);
        *document.pointer_mut(pointer).unwrap() = extra.clone();
        assert!(parse_document(&serde_json::to_vec(&document).unwrap()).is_err());
        let direct_rejected = serde_json::from_value::<T>(extra).is_err();
        let document_rejected =
            serde_json::from_slice::<Document>(&serde_json::to_vec(&document).unwrap()).is_err();
        assert!(
            direct_rejected && document_rejected,
            "accepted {member}: direct rejected={direct_rejected}, document rejected={document_rejected}"
        );
    }
}

macro_rules! strict_easing_test {
    ($name:ident, $kind:literal) => {
        #[test]
        fn $name() {
            assert_strict_tagged_document::<noplayout_core::designed::Easing>(
                json!({"kind": $kind}), fixture(),
                "/segments/0/tracks/0/keyframes/0/easing",
            );
        }
    };
}
strict_easing_test!(strict_serde_easing_linear_rejects_extras, "linear");
strict_easing_test!(strict_serde_easing_ease_out_rejects_extras, "ease-out");
strict_easing_test!(
    strict_serde_easing_ease_in_out_rejects_extras,
    "ease-in-out"
);
strict_easing_test!(strict_serde_easing_snap_rejects_extras, "snap");

macro_rules! strict_list_item_test {
    ($name:ident, $kind:literal, $default:expr) => {
        #[test]
        fn $name() {
            let mut document = fixture();
            document["fields"].as_array_mut().unwrap().push(json!({
                "kind": "list", "id": "strict-list", "label": "Strict list",
                "required": false, "items": {"kind": $kind}, "default": [$default],
            }));
            assert_strict_tagged_document::<noplayout_core::designed::ScalarSpec>(
                json!({"kind": $kind}), document, "/fields/7/items",
            );
        }
    };
}
strict_list_item_test!(strict_serde_list_boolean_rejects_extras, "boolean", false);
strict_list_item_test!(strict_serde_list_colour_rejects_extras, "colour", "#123abc");
strict_list_item_test!(
    strict_serde_list_image_rejects_extras,
    "image",
    fixture()["fields"][4]["default"].clone()
);

macro_rules! strict_coded_target_test {
    ($name:ident, $segment:literal) => {
        #[test]
        fn $name() {
            for extra in [json!({"segment": $segment, "step": 1}),
                json!({"segment": $segment, "surprise": true})] {
                assert!(serde_json::from_value::<api::CodedPlayTarget>(extra.clone()).is_err(),
                    "accepted {extra}");
                let command = json!({"kind":"playCoded", "leaseId":"lease",
                    "documentRevision":2, "requestId":"request", "editSequence":3,
                    "draftHash":"d".repeat(64), "target":extra});
                assert!(serde_json::from_value::<api::PreviewCommand>(command).is_err());
            }
        }
    };
}
strict_coded_target_test!(strict_serde_coded_in_rejects_extras, "in");
strict_coded_target_test!(strict_serde_coded_out_rejects_extras, "out");

#[test]
fn strict_serde_coded_target_valid_wire_roundtrips() {
    for wire in [
        json!({"segment":"in"}),
        json!({"segment":"out"}),
        json!({"segment":"step","step":1}),
    ] {
        let typed: api::CodedPlayTarget = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(typed).unwrap(), wire);
    }
}

#[test]
fn strict_serde_easing_valid_wire_roundtrips() {
    for wire in [
        json!({"kind":"linear"}),
        json!({"kind":"ease-out"}),
        json!({"kind":"ease-in-out"}),
        json!({"kind":"snap"}),
        json!({"kind":"cubic-bezier","controlPoints":[0.2,0.0,0.8,1.0]}),
    ] {
        let typed: noplayout_core::designed::Easing = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(typed).unwrap(), wire);
    }
}

#[test]
fn strict_serde_list_item_valid_wire_roundtrips() {
    for wire in [
        json!({"kind":"boolean"}),
        json!({"kind":"colour"}),
        json!({"kind":"image"}),
        json!({"kind":"text","multiline":false}),
        json!({"kind":"number","min":0.0,"max":1.0}),
        json!({"kind":"choice","choices":[{"value":"home","label":"Home"}]}),
    ] {
        let typed: noplayout_core::designed::ScalarSpec =
            serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(typed).unwrap(), wire);
    }
}

#[test]
fn coded_preview_is_observational_and_preserves_immutable_code_identity() {
    let start = json!({"sourceKind":"coded","graphicId":"local-library-uuid","graphicVersion":"a".repeat(64),"documentRevision":2,"editSequence":3,"requestId":"start","raster":fixture()["raster"]});
    let typed: api::PreviewStart = serde_json::from_value(start.clone()).unwrap();
    assert_eq!(serde_json::to_value(typed).unwrap(), start);
    let base =
        json!({"leaseId":"lease","documentRevision":2,"requestId":"request","editSequence":3});
    for extra in [
        json!({"kind":"loadCoded","graphicId":"local-library-uuid","graphicVersion":"a".repeat(64),"metadata":{"name":"Coded draft","defaults":{"team":{"name":"Home"}}}}),
        json!({"kind":"playCoded","draftHash":"d".repeat(64),"target":{"segment":"in"}}),
        json!({"kind":"playCoded","draftHash":"d".repeat(64),"target":{"segment":"step","step":1}}),
        json!({"kind":"playCoded","draftHash":"d".repeat(64),"target":{"segment":"out"}}),
        json!({"kind":"captureCurrent","draftHash":"d".repeat(64),"format":"png"}),
    ] {
        let mut value = base.clone();
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let typed: api::PreviewCommand = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(typed).unwrap(), value);
    }
    for target in [json!({"segment":"step"}), json!({"segment":"in","step":1})] {
        let mut value = base.clone();
        value.as_object_mut().unwrap().extend(
            json!({"kind":"playCoded","draftHash":"d".repeat(64),"target":target})
                .as_object()
                .unwrap()
                .clone(),
        );
        assert!(serde_json::from_value::<api::PreviewCommand>(value).is_err());
    }
    let state = json!({"sourceKind":"coded","state":"running","leaseId":"lease","documentRevision":2,"requestId":"request","editSequence":3,"draftHash":"d".repeat(64),"segmentId":"step:1","timeMs":25,"paused":false,"loop":false});
    let typed: api::PreviewStatus = serde_json::from_value(state.clone()).unwrap();
    assert_eq!(
        json_numbers(serde_json::to_value(typed).unwrap()),
        json_numbers(state)
    );
}

#[test]
fn asset_cap_is_independent_of_other_limits() {
    let mut value = fixture();
    let assets = value["assets"].as_object_mut().unwrap();
    for n in 0..255 {
        assets.insert(
            format!("{n:064x}"),
            json!({"mediaType":"image/png","extension":"png"}),
        );
    }
    assert_eq!(assets.len(), 256);
    parse_document(&serde_json::to_vec(&value).unwrap()).unwrap();
    value["assets"][format!("{:064x}", 255)] = json!({"mediaType":"image/png","extension":"png"});
    assert_eq!(value["assets"].as_object().unwrap().len(), 257);
    let bytes = serde_json::to_vec(&value).unwrap();
    assert!(bytes.len() <= noplayout_core::designed::MAX_DOCUMENT_BYTES);
    assert_eq!(
        parse_document(&bytes).unwrap_err().message,
        "Designed collection resource limit exceeded"
    );
    // Only the asset count is invalid: every schema rule passes with that one cap removed.
    let mut schema: Value = serde_json::from_str(SCHEMA).unwrap();
    schema["$defs"]["resourceLimits"]["properties"]["assets"]
        .as_object_mut()
        .unwrap()
        .remove("maxProperties");
    assert!(jsonschema::validator_for(&schema).unwrap().is_valid(&value));
}

#[test]
fn total_keyframe_cap_is_independent_and_includes_update_tracks() {
    let mut value = fixture();
    let keys: Vec<_> = (0..4096)
        .map(|n| json!({"timeMs":n,"value":0,"easing":{"kind":"snap"}}))
        .collect();
    let mut tracks = Vec::new();
    for n in 0..16 {
        let mut group = value["elements"][0].clone();
        group["id"] = json!(format!("limit-{n}"));
        value["elements"].as_array_mut().unwrap().push(group);
        tracks.push(json!({"elementId":format!("limit-{n}"),"property":"x","keyframes":keys}));
    }
    for segment in value["segments"].as_array_mut().unwrap() {
        segment["tracks"] = json!([]);
    }
    value["segments"][0]["durationMs"] = json!(4096);
    value["segments"][0]["tracks"] = json!(tracks);
    value["updateTransitions"] = json!([]);
    let bytes = serde_json::to_vec(&value).unwrap();
    assert!(bytes.len() <= noplayout_core::designed::MAX_DOCUMENT_BYTES);
    let document = parse_document(&bytes).unwrap();
    assert_eq!(
        document
            .segments
            .iter()
            .flat_map(|s| &s.tracks)
            .map(|t| t.keyframes.len())
            .sum::<usize>(),
        65536
    );
    value["updateTransitions"] = json!([{"fieldId":"headline","segmentId":"in","durationMs":0,"tracks":[{"elementId":"root","property":"x","keyframes":[{"timeMs":0,"value":0,"easing":{"kind":"snap"}}]}]}]);
    let bytes = serde_json::to_vec(&value).unwrap();
    assert!(bytes.len() <= noplayout_core::designed::MAX_DOCUMENT_BYTES);
    // The schema (including every per-track cap) accepts it; only the aggregate must fail.
    assert!(
        jsonschema::validator_for(&serde_json::from_str::<Value>(SCHEMA).unwrap())
            .unwrap()
            .is_valid(&value)
    );
    assert_eq!(
        parse_document(&bytes).unwrap_err().message,
        "Total keyframe resource limit exceeded"
    );
    println!("A0_TOTAL_KEYFRAME_BOUNDARY=65537 bytes={}", bytes.len());
}

#[test]
fn parent_depth_counts_edges_for_groups_and_non_groups() {
    let mut value = fixture();
    for n in 1..=32 {
        let mut group = value["elements"][0].clone();
        group["id"] = json!(format!("depth-{n}"));
        group["parentId"] = json!(if n == 1 {
            "root".into()
        } else {
            format!("depth-{}", n - 1)
        });
        value["elements"].as_array_mut().unwrap().push(group);
    }
    // A Group at 32 edges and Text at 32 edges have the same admissible depth.
    value["elements"][2]["parentId"] = json!("depth-31");
    parse_document(&serde_json::to_vec(&value).unwrap()).unwrap();
    value["elements"][2]["parentId"] = json!("depth-32");
    assert_eq!(
        parse_document(&serde_json::to_vec(&value).unwrap())
            .unwrap_err()
            .message,
        "Parent depth exceeds 32"
    );
    value["elements"][2]["parentId"] = json!("root");
    let mut group = value["elements"][0].clone();
    group["id"] = json!("depth-33");
    group["parentId"] = json!("depth-32");
    value["elements"].as_array_mut().unwrap().push(group);
    assert_eq!(
        parse_document(&serde_json::to_vec(&value).unwrap())
            .unwrap_err()
            .message,
        "Parent depth exceeds 32"
    );
}

#[test]
fn r1_capture_target_and_renewal_wire_contract() {
    for extra in [
        json!({"kind":"capture","format":"png","segmentId":"in","timeMs":250,"clean":true}),
        json!({"kind":"renew"}),
    ] {
        let mut value = json!({"leaseId":"lease","documentRevision":4,"requestId":"request","editSequence":3,"draftHash":"d".repeat(64)});
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let command: api::PreviewCommand = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(
            json_numbers(serde_json::to_value(command).unwrap()),
            json_numbers(value)
        );
    }
}
