//! ADR 0184: strict registry parser; compiled only for unit tests or instrumented engines.
pub mod applied;
#[cfg(noplayout_m5_identity)]
pub mod runtime;
pub mod wire;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentBinding {
    #[serde(rename = "documentId")]
    pub document_id: String,
    pub fixture: u8,
    #[serde(deserialize_with = "segments")]
    pub segments: BTreeMap<String, u8>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    pub format: String,
    pub documents: Vec<DocumentBinding>,
}
fn segments<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BTreeMap<String, u8>, D::Error> {
    struct Unique;
    impl<'de> serde::de::Visitor<'de> for Unique {
        type Value = BTreeMap<String, u8>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a segment ID to byte map")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut input: A,
        ) -> Result<Self::Value, A::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, value)) = input.next_entry::<String, u8>()? {
                if result.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom("duplicate segment ID"));
                }
            }
            Ok(result)
        }
    }
    deserializer.deserialize_map(Unique)
}
impl Registry {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        // Never echo untrusted JSON values into engine startup logs.
        let registry: Self = serde_json::from_slice(bytes).map_err(|e| {
            format!(
                "registry shape/JSON invalid at line {} column {}",
                e.line(),
                e.column()
            )
        })?;
        if registry.format != "m5-identity-registry/1" {
            return Err("registry format is not m5-identity-registry/1".into());
        }
        let mut ids = BTreeSet::new();
        for document in &registry.documents {
            if !ids.insert(&document.document_id) {
                return Err("duplicate documentId".into());
            }
            if !(1..=8).contains(&document.fixture) {
                return Err("fixture byte outside 1..8".into());
            }
            let mut values = BTreeSet::new();
            for byte in document.segments.values() {
                if *byte == 0 {
                    return Err("segment byte outside 1..255".into());
                }
                if !values.insert(byte) {
                    return Err("duplicate segment byte within document".into());
                }
            }
        }
        Ok(registry)
    }
    pub fn document(&self, id: &str) -> Option<&DocumentBinding> {
        self.documents.iter().find(|entry| entry.document_id == id)
    }
}
#[cfg(test)]
mod applied_tests;
#[cfg(test)]
mod tests;
