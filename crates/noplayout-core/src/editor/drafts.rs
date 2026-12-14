//! Private transient playback inventory (ADR 0156 D14); no filesystem or Library authority.

use super::package::{self, BuildError, Sources};
use axum::body::Bytes;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug)]
pub enum DraftError {
    Build(BuildError),
    Media,
}

#[derive(Clone, Debug)]
pub struct Asset {
    pub bytes: Bytes,
    pub content_type: &'static str,
}

/// Only constructible through the sanitized, byte-bounded playback builder. Callers cannot
/// inject a file, a reference image or a host path into the inventory after validation.
#[derive(Clone, Debug)]
pub struct Inventory {
    hash: String,
    document_hash: String,
    document: Arc<crate::designed::Document>,
    files: Arc<BTreeMap<String, Asset>>,
}

impl Inventory {
    pub fn build(sources: &Sources<'_>) -> Result<Self, DraftError> {
        for (hash, asset) in &sources.document.assets {
            let path = format!("assets/{hash}.{}", asset.extension);
            if media_type(&path) != Some(asset.media_type.as_str()) {
                return Err(DraftError::Media);
            }
        }
        let built = package::build_preview(sources).map_err(DraftError::Build)?;
        // Length-prefix every sorted inventory key and byte string: no ambiguous joins, no
        // duplicate full-inventory serialization, and no accidental dependence on editor data.
        let mut digest = Sha256::new();
        let mut files = BTreeMap::new();
        for (key, bytes) in built.files {
            let content_type = media_type(&key).ok_or(DraftError::Media)?;
            digest.update((key.len() as u64).to_be_bytes());
            digest.update(key.as_bytes());
            digest.update((bytes.len() as u64).to_be_bytes());
            digest.update(&bytes);
            files.insert(
                key,
                Asset {
                    bytes: Bytes::from(bytes),
                    content_type,
                },
            );
        }
        Ok(Self {
            hash: digest
                .finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            document_hash: built.document_hash,
            document: Arc::new(sources.document.clone()),
            files: Arc::new(files),
        })
    }

    pub fn hash(&self) -> &str {
        &self.hash
    }
    pub fn document_hash(&self) -> &str {
        &self.document_hash
    }
    pub fn document(&self) -> &crate::designed::Document {
        &self.document
    }

    pub(crate) fn asset(&self, key: &str) -> Option<Asset> {
        // Exact map lookup, deliberately no normalization, URL decoding or filesystem access.
        self.files.get(key).cloned()
    }
}

fn media_type(key: &str) -> Option<&'static str> {
    match key {
        package::MANIFEST_FILE | package::DOCUMENT_FILE => return Some("application/json"),
        package::MAIN_FILE => return Some("text/javascript"),
        _ => {}
    }
    let (folder, name) = key.split_once('/')?;
    let (hash, extension) = name.split_once('.')?;
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    match (folder, extension) {
        ("assets", "png") => Some("image/png"),
        ("assets", "jpg" | "jpeg") => Some("image/jpeg"),
        ("assets", "webp") => Some("image/webp"),
        ("assets", "gif") => Some("image/gif"),
        ("assets", "avif") => Some("image/avif"),
        ("assets", "bmp") => Some("image/bmp"),
        ("fonts", "ttf") => Some("font/ttf"),
        ("fonts", "otf") => Some("font/otf"),
        ("fonts", "woff2") => Some("font/woff2"),
        ("fonts", "LICENSE.txt") => Some("text/plain"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{package, runtime::RuntimeArtifact, testing};

    pub(super) fn draft(name: &str) -> Inventory {
        let mut document = testing::example_document();
        document.name = name.into();
        Inventory::build(&package::Sources {
            document: &document,
            revision: 0,
            runtime: &RuntimeArtifact::from_code(testing::PLAYABLE_RUNTIME),
            thumbnail_png: &[],
            asset: &|_| Some(testing::example_asset()),
            font: &|_| None,
            allow_font_fallback: false,
        })
        .unwrap()
    }

    #[test]
    fn only_sanitized_exact_inventory_keys_are_readable() {
        let draft = draft("Draft");
        let manifest = draft.asset(package::MANIFEST_FILE).unwrap();
        assert_eq!(manifest.content_type, "application/json");
        let doc = draft.asset(package::DOCUMENT_FILE).unwrap();
        assert!(!String::from_utf8_lossy(&doc.bytes).contains("referenceImage"));
        assert!(!String::from_utf8_lossy(&doc.bytes).contains("\"editor\""));
        assert_eq!(
            draft.asset(package::MAIN_FILE).unwrap().content_type,
            "text/javascript"
        );
        for bad in [
            "../graphic.mjs",
            "./graphic.mjs",
            "GRAPHIC.MJS",
            "assets/../graphic.mjs",
            "missing.png",
            "reference.png",
            "thumbnail.png",
            "%67raphic.mjs",
            "/graphic.mjs",
            "graphic.mjs\\extra",
        ] {
            assert!(draft.asset(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn identity_is_an_immutable_inventory_digest_and_media_types_are_allowlisted() {
        assert_eq!(draft("A").hash(), draft("A").hash());
        assert_ne!(draft("A").hash(), draft("B").hash());
        for bad in [
            "page.html",
            "script.svg",
            "other.js",
            "fonts/not-a-hash.ttf",
            "assets/not-a-hash.png",
            "editor.json",
            "arbitrary.txt",
        ] {
            assert!(media_type(bad).is_none(), "{bad}");
        }
        let hash = "a".repeat(64);
        for (path, expected) in [
            (format!("assets/{hash}.png"), "image/png"),
            (format!("assets/{hash}.webp"), "image/webp"),
            (format!("fonts/{hash}.ttf"), "font/ttf"),
            (format!("fonts/{hash}.LICENSE.txt"), "text/plain"),
        ] {
            assert_eq!(media_type(&path), Some(expected));
        }
    }
}
