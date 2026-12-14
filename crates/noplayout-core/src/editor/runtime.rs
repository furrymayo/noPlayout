//! The one Designed runtime artifact E embeds and the sole default export it appends
//! (ADR 0144 §, runtime-contract.ts). Integrity is not playability: a fresh A0 stub still
//! throws `TODO(M5-R)`, and export/Save refuse it. Tests inject a playable artifact.
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// Exact bytes `build.rs` embedded: the verified artifact or the `UNAVAILABLE` sentinel.
const EMBEDDED: &str = include_str!(concat!(env!("OUT_DIR"), "/designed-runtime.mjs"));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeStatus {
    /// `web/dist/designed` was missing or stale at build time.
    Unavailable,
    /// A fresh, hash-matching artifact that still throws `TODO(M5-R)`.
    Stub,
    Playable,
}

/// Immutable runtime bytes shared by every package generation in one engine.
#[derive(Clone)]
pub struct RuntimeArtifact {
    code: Arc<str>,
    status: RuntimeStatus,
    hash: String,
}

impl std::fmt::Debug for RuntimeArtifact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuntimeArtifact")
            .field("status", &self.status)
            .field("hash", &self.hash)
            .field("bytes", &self.code.len())
            .finish()
    }
}

impl RuntimeArtifact {
    pub fn from_code(code: &str) -> Self {
        let status = if code.starts_with("UNAVAILABLE") || !code.contains("createDesignedRuntime") {
            RuntimeStatus::Unavailable
        } else if code.contains("TODO(M5-R)") {
            RuntimeStatus::Stub
        } else {
            RuntimeStatus::Playable
        };
        Self {
            code: Arc::from(code),
            status,
            hash: Sha256::digest(code.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        }
    }
    /// What `build.rs` embedded into this binary.
    pub fn embedded() -> Self {
        Self::from_code(EMBEDDED)
    }
    pub fn status(&self) -> RuntimeStatus {
        self.status
    }
    pub fn hash(&self) -> &str {
        &self.hash
    }
    pub fn code(&self) -> &str {
        &self.code
    }
    pub fn is_playable(&self) -> bool {
        self.status == RuntimeStatus::Playable
    }
    /// `graphic.mjs`: unchanged runtime bytes, then the SOLE default export, an HTMLElement
    /// subclass delegating the OGraf methods to `createDesignedRuntime` with
    /// `{mount: this, documentHash}`. `document_json` is the exact sanitized UTF-8 playback
    /// document; `document_hash` is its SHA-256 (never a re-stringified parse).
    pub fn graphic_module(&self, document_json: &str, document_hash: &str) -> String {
        debug_assert_eq!(hex_sha256(document_json.as_bytes()), document_hash);
        // JSON is embedded through JSON.parse of a JS string literal: escape U+2028/2029 and
        // `</script` cannot occur because the module is never inlined into HTML.
        let literal = serde_json::to_string(document_json)
            .expect("string literal")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        format!(
            "{code}\n\
             // noPlayout Designed export (ADR 0144): immutable document bytes and their hash.\n\
             const v_noplayout_document = JSON.parse({literal});\n\
             const v_noplayout_document_hash = \"{document_hash}\";\n\
             {editor_adapter}\n\
             export default class extends HTMLElement {{\n\
             \x20 #runtime;\n\
             \x20 load(input) {{ if (!this.#runtime) {{ v_noplayout_prepare_editor(this, v_noplayout_document_hash, import.meta.url, input); this.#runtime = createDesignedRuntime(v_noplayout_document, {{ mount: this, documentHash: v_noplayout_document_hash }}); }} return this.#runtime.load(input); }}\n\
             \x20 playAction(input) {{ return this.#runtime.playAction(input); }}\n\
             \x20 stopAction(input) {{ return this.#runtime.stopAction(input); }}\n\
             \x20 updateAction(input) {{ return this.#runtime.updateAction(input); }}\n\
             \x20 customAction(input) {{ return this.#runtime.customAction(input); }}\n\
             \x20 dispose(input) {{ return this.#runtime.dispose(input); }}\n\
             }}\n",
            code = self.code,
            editor_adapter = include_str!("element-adapter.js"),
        )
    }
}

pub fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_classifies_sentinel_stub_and_playable_bytes() {
        assert_eq!(
            RuntimeArtifact::from_code("UNAVAILABLE: missing").status(),
            RuntimeStatus::Unavailable
        );
        assert_eq!(
            RuntimeArtifact::from_code("function createDesignedRuntime(){throw new Error('TODO(M5-R)')}\nexport { createDesignedRuntime };")
                .status(),
            RuntimeStatus::Stub
        );
        let playable = RuntimeArtifact::from_code(
            "function createDesignedRuntime(d, i){return {}}\nexport { createDesignedRuntime };",
        );
        assert!(playable.is_playable());
        // Whatever the build embedded is one of the three; a stub or sentinel is never playable
        // by accident.
        let embedded = RuntimeArtifact::embedded();
        if embedded.code().contains("TODO(M5-R)") {
            assert!(!embedded.is_playable());
        }
    }

    #[test]
    fn graphic_module_keeps_runtime_bytes_first_and_appends_one_default_export() {
        let runtime = RuntimeArtifact::from_code(
            "function createDesignedRuntime(d, i){return {}}\nexport { createDesignedRuntime };",
        );
        let json = "{\"id\":\"g\",\"text\":\"a\\u2028b</script>\"}";
        let hash = hex_sha256(json.as_bytes());
        let module = runtime.graphic_module(json, &hash);
        assert!(module.starts_with(runtime.code()));
        assert_eq!(module.matches("export default").count(), 1);
        assert!(module.contains(&hash));
        assert!(!module.contains('\u{2028}'));
        // The module stays import-free: no new external dependency is introduced.
        assert!(!module.contains("import "));
    }
}
