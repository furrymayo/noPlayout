//! Show schema v3 (ADR 0177 §2): `mediaPins` migration from v2, pins outside undo like `onAir`
//! and variables, "Use previous image" as a swap, the 512 cap in the show limits.
use noplayout_core::media::MediaType;
use noplayout_core::show::*;
use serde_json::json;
use std::collections::BTreeMap;

const S1: &str = include_str!("../../../fixtures/test-shows/basketball-s1.show.json");

fn pin(sha: char, fetched_at: i64) -> MediaPin {
    MediaPin {
        sha256: std::iter::repeat_n(sha, 64).collect(),
        media_type: MediaType::Png,
        bytes: 1234,
        width: 640,
        height: 480,
        fetched_at,
        etag: Some("\"v1\"".into()),
        last_modified: None,
        previous: None,
    }
}

#[test]
fn real_v2_show_migrates_to_v3_by_adding_only_media_pins() {
    let original: serde_json::Value = serde_json::from_str(S1).unwrap();
    assert_eq!(original["schemaVersion"], 2);
    assert!(original.get("mediaPins").is_none());
    let show = Show::from_json(S1).unwrap();
    assert_eq!(show.schema_version, 3);
    assert!(show.media_pins.is_empty());
    assert!(show.validate().is_empty());
    let mut upgraded = serde_json::to_value(&show).unwrap();
    upgraded["schemaVersion"] = json!(2);
    upgraded.as_object_mut().unwrap().remove("mediaPins");
    assert_eq!(original, upgraded, "every v2 field survives unchanged");
    // The next save writes v3; a v2 build refuses it (ADR 0171's rule for versions above its own).
    let saved: serde_json::Value = serde_json::to_value(&show).unwrap();
    assert_eq!(saved["schemaVersion"], 3);
    assert!(saved["mediaPins"].is_object());
}

#[test]
fn pins_round_trip_and_malformed_pins_are_refused_with_their_path() {
    let mut show = Show::from_json(S1).unwrap();
    let url = "https://img.test/logos/home.png".to_owned();
    let mut pinned = pin('a', 1_765_600_000_000);
    pinned.previous = Some(pin('b', 1_765_500_000_000).as_previous());
    show.media_pins.insert(url.clone(), pinned.clone());
    let saved = serde_json::to_string(&show).unwrap();
    assert_eq!(Show::from_json(&saved).unwrap(), show);
    let value: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(value["mediaPins"][&url]["mediaType"], "png");
    assert_eq!(
        value["mediaPins"][&url]["previous"]["sha256"],
        "b".repeat(64)
    );
    assert!(value["mediaPins"][&url].get("lastModified").is_none());
    // Keys must be the link's own serialization; hashes must be lowercase hex.
    let mut bad = value.clone();
    bad["mediaPins"]["HTTPS://img.test/x.png"] = value["mediaPins"][&url].clone();
    let errors = Show::from_json(&bad.to_string()).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.path.starts_with("mediaPins.HTTPS://img.test/x.png")),
        "{errors:?}"
    );
    let mut bad = value.clone();
    bad["mediaPins"][&url]["sha256"] = json!("ABC");
    let errors = Show::from_json(&bad.to_string()).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.path == format!("mediaPins.{url}.sha256")),
        "{errors:?}"
    );
    let mut bad = value.clone();
    bad["mediaPins"][&url]["surprise"] = json!(1);
    let errors = Show::from_json(&bad.to_string()).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.message == "Invalid pinned image structure."),
        "{errors:?}"
    );
    let mut bad = value;
    bad["mediaPins"] = json!([]);
    assert!(Show::from_json(&bad.to_string()).is_err());
}

#[test]
fn pins_stay_outside_revision_and_undo_like_on_air() {
    let show = Show::from_json(S1).unwrap();
    let mut rundown = Rundown::new(show).unwrap();
    rundown
        .apply(Edit::RenameShow { name: "A".into() })
        .unwrap();
    let rev = rundown.revision();
    let mut pins = BTreeMap::new();
    pins.insert("https://img.test/a.png".to_owned(), pin('a', 1));
    assert!(rundown.store_media_pins(pins.clone()).unwrap());
    assert!(
        !rundown.store_media_pins(pins.clone()).unwrap(),
        "unchanged pins are a noop"
    );
    assert_eq!(rundown.revision(), rev, "pins never move the revision");
    assert_eq!(rundown.history_depths(), (1, 0), "pins never make history");
    // A later edit, then a pin arrives while that edit is undone: undo/redo keep the pins.
    rundown
        .apply(Edit::RenameShow { name: "B".into() })
        .unwrap();
    pins.insert("https://img.test/b.png".to_owned(), pin('b', 2));
    assert!(rundown.store_media_pins(pins.clone()).unwrap());
    rundown.undo().unwrap();
    assert_eq!(rundown.document().name, "A");
    assert_eq!(
        rundown.document().media_pins,
        pins,
        "undo keeps the current pins"
    );
    rundown.redo().unwrap();
    assert_eq!(
        rundown.document().media_pins,
        pins,
        "redo keeps the current pins"
    );
    assert_eq!(
        rundown.peek_undo().unwrap().media_pins.len(),
        0,
        "snapshots carry no pins"
    );
    // "Use previous image" is a swap, reversible by swapping again.
    let mut replaced = pin('c', 3);
    replaced.previous = Some(pin('a', 1).as_previous());
    let swapped = replaced.swapped().unwrap();
    assert_eq!(swapped.sha256, "a".repeat(64));
    assert_eq!(swapped.previous.as_ref().unwrap().sha256, "c".repeat(64));
    assert_eq!(swapped.etag, None);
    assert_eq!(swapped.swapped().unwrap().sha256, "c".repeat(64));
    assert!(pin('d', 4).swapped().is_none());
}

#[test]
fn the_pin_cap_is_a_show_limit() {
    let show = Show::from_json(S1).unwrap();
    let mut rundown = Rundown::new(show.clone()).unwrap();
    let pins: BTreeMap<String, MediaPin> = (0..limits::MAX_MEDIA_PINS)
        .map(|i| (format!("https://img.test/{i}.png"), pin('a', i as i64)))
        .collect();
    assert!(rundown.store_media_pins(pins.clone()).unwrap());
    let mut over = pins.clone();
    over.insert("https://img.test/one-too-many.png".into(), pin('b', 0));
    let error = rundown.store_media_pins(over.clone()).unwrap_err();
    assert_eq!(error.message(), "Show changes are invalid.");
    let ShowError::Invalid(errors) = error else {
        panic!("{error:?}");
    };
    assert_eq!(errors[0].message, limits::TOO_MANY_PINS);
    assert_eq!(rundown.document().media_pins.len(), limits::MAX_MEDIA_PINS);
    let mut loaded = show;
    loaded.media_pins = over;
    assert_eq!(limits::check(&loaded), Err(limits::LimitError::TooManyPins));
    assert_eq!(
        limits::LimitError::TooManyPins.to_string(),
        limits::TOO_MANY_PINS
    );
}
