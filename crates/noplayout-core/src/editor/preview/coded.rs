//! Coded preview: immutable source plus an editor-only wrapper and host-control labels.
use super::*;
mod actor;
mod source;
pub(super) use actor::Loaded;
pub use source::CodedDraft;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::designed::api::CodedMetadata;
    use serde_json::json;
    #[test]
    fn coded_draft_validates_membership_revision_defaults_and_keeps_source_bytes() {
        let root = crate::editor::testing::temp_dir("coded-preview");
        let lib = crate::library::Library::open(root.join("library")).unwrap();
        let dir = root.join("source");
        std::fs::create_dir_all(&dir).unwrap();
        let code = b"export default class Graphic extends HTMLElement {}";
        std::fs::write(dir.join("graphic.mjs"), code).unwrap();
        std::fs::write(dir.join("manifest.ograf.json"), serde_json::to_vec(&json!({"$schema":crate::library::MANIFEST_SCHEMA,"id":"coded-preview","name":"Coded","main":"graphic.mjs","supportsRealTime":true,"supportsNonRealTime":false,"stepCount":3,"schema":{"type":"object","properties":{"label":{"type":"string","default":"initial"}},"additionalProperties":false}})).unwrap()).unwrap();
        let v = lib.import_folder(&dir).unwrap();
        let id = lib
            .graphic_id_of(&v.content_hash)
            .unwrap()
            .unwrap()
            .to_string();
        let metadata = CodedMetadata {
            name: "Draft".into(),
            defaults: serde_json::from_value(json!({"label":"edited"})).unwrap(),
            thumbnail: None,
        };
        let a = CodedDraft::build(&lib, &id, &v.content_hash, 1, metadata.clone()).unwrap();
        let b = CodedDraft::build(&lib, &id, &v.content_hash, 1, metadata.clone()).unwrap();
        assert_eq!(a.hash, b.hash);
        assert_eq!(a.data["label"], "edited");
        assert_eq!(a.steps, 3);
        assert_eq!(
            lib.read_asset(&v.content_hash, "graphic.mjs").unwrap(),
            code
        );
        assert_eq!(lib.graphics().unwrap().len(), 1);
        assert_eq!(
            lib.graphic(uuid::Uuid::parse_str(&id).unwrap())
                .unwrap()
                .unwrap()
                .versions
                .len(),
            1
        );
        assert!(CodedDraft::build(&lib, &id, &v.content_hash, 0, metadata.clone()).is_err());
        assert!(CodedDraft::build(&lib, &id, &"0".repeat(64), 1, metadata.clone()).is_err());
        assert!(
            CodedDraft::build(
                &lib,
                &uuid::Uuid::now_v7().to_string(),
                &v.content_hash,
                1,
                metadata.clone()
            )
            .is_err()
        );
        let mut bad = metadata.clone();
        bad.defaults.insert("label".into(), json!(5));
        assert!(CodedDraft::build(&lib, &id, &v.content_hash, 1, bad).is_err());
        let mut different = metadata;
        different.name = "Other".into();
        assert_ne!(
            a.hash,
            CodedDraft::build(&lib, &id, &v.content_hash, 1, different)
                .unwrap()
                .hash
        );
        assert!(a.asset("graphic.mjs").is_some());
        assert!(a.asset("../graphic.mjs").is_none());
        let manifest_path = dir.join("manifest.ograf.json");
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
        for (step_count, expected) in [(None, 1), (Some(-1), -1)] {
            match step_count {
                Some(count) => manifest["stepCount"] = json!(count),
                None => {
                    manifest.as_object_mut().unwrap().remove("stepCount");
                }
            }
            std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
            let version = lib.import_folder(&dir).unwrap();
            let revision = lib
                .graphic(uuid::Uuid::parse_str(&id).unwrap())
                .unwrap()
                .unwrap()
                .versions
                .len() as u64;
            let draft = CodedDraft::build(
                &lib,
                &id,
                &version.content_hash,
                revision,
                CodedMetadata {
                    name: "Steps".into(),
                    defaults: Default::default(),
                    thumbnail: None,
                },
            )
            .unwrap();
            assert_eq!(draft.steps, expected);
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
