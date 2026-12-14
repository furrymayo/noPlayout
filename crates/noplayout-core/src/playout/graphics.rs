//! How the playout engine learns about a graphic (ADR 0123 §6, §10): its manifest URL, name,
//! step count and custom actions, from the engine's immutable library. Resolution is by
//! content hash (`GraphicRef.versionHash`), cached by the actor per hash because a published
//! version never changes.

use crate::library::Library;
use crate::show::GraphicRef;
use serde_json::Value;

/// One `customActions[]` entry of a manifest.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionSpec {
    pub id: String,
    pub name: String,
    /// `None` for an action without a payload (`schema: null` or absent).
    pub schema: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedGraphic {
    pub version_hash: String,
    /// The manifest's `name` (falls back to its `id`).
    pub name: String,
    pub manifest_url: String,
    /// OGraf `stepCount`: `-1` means unbounded; absent reads as 1 (the host runtime's rule).
    pub step_count: i64,
    pub actions: Vec<ActionSpec>,
    /// Cached top-level schema facts, including non-linkable properties (ADR 0174).
    pub fields: super::effective::FieldMap,
}

impl ResolvedGraphic {
    pub fn action(&self, id: &str) -> Option<&ActionSpec> {
        self.actions.iter().find(|a| a.id == id)
    }
    /// `true` when `step` is the last one (never for `stepCount: -1`).
    pub fn is_last_step(&self, step: u64) -> bool {
        self.step_count >= 0 && step.saturating_add(1) >= self.step_count as u64
    }
    pub fn from_manifest(version_hash: &str, manifest_url: &str, manifest: &Value) -> Self {
        let id = manifest["id"].as_str().unwrap_or("");
        Self {
            version_hash: version_hash.to_owned(),
            name: manifest["name"].as_str().unwrap_or(id).to_owned(),
            manifest_url: manifest_url.to_owned(),
            step_count: manifest["stepCount"].as_i64().unwrap_or(1),
            fields: super::effective::fields_from_schema(&manifest["schema"]),
            actions: manifest["customActions"]
                .as_array()
                .map(|actions| {
                    actions
                        .iter()
                        .filter_map(|a| {
                            let id = a["id"].as_str()?;
                            Some(ActionSpec {
                                id: id.to_owned(),
                                name: a["name"].as_str().unwrap_or(id).to_owned(),
                                schema: a.get("schema").filter(|s| !s.is_null()).cloned(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GraphicError {
    /// The library has no such version: UI.md §2.5 "This graphic is no longer in the library."
    #[error("graphic version not in the library")]
    Missing,
    /// The version exists but its manifest or a schema cannot be used; detail for the log.
    #[error("graphic version unusable: {0}")]
    Invalid(String),
}

/// The engine's source of graphic facts. Implemented by [`LibraryGraphics`]; tests use a map.
pub trait GraphicSource: Send + Sync + 'static {
    fn resolve(&self, graphic: &GraphicRef) -> Result<ResolvedGraphic, GraphicError>;
    /// The OGraf Server API's graphic id (PLAN §2.9.1) and the on-air journal's manifest URL
    /// both name a library version; `None` for a URL outside the library.
    fn resolve_url(&self, manifest_url: &str) -> Result<ResolvedGraphic, GraphicError>;
    /// A compiled validator for `action`'s payload schema (the caller caches it).
    fn validator(
        &self,
        graphic: &ResolvedGraphic,
        action: &ActionSpec,
    ) -> Result<jsonschema::Validator, GraphicError>;
    /// The editor's newest publication of stable graphic `graphic` (ADR 0146 §4), from the
    /// persisted store: `None` when it was never published by a Save (imports do not count).
    fn published_version(&self, graphic: uuid::Uuid) -> Option<String> {
        let _ = graphic;
        None
    }
}

/// The library-backed source. `versionHash` is the library's content hash; the manifest URL is
/// `/library/<hash>/<manifest path>` as [`crate::library::PackageVersion::manifest_url`] builds it.
#[derive(Debug, Clone)]
pub struct LibraryGraphics {
    library: Library,
}

impl LibraryGraphics {
    pub fn new(library: Library) -> Self {
        Self { library }
    }
    fn by_hash(&self, hash: &str) -> Result<ResolvedGraphic, GraphicError> {
        let version = self.library.version(hash).map_err(|e| {
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound)
                || e.to_string().contains("invalid content hash")
            {
                GraphicError::Missing
            } else {
                GraphicError::Invalid(e.to_string())
            }
        })?;
        Ok(ResolvedGraphic::from_manifest(
            hash,
            &version.manifest_url(),
            &version.manifest,
        ))
    }
}

impl GraphicSource for LibraryGraphics {
    fn resolve(&self, graphic: &GraphicRef) -> Result<ResolvedGraphic, GraphicError> {
        self.by_hash(&graphic.version_hash)
    }
    /// A `/library/<hash>/…` manifest URL, or the library's stable graphic id (M4-E, ADR 0125
    /// §6): the OGraf Server API's `graphicId` names a graphic, whose current version loads.
    fn resolve_url(&self, manifest_url: &str) -> Result<ResolvedGraphic, GraphicError> {
        if let Ok(id) = uuid::Uuid::parse_str(manifest_url) {
            // The index in memory names the current version (no directory scan on the actor's
            // path, R-E finding 5); its one manifest is then read as for any hash.
            let current = self
                .library
                .current_version_of(id)
                .ok_or(GraphicError::Missing)?;
            return self.by_hash(&current);
        }
        let hash = manifest_url
            .strip_prefix("/library/")
            .and_then(|rest| rest.split('/').next())
            .ok_or(GraphicError::Missing)?;
        self.by_hash(hash)
    }
    fn validator(
        &self,
        graphic: &ResolvedGraphic,
        action: &ActionSpec,
    ) -> Result<jsonschema::Validator, GraphicError> {
        let schema = action
            .schema
            .as_ref()
            .ok_or_else(|| GraphicError::Invalid("action has no schema".into()))?;
        let version = self
            .library
            .version(&graphic.version_hash)
            .map_err(|_| GraphicError::Missing)?;
        self.library
            .schema_validator(&version, schema)
            .map_err(|e| GraphicError::Invalid(e.to_string()))
    }
    fn published_version(&self, graphic: uuid::Uuid) -> Option<String> {
        self.library.newest_publication_of(graphic)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn manifest_facts_step_rule_and_library_resolution() {
        let g = ResolvedGraphic::from_manifest(
            "h",
            "/library/h/g.ograf.json",
            &json!({"id": "g", "name": "Graphic", "stepCount": 2,
                    "customActions": [{"id": "a", "name": "A", "schema": null}, {"id": "b", "schema": {"type": "object"}}]}),
        );
        assert_eq!(g.name, "Graphic");
        assert!(!g.is_last_step(0) && g.is_last_step(1) && g.is_last_step(7));
        assert_eq!(g.action("a").unwrap().schema, None);
        assert_eq!(g.action("b").unwrap().name, "b");
        assert!(g.action("c").is_none());
        let unbounded =
            ResolvedGraphic::from_manifest("h", "u", &json!({"id": "g", "stepCount": -1}));
        assert!(!unbounded.is_last_step(1_000_000));
        assert_eq!(unbounded.name, "g");
        let one = ResolvedGraphic::from_manifest("h", "u", &json!({"id": "g"}));
        assert!(one.is_last_step(0));

        let root = std::env::temp_dir().join(format!("np-gfx-{}", crate::new_token()));
        let library = Library::open(root.join("library")).unwrap();
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/basketball-ograf-package/bball-scorebug");
        let imported = library.import_folder(&fixture).unwrap();
        let source = LibraryGraphics::new(library);
        let graphic = source
            .resolve(&GraphicRef {
                id: uuid::Uuid::now_v7(),
                version_hash: imported.content_hash.clone(),
            })
            .unwrap();
        assert_eq!(graphic.name, "Basketball – Scorebug");
        assert_eq!(graphic.manifest_url, imported.manifest_url());
        assert_eq!(graphic.step_count, 1);
        assert_eq!(graphic.actions.len(), 7);
        assert_eq!(source.resolve_url(&graphic.manifest_url).unwrap(), graphic);
        assert_eq!(
            source.resolve_url("/builtin/test-pattern/x.ograf.json"),
            Err(GraphicError::Missing)
        );
        // M4-E: the library's stable graphic id resolves to the current version.
        let id = source
            .library
            .graphic_id_of(&imported.content_hash)
            .unwrap()
            .unwrap();
        assert_eq!(source.resolve_url(&id.to_string()).unwrap(), graphic);
        assert_eq!(
            source.resolve_url(&uuid::Uuid::now_v7().to_string()),
            Err(GraphicError::Missing)
        );
        assert_eq!(
            source.resolve(&GraphicRef {
                id: uuid::Uuid::now_v7(),
                version_hash: "abc".into(),
            }),
            Err(GraphicError::Missing)
        );
        assert_eq!(
            source.resolve(&GraphicRef {
                id: uuid::Uuid::now_v7(),
                version_hash: "0".repeat(64),
            }),
            Err(GraphicError::Missing)
        );
        let add = graphic.action("addPoints").unwrap();
        let v = source.validator(&graphic, add).unwrap();
        assert!(v.is_valid(&json!({"team": "home", "points": 3})));
        assert!(!v.is_valid(&json!({"team": "home", "points": 4})));
        assert!(
            source
                .validator(&graphic, graphic.action("startClock").unwrap())
                .is_err()
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
