//! Validated, private Coded preview inventory. Source modules stay immutable.
use super::super::*;
use crate::designed::api::CodedMetadata;
use serde_json::{Value, json};

#[derive(Clone)]
pub struct CodedDraft {
    pub(super) id: String,
    pub(super) version: String,
    pub(super) revision: u64,
    pub(super) hash: String,
    pub(super) data: Value,
    pub(super) steps: i64,
    manifest: axum::body::Bytes,
    module: axum::body::Bytes,
}
impl CodedDraft {
    pub(in super::super) fn hash(&self) -> &str {
        &self.hash
    }
    /// Only indexed immutable Coded sources acquire private wrappers. Never publishes.
    pub fn build(
        lib: &crate::library::Library,
        id: &str,
        version: &str,
        revision: u64,
        metadata: CodedMetadata,
    ) -> Result<Self, PreviewError> {
        let invalid = || PreviewError::Invalid;
        let entry = lib
            .graphic(uuid::Uuid::parse_str(id).map_err(|_| invalid())?)
            .map_err(|_| invalid())?
            .ok_or_else(invalid)?;
        if entry.versions.len() as u64 != revision {
            return Err(PreviewError::Stale);
        }
        if !entry.versions.iter().any(|v| v.hash == version) {
            return Err(invalid());
        }
        let source = lib.version(version).map_err(|_| invalid())?;
        if source
            .manifest
            .get(crate::editor::package::DESIGNED_MARKER)
            .is_some()
            || metadata.name.trim().is_empty()
            || metadata.name.chars().count() > 256
            || metadata.name.chars().any(char::is_control)
        {
            return Err(invalid());
        }
        let schema = &source.manifest["schema"];
        let mut data = serde_json::Map::new();
        if let Some(properties) = schema["properties"].as_object() {
            for (key, field) in properties {
                if let Some(value) = field.get("default") {
                    data.insert(key.clone(), value.clone());
                }
            }
        }
        data.extend(metadata.defaults.clone());
        let data = Value::Object(data);
        if schema.is_null() {
            if !metadata.defaults.is_empty() {
                return Err(invalid());
            }
        } else if !lib
            .schema_validator(&source, schema)
            .map_err(|_| invalid())?
            .is_valid(&data)
        {
            return Err(invalid());
        }
        let canonical = serde_json::to_vec(&json!({"graphicVersion":version,"metadata":metadata}))
            .map_err(|_| invalid())?;
        if canonical.len() > crate::designed::MAX_DOCUMENT_BYTES {
            return Err(invalid());
        }
        let hash = crate::editor::fonts::sha256(&canonical);
        let main = serde_json::to_string(&source.main_url()).map_err(|_| invalid())?;
        let version_literal = serde_json::to_string(version).map_err(|_| invalid())?;
        let hash_literal = serde_json::to_string(&hash).map_err(|_| invalid())?;
        // Relative imports/assets inside Original keep their original immutable module URL.
        // Bound instance-method wrapping also handles sources using class-field methods.
        let module = format!(
            "import Original from {main};\n{}\nexport default class EditorCoded extends Original {{ constructor() {{ super(); v_noplayout_prepare_coded(this, {version_literal}, {hash_literal}); }} }}\n",
            include_str!("../../coded-adapter.js")
        );
        // Same count/default interpretation as playout::graphics; -1 means dynamic.
        let steps = source.manifest["stepCount"].as_i64().unwrap_or(1);
        let mut manifest = source.manifest;
        manifest["main"] = json!("graphic.mjs");
        manifest["name"] = json!(metadata.name);
        Ok(Self {
            id: id.into(),
            version: version.into(),
            revision,
            hash,
            data,
            steps,
            manifest: serde_json::to_vec(&manifest).map_err(|_| invalid())?.into(),
            module: module.into(),
        })
    }
    pub(in super::super) fn asset(&self, key: &str) -> Option<crate::editor::drafts::Asset> {
        let (bytes, content_type) = match key {
            "manifest.ograf.json" => (self.manifest.clone(), "application/json"),
            "graphic.mjs" => (self.module.clone(), "text/javascript"),
            _ => return None,
        };
        Some(crate::editor::drafts::Asset {
            bytes,
            content_type,
        })
    }
}
