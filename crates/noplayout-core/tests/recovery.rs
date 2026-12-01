//! Recovery declaration import boundary: declarations are immutable engine inputs, not page claims.
use noplayout_core::{library::Library, recovery::DeclarationSource};
use serde_json::json;
use std::{fs, path::PathBuf};

fn scratch() -> PathBuf {
    let p = std::env::temp_dir().join(format!("recovery-{}", noplayout_core::new_token()));
    fs::create_dir_all(p.join("package/graphic")).unwrap();
    let manifest = json!({"$schema": noplayout_core::library::MANIFEST_SCHEMA, "id":"test", "name":"Test", "main":"graphic.mjs", "supportsRealTime":true,"supportsNonRealTime":false});
    fs::write(
        p.join("package/graphic/test.ograf.json"),
        manifest.to_string(),
    )
    .unwrap();
    fs::write(
        p.join("package/graphic/graphic.mjs"),
        "export default class {}",
    )
    .unwrap();
    p
}

#[test]
fn parent_sidecar_is_snapshotted_hashed_and_local_then_manifest_take_precedence() {
    let p = scratch();
    let lib = Library::open(p.join("library")).unwrap();
    let parent = p.join("package/noplayout.recovery.json");
    let source = p.join("package/graphic");
    fs::write(
        &parent,
        json!({"version":1,"graphics":{"test":{"time":"none"}}}).to_string(),
    )
    .unwrap();
    let a = lib.import_folder(&source).unwrap();
    let declared = lib.resolve_recovery(&a.manifest_url()).unwrap();
    assert_eq!(declared.source, DeclarationSource::Sidecar);
    assert!(declared.declaration.timers().is_empty());
    assert_eq!(
        lib.read_asset(&a.content_hash, "noplayout.recovery.json")
            .unwrap(),
        fs::read(&parent).unwrap()
    );
    fs::write(
        &parent,
        json!({"version":1,"graphics":{"test":{"recovery":"checkpoint"}}}).to_string(),
    )
    .unwrap();
    let b = lib.import_folder(&source).unwrap();
    assert_ne!(a.content_hash, b.content_hash);
    assert!(
        lib.resolve_recovery(&a.manifest_url())
            .unwrap()
            .declaration
            .timers()
            .is_empty()
    );
    fs::write(
        source.join("noplayout.recovery.json"),
        json!({"version":1,"graphics":{"test":{"time":"none"}}}).to_string(),
    )
    .unwrap();
    let c = lib.import_folder(&source).unwrap();
    assert_eq!(a.content_hash, c.content_hash);
    let path = source.join("test.ograf.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["v_noplayout"] = json!({"recovery":"checkpoint"});
    fs::write(&path, manifest.to_string()).unwrap();
    let d = lib.import_folder(&source).unwrap();
    let declaration = lib.resolve_recovery(&d.manifest_url()).unwrap();
    assert_eq!(declaration.source, DeclarationSource::Manifest);
    assert!(declaration.declaration.checkpoint());
    for unknown in [
        "https://example.invalid/graphic.ograf.json",
        "/host/anything",
        "/library/not-a-hash/test.ograf.json",
    ] {
        assert_eq!(
            lib.resolve_recovery(unknown).unwrap().source,
            DeclarationSource::Implicit
        );
    }
    fs::remove_dir_all(p).unwrap();
}

#[test]
fn malformed_declarations_never_publish_or_silently_become_exact() {
    let p = scratch();
    let lib = Library::open(p.join("library")).unwrap();
    let source = p.join("package/graphic");
    for value in [
        json!({}),
        json!({"time":null}),
        json!({"time":"never"}),
        json!({"time":{"timers":[]}}),
        json!({"time":{"timers":[{"id":"x","kind":"clock","label":"x","startedBy":{}}]}}),
        json!({"time":"none","unexpected":true}),
    ] {
        fs::write(
            source.join("noplayout.recovery.json"),
            json!({"version":1,"graphics":{"test":value}}).to_string(),
        )
        .unwrap();
        assert!(lib.import_folder(&source).is_err(), "accepted {value}");
    }
    fs::write(
        source.join("noplayout.recovery.json"),
        json!({"version":2,"graphics":{"test":{"time":"none"}}}).to_string(),
    )
    .unwrap();
    assert!(lib.import_folder(&source).is_err());
    assert_eq!(fs::read_dir(p.join("library")).unwrap().count(), 0);
    fs::remove_dir_all(p).unwrap();
}

#[cfg(unix)]
#[test]
fn parent_sidecar_rejects_links_special_files_and_size_overrun() {
    use std::os::unix::fs::symlink;
    let p = scratch();
    let lib = Library::open(p.join("library")).unwrap();
    let parent = p.join("package/noplayout.recovery.json");
    let source = p.join("package/graphic");
    fs::write(p.join("outside"), "{}").unwrap();
    symlink(p.join("outside"), &parent).unwrap();
    assert!(lib.import_folder(&source).is_err());
    fs::remove_file(&parent).unwrap();
    fs::create_dir(&parent).unwrap();
    assert!(lib.import_folder(&source).is_err());
    fs::remove_dir(&parent).unwrap();
    let f = fs::File::create(&parent).unwrap();
    f.set_len(128 * 1024 * 1024 + 1).unwrap();
    assert!(lib.import_folder(&source).is_err());
    fs::remove_dir_all(p).unwrap();
}
