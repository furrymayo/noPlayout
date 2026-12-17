//! Export transaction (ADR 0147 §1–§5, ADR 0158): one validated Designed document plus the
//! embedded runtime become an immutable OGraf package. `document.gdd_schema()` is the field
//! projection; this module only adds the official manifest fields, asset/font collection with
//! the licensed fallback, the no-external-dependency scan and the staged publish/ZIP.
//! Nothing here renders: the thumbnail PNG is an input (engine capture), checked, never drawn.
use super::fonts::{self, BundledFont};
use super::runtime::{RuntimeArtifact, hex_sha256};
use crate::designed::api::{ChecklistStatus, ExportChecklist, Issue};
use crate::designed::{Document, Element, EmbeddingVerdict, FontRecord};
use crate::library::{Library, MANIFEST_SCHEMA, PackageVersion};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const MANIFEST_FILE: &str = "manifest.ograf.json";
pub const MAIN_FILE: &str = "graphic.mjs";
pub const DOCUMENT_FILE: &str = "noplayout.designed.json";
pub const THUMBNAIL_FILE: &str = "thumbnail.png";
/// Top-level vendor key (OGraf `^v_.*`) carrying the own-export marker (ADR 0143 §9). It is a
/// sibling of `v_noplayout`, whose shape the recovery declaration parser fixes.
pub const DESIGNED_MARKER: &str = "v_noplayout_designed";
pub const MAX_ASSET_BYTES: usize = 64 * 1024 * 1024;
/// Total transient playback bytes, collected incrementally (ADR 0156 D14).
pub const MAX_PREVIEW_BYTES: usize = 64 * 1024 * 1024;

/// Wire name of a contract font extension (the contract enums expose serde names only).
pub fn extension_str(extension: crate::designed::FontExtension) -> &'static str {
    use crate::designed::FontExtension as E;
    match extension {
        E::Ttf => "ttf",
        E::Otf => "otf",
        E::Woff2 => "woff2",
    }
}

/// UI.md §3.4 words for the checklist; the technical line is for the package author.
pub mod wording {
    pub const MANIFEST_VALID: &str = "Manifest valid against OGraf v1";
    pub const DOCUMENT_INVALID: &str = "noPlayout couldn't package this graphic (its final check failed). Copy the report and send it to whoever looks after noPlayout.";
    pub const THUMBNAIL_UNAVAILABLE: &str = "The thumbnail couldn't be captured from the preview. Wait until the preview shows the graphic, then Save again.";
    pub const NO_EXTERNAL: &str = "No external dependencies";
    pub const THUMBNAIL: &str = "Thumbnail rendered";
    pub const FONT_FALLBACK: &str = "Font \"{family}\" can't be embedded (licence forbids it). The package will use a fallback font on other systems.";
    pub const RUNTIME_UNAVAILABLE: &str = "The Designed runtime isn't available in this build.";
    pub const ASSET_MISSING: &str = "An image this graphic uses is missing.";
    pub const FONT_MISSING: &str = "A font this graphic uses is missing.";
    pub const THUMBNAIL_INVALID: &str = "The thumbnail couldn't be rendered.";
    pub const EXTERNAL_FOUND: &str = "The package refers to something outside itself.";
}

/// Everything the builder reads; the caller resolves bytes by content hash.
pub struct Sources<'a> {
    pub document: &'a Document,
    pub revision: u64,
    pub runtime: &'a RuntimeArtifact,
    pub thumbnail_png: &'a [u8],
    /// Content-addressed asset bytes (editor uploads); `None` when unknown.
    pub asset: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    /// Authoritative font record, bytes and licence text for an imported font hash.
    pub font: &'a dyn Fn(&str) -> Option<ResolvedFont>,
    pub allow_font_fallback: bool,
}
#[derive(Debug, Clone)]
pub struct ResolvedFont {
    pub record: FontRecord,
    pub bytes: Vec<u8>,
    pub licence: Option<Vec<u8>>,
}
impl From<&BundledFont> for ResolvedFont {
    fn from(font: &BundledFont) -> Self {
        Self {
            record: font.record.clone(),
            bytes: font.bytes.to_vec(),
            licence: Some(font.licence.to_vec()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Built {
    /// Portable path → bytes, sorted; exactly the package inventory.
    pub files: BTreeMap<String, Vec<u8>>,
    pub manifest: Value,
    /// SHA-256 of the exact `noplayout.designed.json` bytes (the runtime `documentHash`).
    pub document_hash: String,
    pub checklist: ExportChecklist,
    /// Warnings only (font fallback); errors come back as `BuildError`.
    pub issues: Vec<Issue>,
}
#[derive(Debug, Clone)]
pub struct BuildError {
    pub checklist: ExportChecklist,
    pub issues: Vec<Issue>,
}

fn issue(
    code: &str,
    reason: &str,
    technical: Option<String>,
    schema_path: Option<String>,
) -> Issue {
    // `where` is the plain place (UI.md §3.4): the package file concerned, else the package.
    let location = technical
        .as_deref()
        .and_then(|t| t.split(':').next())
        .filter(|head| head.contains('.') && !head.contains(' '))
        .unwrap_or("Package")
        .to_string();
    Issue {
        reason_code: code.into(),
        reason: reason.into(),
        r#where: location,
        technical,
        schema_path,
    }
}
fn pending() -> ExportChecklist {
    ExportChecklist {
        manifest_valid: ChecklistStatus::Pending,
        no_external_dependencies: ChecklistStatus::Pending,
        thumbnail_rendered: ChecklistStatus::Pending,
        font_embedding: ChecklistStatus::Pending,
    }
}

/// PNG signature + IHDR dimensions; the thumbnail must be the document's full raster.
pub fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 33 || bytes[..8] != SIGNATURE || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let be =
        |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    Some((be(16), be(20)))
}

/// The manifest fields E adds around `gdd_schema()` (ADR 0147 §2). Pure.
pub fn manifest(document: &Document, revision: u64, document_hash: &str) -> Value {
    let (in_ms, out_ms) = (
        document.segments.first().map_or(0.0, |s| s.duration_ms),
        document.segments.last().map_or(0.0, |s| s.duration_ms),
    );
    let update_ms = document
        .update_transitions
        .iter()
        .map(|u| u.duration_ms)
        .fold(0.0_f64, f64::max);
    let actions: Vec<Value> = document
        .actions
        .iter()
        .map(|a| match a {
            crate::designed::CustomAction::JumpToSegment { id, name, .. }
            | crate::designed::CustomAction::SetField { id, name, .. } => {
                json!({"id": id, "name": name, "schema": null})
            }
        })
        .collect();
    let raster = &document.raster;
    json!({
        "$schema": MANIFEST_SCHEMA,
        "id": document.id,
        // Zero-padded so versions sort alphabetically as OGraf recommends.
        "version": format!("{revision:010}"),
        "name": document.name,
        "main": MAIN_FILE,
        "supportsRealTime": true,
        "supportsNonRealTime": false,
        "stepCount": document.step_count(),
        "renderRequirements": [{"resolution": {
            "width": {"ideal": raster.width},
            "height": {"ideal": raster.height}
        }}],
        "schema": document.gdd_schema(),
        "customActions": actions,
        "actionDurations": [
            {"type": "playAction", "duration": in_ms},
            {"type": "stopAction", "duration": out_ms},
            {"type": "updateAction", "duration": update_ms}
        ],
        "thumbnails": [{"file": THUMBNAIL_FILE, "resolution": {"width": raster.width, "height": raster.height}}],
        // ADR 0144 §9: the checkpoint recovery protocol (v_noplayout_checkpoint/_restore).
        "v_noplayout": {"recovery": "checkpoint"},
        DESIGNED_MARKER: {
            "formatVersion": 1,
            "documentId": document.id,
            "documentRevision": revision,
            "documentFile": DOCUMENT_FILE,
            "documentHash": document_hash
        }
    })
}

/// Fonts a document's text/clock elements use, in document order without repeats.
fn used_font_hashes(document: &Document) -> Vec<String> {
    let mut hashes: Vec<String> = Vec::new();
    for element in &document.elements {
        let style = match element {
            Element::Text(e) => &e.properties.style,
            Element::Clock(e) => &e.properties.style,
            _ => continue,
        };
        if !hashes.contains(&style.font.hash) {
            hashes.push(style.font.hash.clone());
        }
    }
    hashes
}

/// Build the package in memory. Fails closed; nothing is written anywhere.
pub fn build(sources: &Sources<'_>) -> Result<Built, BuildError> {
    build_inner(sources, None)
}

/// Export-identical playback document/module/media, no fabricated thumbnail or publication.
pub fn build_preview(sources: &Sources<'_>) -> Result<Built, BuildError> {
    build_inner(sources, Some(MAX_PREVIEW_BYTES))
}

fn insert(
    files: &mut BTreeMap<String, Vec<u8>>,
    path: String,
    bytes: Vec<u8>,
    limit: Option<usize>,
) -> Result<(), BuildError> {
    if let Some(limit) = limit {
        let total: usize = files.values().map(Vec::len).sum();
        let replaced = files.get(&path).map_or(0, Vec::len);
        if total.saturating_sub(replaced).saturating_add(bytes.len()) > limit {
            return Err(BuildError {
                checklist: pending(),
                issues: vec![issue(
                    "previewInventoryFull",
                    super::preview::wording::STOPPED_OVER_BUDGET,
                    Some("transient playback inventory exceeds its byte bound".into()),
                    None,
                )],
            });
        }
    }
    files.insert(path, bytes);
    Ok(())
}

fn build_inner(sources: &Sources<'_>, limit: Option<usize>) -> Result<Built, BuildError> {
    let mut checklist = pending();
    let mut issues = Vec::new();
    let fail = |checklist: ExportChecklist, issues: Vec<Issue>| BuildError { checklist, issues };
    if sources.document.validate().is_err() || (sources.revision == 0 && limit.is_none()) {
        checklist.manifest_valid = ChecklistStatus::Fail;
        return Err(fail(
            checklist,
            vec![issue(
                "documentInvalid",
                wording::DOCUMENT_INVALID,
                Some("the saved document does not validate".into()),
                None,
            )],
        ));
    }
    if !sources.runtime.is_playable() {
        checklist.manifest_valid = ChecklistStatus::Fail;
        return Err(fail(
            checklist,
            vec![issue(
                "runtimeUnavailable",
                wording::RUNTIME_UNAVAILABLE,
                Some(format!(
                    "embedded runtime status {:?}",
                    sources.runtime.status()
                )),
                None,
            )],
        ));
    }
    // Thumbnail: a PNG of the document's full raster (ADR 0145: fresh full raster).
    let raster = &sources.document.raster;
    match png_dimensions(sources.thumbnail_png) {
        _ if limit.is_some() => {} // No thumbnail in a transient playback inventory.
        Some((w, h)) if w == raster.width && h == raster.height => {
            checklist.thumbnail_rendered = ChecklistStatus::Pass;
        }
        other => {
            checklist.thumbnail_rendered = ChecklistStatus::Fail;
            return Err(fail(
                checklist,
                vec![issue(
                    "thumbnailInvalid",
                    wording::THUMBNAIL_INVALID,
                    Some(format!(
                        "expected a {}x{} PNG, got {other:?}",
                        raster.width, raster.height
                    )),
                    None,
                )],
            ));
        }
    }
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    // Assets: every table entry, bytes verified against the hash they are named by.
    for (hash, asset) in &sources.document.assets {
        let Some(bytes) = (sources.asset)(hash) else {
            checklist.manifest_valid = ChecklistStatus::Fail;
            return Err(fail(
                checklist,
                vec![issue(
                    "assetMissing",
                    wording::ASSET_MISSING,
                    Some(format!("assets/{hash}.{}", asset.extension)),
                    None,
                )],
            ));
        };
        if bytes.len() > MAX_ASSET_BYTES || hex_sha256(&bytes) != *hash {
            checklist.manifest_valid = ChecklistStatus::Fail;
            return Err(fail(
                checklist,
                vec![issue(
                    "assetMismatch",
                    wording::ASSET_MISSING,
                    Some(format!(
                        "assets/{hash}.{} does not match its hash",
                        asset.extension
                    )),
                    None,
                )],
            ));
        }
        insert(
            &mut files,
            format!("assets/{hash}.{}", asset.extension),
            bytes,
            limit,
        )?;
    }
    // Fonts: the sanitized document carries the EFFECTIVE mapping after fallback.
    let mut document = sources.document.for_runtime();
    let fallback = fonts::fallback();
    let mut font_status = ChecklistStatus::Pass;
    let mut remap: BTreeMap<String, FontRecord> = BTreeMap::new();
    for hash in used_font_hashes(sources.document) {
        let claimed = sources
            .document
            .fonts
            .iter()
            .find(|f| f.hash == hash)
            .expect("validate() guarantees the record");
        let resolved = fonts::bundled_by_hash(&hash)
            .map(ResolvedFont::from)
            .or_else(|| (sources.font)(&hash));
        let allowed = resolved
            .as_ref()
            .filter(|r| {
                r.record.embedding.verdict == EmbeddingVerdict::Allowed
                    && hex_sha256(&r.bytes) == hash
            })
            .cloned();
        match allowed {
            Some(font) => {
                insert(
                    &mut files,
                    format!("fonts/{hash}.{}", extension_str(font.record.extension)),
                    font.bytes,
                    limit,
                )?;
                if let Some(licence) = font.licence {
                    insert(
                        &mut files,
                        format!("fonts/{hash}.LICENSE.txt"),
                        licence,
                        limit,
                    )?;
                }
                remap.insert(hash, font.record);
            }
            None => {
                let reason = wording::FONT_FALLBACK.replace("{family}", &claimed.family);
                let technical = resolved
                    .as_ref()
                    .map(|r| r.record.embedding.reason.clone())
                    .unwrap_or_else(|| "font bytes are not available".into());
                let Some(fallback) = fallback else {
                    checklist.font_embedding = ChecklistStatus::Fail;
                    return Err(fail(
                        checklist,
                        vec![issue(
                            "fontMissing",
                            wording::FONT_MISSING,
                            Some(technical),
                            None,
                        )],
                    ));
                };
                if !sources.allow_font_fallback {
                    checklist.font_embedding = ChecklistStatus::Fail;
                    return Err(fail(
                        checklist,
                        vec![issue("fontFallback", &reason, Some(technical), None)],
                    ));
                }
                font_status = ChecklistStatus::Warning;
                issues.push(issue("fontFallback", &reason, Some(technical), None));
                let font = ResolvedFont::from(fallback);
                insert(
                    &mut files,
                    format!(
                        "fonts/{}.{}",
                        font.record.hash,
                        extension_str(font.record.extension)
                    ),
                    font.bytes,
                    limit,
                )?;
                if let Some(licence) = font.licence {
                    insert(
                        &mut files,
                        format!("fonts/{}.LICENSE.txt", font.record.hash),
                        licence,
                        limit,
                    )?;
                }
                remap.insert(hash, font.record);
            }
        }
    }
    checklist.font_embedding = font_status;
    for element in &mut document.elements {
        let style = match element {
            Element::Text(e) => &mut e.properties.style,
            Element::Clock(e) => &mut e.properties.style,
            _ => continue,
        };
        if let Some(record) = remap.get(&style.font.hash) {
            style.font.hash = record.hash.clone();
            style.font.family = record.family.clone();
        }
    }
    // The portable record list is exactly the effective fonts, in first-use order.
    let mut effective: Vec<FontRecord> = Vec::new();
    for hash in used_font_hashes(&document) {
        let record = remap
            .values()
            .find(|r| r.hash == hash)
            .expect("remapped")
            .clone();
        if !effective.iter().any(|f| f.hash == record.hash) {
            effective.push(record);
        }
    }
    document.fonts = effective;
    if document.validate().is_err() {
        checklist.manifest_valid = ChecklistStatus::Fail;
        return Err(fail(
            checklist,
            vec![issue(
                "documentInvalid",
                wording::DOCUMENT_INVALID,
                Some("the sanitized document does not validate after font mapping".into()),
                None,
            )],
        ));
    }
    let document_json = serde_json::to_string(&document).expect("Document serializes");
    let document_hash = hex_sha256(document_json.as_bytes());
    insert(
        &mut files,
        DOCUMENT_FILE.into(),
        document_json.clone().into_bytes(),
        limit,
    )?;
    insert(
        &mut files,
        MAIN_FILE.into(),
        sources
            .runtime
            .graphic_module(&document_json, &document_hash)
            .into_bytes(),
        limit,
    )?;
    let mut manifest = manifest(&document, sources.revision, &document_hash);
    if limit.is_none() {
        insert(
            &mut files,
            THUMBNAIL_FILE.into(),
            sources.thumbnail_png.to_vec(),
            limit,
        )?;
    } else {
        manifest["thumbnails"] = json!([]);
    }
    insert(
        &mut files,
        MANIFEST_FILE.into(),
        serde_json::to_vec_pretty(&manifest).expect("manifest serializes"),
        limit,
    )?;
    // No external dependencies, including the runtime bytes R shipped.
    let external = scan_external(&files);
    if !external.is_empty() {
        checklist.no_external_dependencies = ChecklistStatus::Fail;
        return Err(fail(checklist, external));
    }
    checklist.no_external_dependencies = ChecklistStatus::Pass;
    // Manifest validity against the OFFICIAL vendored schema is decided by the library at
    // publish time (`validate_manifest`), the only OGraf validator in the engine.
    Ok(Built {
        files,
        manifest,
        document_hash,
        checklist,
        issues,
    })
}

/// Every reference form that could leave the package. Fails closed: a hit is an error, not a
/// warning. Prose inside string content is not a reference; a scheme right after a quote is.
pub fn scan_external(files: &BTreeMap<String, Vec<u8>>) -> Vec<Issue> {
    let mut found = Vec::new();
    let mut hit = |path: &str, what: &str, line: usize| {
        found.push(issue(
            "externalDependency",
            wording::EXTERNAL_FOUND,
            Some(format!("{path}:{line}: {what}")),
            None,
        ));
    };
    for (path, bytes) in files {
        let lower = path.to_ascii_lowercase();
        let text_like = [
            ".mjs", ".js", ".cjs", ".json", ".html", ".htm", ".css", ".svg", ".txt",
        ]
        .iter()
        .any(|ext| lower.ends_with(ext));
        if !text_like {
            continue;
        }
        let Ok(text) = std::str::from_utf8(bytes) else {
            hit(path, "text file is not UTF-8", 0);
            continue;
        };
        if lower.ends_with(".json") {
            if let Ok(value) = serde_json::from_str::<Value>(text) {
                scan_json(path, &value, path.ends_with(MANIFEST_FILE), &mut hit);
            } else {
                hit(path, "invalid JSON", 0);
            }
            continue;
        }
        if lower.ends_with(".txt") {
            continue; // Licence notices are prose, never loaded.
        }
        for (index, line) in text.lines().enumerate() {
            let number = index + 1;
            for token in external_tokens(line, &lower) {
                hit(path, token, number);
            }
        }
    }
    found
}

/// Quote-prefixed absolute/protocol-relative/file URLs, module imports, network APIs and
/// CSS/HTML loaders. Returns the matched descriptions for one line.
fn external_tokens(line: &str, lower_path: &str) -> Vec<&'static str> {
    let mut tokens = Vec::new();
    let quoted = |needle: &str| -> bool {
        ['"', '\'', '`', '(']
            .iter()
            .any(|q| line.contains(&format!("{q}{needle}")))
            || line.contains(&format!("={needle}"))
    };
    for (needle, what) in [
        ("http://", "http URL"),
        ("https://", "https URL"),
        ("ws://", "websocket URL"),
        ("wss://", "websocket URL"),
        ("file:", "file URL"),
        ("ftp://", "ftp URL"),
        ("//", "protocol-relative URL"),
    ] {
        if quoted(needle) {
            tokens.push(what);
        }
    }
    let script = lower_path.ends_with(".mjs")
        || lower_path.ends_with(".js")
        || lower_path.ends_with(".cjs")
        || lower_path.ends_with(".html")
        || lower_path.ends_with(".htm")
        || lower_path.ends_with(".svg");
    if script {
        // Same conservative shape as the runtime build's standalone assertion (A0).
        let bytes = line.as_bytes();
        let mut from = 0;
        while let Some(at) = line[from..].find("import") {
            let start = from + at;
            let end = start + "import".len();
            let boundary = start == 0
                || !(bytes[start - 1].is_ascii_alphanumeric()
                    || bytes[start - 1] == b'_'
                    || bytes[start - 1] == b'$'
                    || bytes[start - 1] == b'.');
            let rest = line[end..].trim_start();
            if boundary && rest.starts_with(['(', '"', '\'', '{', '*']) {
                tokens.push("module import");
                break;
            }
            from = end;
        }
        if line.contains("export")
            && line.contains(" from ")
            && (line.contains("export *") || line.contains("export {"))
        {
            tokens.push("module re-export");
        }
        for (needle, what) in [
            ("fetch(", "fetch call"),
            ("XMLHttpRequest", "XMLHttpRequest"),
            ("WebSocket(", "WebSocket"),
            ("EventSource(", "EventSource"),
            ("importScripts(", "importScripts"),
            ("sendBeacon(", "sendBeacon"),
            ("new Worker(", "Worker"),
            ("SharedWorker(", "SharedWorker"),
            ("serviceWorker", "service worker"),
            ("<script", "script element"),
            ("<link", "link element"),
            ("createElement(\"script\")", "script element"),
            ("createElement('script')", "script element"),
            ("createElement(\"link\")", "link element"),
            ("createElement('link')", "link element"),
            ("sourceMappingURL=", "source map URL"),
        ] {
            if line.contains(needle) {
                tokens.push(what);
            }
        }
    }
    if lower_path.ends_with(".css")
        || lower_path.ends_with(".svg")
        || lower_path.ends_with(".html")
        || lower_path.ends_with(".htm")
    {
        if line.contains("@import") {
            tokens.push("CSS @import");
        }
        if let Some(at) = line.find("url(") {
            let arg = line[at + 4..].trim_start_matches(['"', '\'', ' ']);
            if !(arg.starts_with("./") || arg.starts_with("../") || arg.starts_with('#')) {
                tokens.push("CSS url() outside the package");
            }
        }
        for attribute in ["src=", "href=", "poster=", "srcset=", "xlink:href="] {
            if let Some(at) = line.find(attribute) {
                let arg = line[at + attribute.len()..].trim_start_matches(['"', '\'']);
                if !(arg.starts_with("./") || arg.starts_with("../") || arg.starts_with('#')) {
                    tokens.push("element reference outside the package");
                }
            }
        }
    }
    tokens
}

/// JSON references: the manifest's `main`/thumbnail files must be in-package relative paths;
/// `$schema` is the one URL the OGraf manifest carries; `$ref`s are left to the library's
/// offline resolver. Other JSON (the sidecar) carries hashes, so only reference-shaped keys
/// are checked, never field text.
fn scan_json(
    path: &str,
    value: &Value,
    is_manifest: bool,
    hit: &mut impl FnMut(&str, &str, usize),
) {
    fn walk(
        path: &str,
        value: &Value,
        pointer: &str,
        is_manifest: bool,
        hit: &mut impl FnMut(&str, &str, usize),
    ) {
        match value {
            Value::Object(map) => {
                for (key, v) in map {
                    let next = format!("{pointer}/{key}");
                    let is_schema_const = is_manifest && pointer.is_empty() && key == "$schema";
                    if is_schema_const {
                        if v != MANIFEST_SCHEMA {
                            hit(path, "manifest $schema is not the OGraf v1 schema URL", 0);
                        }
                        continue;
                    }
                    let reference_key = matches!(
                        key.as_str(),
                        "$ref"
                            | "$dynamicRef"
                            | "$recursiveRef"
                            | "$schema"
                            | "$id"
                            | "main"
                            | "file"
                            | "url"
                            | "src"
                            | "href"
                    );
                    if reference_key
                        && let Some(s) = v.as_str()
                        && (s.contains("://")
                            || s.starts_with("//")
                            || s.starts_with("file:")
                            || s.starts_with('/')
                            || s.contains(".."))
                    {
                        hit(path, &format!("{next}: reference outside the package"), 0);
                    }
                    walk(path, v, &next, is_manifest, hit);
                }
            }
            Value::Array(values) => {
                for (i, v) in values.iter().enumerate() {
                    walk(path, v, &format!("{pointer}/{i}"), is_manifest, hit);
                }
            }
            _ => {}
        }
    }
    walk(path, value, "", is_manifest, hit);
}

/// Write the built files under `staging` (a fresh directory outside the library root) and
/// publish them through the library's own importer: the OFFICIAL vendored schema check,
/// reference checks and content hashing happen there, once, for exports and imports alike.
pub fn publish(built: &Built, staging: &Path, library: &Library) -> anyhow::Result<PackageVersion> {
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = staging.join(format!("export-{}", crate::new_token()));
    std::fs::create_dir_all(&dir)?;
    let _cleanup = Cleanup(dir.clone());
    for (path, bytes) in &built.files {
        let target = dir.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = std::fs::File::create_new(&target)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    library.import_folder(&dir)
}

/// The inventory of an own-export version, derived from its sidecar (ADR 0147 §2): every path
/// the builder writes and nothing else. `None` when the version is not an own export.
pub fn inventory(
    library: &Library,
    version: &PackageVersion,
) -> anyhow::Result<Option<Vec<String>>> {
    let marker = &version.manifest[DESIGNED_MARKER];
    if marker["formatVersion"] != 1 || marker["documentFile"] != DOCUMENT_FILE {
        return Ok(None);
    }
    let sidecar = library.read_asset(&version.content_hash, DOCUMENT_FILE)?;
    if hex_sha256(&sidecar) != marker["documentHash"] {
        return Ok(None);
    }
    let document = crate::designed::parse_document(&sidecar)?;
    let mut paths = vec![
        version.manifest_path.clone(),
        MAIN_FILE.to_string(),
        DOCUMENT_FILE.to_string(),
        THUMBNAIL_FILE.to_string(),
    ];
    for (hash, asset) in &document.assets {
        paths.push(format!("assets/{hash}.{}", asset.extension));
    }
    for font in &document.fonts {
        paths.push(format!(
            "fonts/{}.{}",
            font.hash,
            extension_str(font.extension)
        ));
        let licence = format!("fonts/{}.LICENSE.txt", font.hash);
        if library.read_asset(&version.content_hash, &licence).is_ok() {
            paths.push(licence);
        }
    }
    paths.sort();
    paths.dedup();
    Ok(Some(paths))
}

/// Deterministic stored/deflated ZIP of a published own-export version: sorted paths, fixed
/// timestamp, no extra fields; the same version always yields the same bytes.
pub fn zip_version(library: &Library, version: &PackageVersion) -> anyhow::Result<Vec<u8>> {
    let paths = inventory(library, version)?
        .ok_or_else(|| anyhow::anyhow!("version is not a Designed export"))?;
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buffer);
        let text = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default())
            .unix_permissions(0o644);
        // Media and fonts are already compressed: store them, so the archive never trips the
        // importer's compression-ratio guard and stays byte-deterministic.
        let stored = text.compression_method(zip::CompressionMethod::Stored);
        for path in paths {
            let bytes = library.read_asset(&version.content_hash, &path)?;
            let lower = path.to_ascii_lowercase();
            let media = [
                ".png", ".jpg", ".jpeg", ".webp", ".gif", ".woff2", ".ttf", ".otf",
            ]
            .iter()
            .any(|ext| lower.ends_with(ext));
            zip.start_file(path, if media { stored } else { text })?;
            zip.write_all(&bytes)?;
        }
        zip.finish()?;
    }
    Ok(buffer.into_inner())
}

#[cfg(test)]
mod tests;
