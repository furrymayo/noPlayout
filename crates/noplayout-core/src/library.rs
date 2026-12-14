//! Offline OGraf package ingestion and immutable content-addressed assets (E-024).
//!
//! Imports are snapshots: copy into a private staging directory, validate there, hash sorted
//! paths and bytes, then publish with a same-filesystem rename. Never serve staging files.
//! Library storage is engine-owned; callers must not mutate it or source folders during import.

#[path = "library_editor.rs"]
mod editor_adapter;

use anyhow::{Context, Result, bail, ensure};
use jsonschema::{Retrieve, Uri};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use uuid::Uuid;

pub const MANIFEST_SCHEMA: &str =
    "https://ograf.ebu.io/v1/specification/json-schemas/graphics/schema.json";
const SCHEMA_PREFIX: &str = "https://ograf.ebu.io/v1/specification/json-schemas/";
const MAX_FILES: usize = 10_000;
const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

macro_rules! schema {
    ($path:literal) => {
        (
            $path,
            include_str!(concat!(
                "../../../third_party/ograf/v1/specification/json-schemas/",
                $path
            )),
        )
    };
}
const SCHEMAS: &[(&str, &str)] = &[
    schema!("graphics/schema.json"),
    schema!("gdd/basic-types.json"),
    schema!("gdd/gdd-types.json"),
    schema!("gdd/object.json"),
    schema!("gdd/playout-options.json"),
    schema!("lib/action.json"),
    schema!("lib/constraints/boolean.json"),
    schema!("lib/constraints/number.json"),
    schema!("lib/constraints/string.json"),
];

fn url_path(path: &str) -> String {
    let mut result = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            result.push(char::from(byte));
        } else {
            use std::fmt::Write;
            write!(result, "%{byte:02X}").expect("writing a string cannot fail");
        }
    }
    result
}

/// The library index (`<root>/index.json`, M4-E, ADR 0125 §6): the stable graphic id each
/// manifest `id` was given at its first import, and the versions (content hashes) imported
/// for it, newest last. The OGraf Server API's `graphicId`, `GET /api/v1/library` and the show
/// model's `graphic.id` (ADR 0117) all use the stable id; a version is still addressed by hash.
/// The manifest `id` IS the graphic's identity: a re-import with the same `id` is a new version
/// of the same graphic (ADR 0126 §5). The index is held in memory (loaded at `open`, reconciled
/// against the version directories by imports, deletes and `rescan`), so reads never scan a
/// directory (R-E finding 5).
pub const INDEX_FILE: &str = "index.json";
/// Beside each version's files: the graphic id the version belongs to, so a rebuilt index
/// keeps the ids saved shows refer to (R-E finding 10). Not part of the content hash.
pub const GRAPHIC_ID_FILE: &str = ".graphic-id";

#[derive(Debug, Clone)]
pub struct Library {
    root: PathBuf,
    /// The index in memory; readers take the read lock briefly and never do I/O under it.
    index: Arc<RwLock<IndexFile>>,
    /// Serializes index writers (imports, deletes, rescans) across clones; held across the
    /// directory scan and the index write, never by a reader.
    writers: Arc<Mutex<()>>,
    /// Directory scans of the library root so far (tests assert reads do none).
    scans: Arc<AtomicUsize>,
    /// Serializes editor metadata operations without holding an index lock across async work.
    pub(crate) editor_writes: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexFile {
    schema_version: u32,
    /// Stable graphic id → its manifest id and versions.
    graphics: BTreeMap<Uuid, IndexGraphic>,
}

impl IndexFile {
    fn graphic_of(&self, hash: &str) -> Option<Uuid> {
        self.graphics
            .iter()
            .find(|(_, g)| g.versions.iter().any(|v| v.hash == hash))
            .map(|(id, _)| *id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct IndexGraphic {
    manifest_id: String,
    /// Oldest first; the last entry is the current version.
    versions: Vec<VersionEntry>,
}

/// One imported version of a graphic.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VersionEntry {
    pub hash: String,
    pub imported_at_utc_ms: u64,
    /// Set when an editor Save published this version (ADR 0146 §4, ADR 0159): rundown items
    /// re-pin to a graphic's newest *publication*, never to a plain import (D3). Persisted in
    /// the index so a show opened after an engine restart still finds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at_utc_ms: Option<u64>,
}

/// One graphic of the library as `GET /api/v1/library` and `/ograf/v1/graphics` list it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GraphicEntry {
    /// The library's stable id (UUIDv7, assigned at first import).
    pub id: Uuid,
    /// The manifest's `id`.
    pub manifest_id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The manifest's `thumbnails[]`, verbatim.
    pub thumbnails: Vec<Value>,
    /// The current version's content hash (the newest import).
    pub current: String,
    pub manifest_url: String,
    pub versions: Vec<VersionEntry>,
}

#[derive(Debug, Clone)]
pub struct PackageVersion {
    pub content_hash: String,
    pub manifest_path: String,
    pub manifest: Value,
}

impl PackageVersion {
    pub fn manifest_url(&self) -> String {
        format!(
            "/library/{}/{}",
            self.content_hash,
            url_path(&self.manifest_path)
        )
    }

    pub fn main_url(&self) -> String {
        let parent = Path::new(&self.manifest_path).parent().unwrap();
        let main = self.manifest["main"].as_str().expect("validated main");
        format!(
            "/library/{}/{}",
            self.content_hash,
            url_path(&parent.join(main).to_string_lossy().replace('\\', "/"))
        )
    }
}

impl Library {
    /// `root` is engine-owned storage, not the folder being imported. Loads the index and
    /// reconciles it with the version directories once (the explicit startup rescan).
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        ensure!(
            !fs::symlink_metadata(&root)?.file_type().is_symlink(),
            "library root is a symlink"
        );
        let library = Self {
            root: root.canonicalize()?,
            index: Arc::new(RwLock::new(IndexFile::default())),
            writers: Arc::new(Mutex::new(())),
            scans: Arc::new(AtomicUsize::new(0)),
            editor_writes: Arc::default(),
        };
        let stored = library.read_index_file()?;
        *library.index_write() = stored;
        library.rescan()?;
        Ok(library)
    }

    // ---- the index (M4-E) ----

    fn index_read(&self) -> std::sync::RwLockReadGuard<'_, IndexFile> {
        self.index.read().unwrap_or_else(|p| p.into_inner())
    }
    fn index_write(&self) -> std::sync::RwLockWriteGuard<'_, IndexFile> {
        self.index.write().unwrap_or_else(|p| p.into_inner())
    }

    /// Directory scans of the library root so far (one per `open`, import, delete, `rescan`).
    pub fn index_scans(&self) -> usize {
        self.scans.load(Ordering::Relaxed)
    }

    /// Every graphic with a current version, by manifest id then name. Reads the index in
    /// memory; the current manifests are read from disk outside the lock.
    pub fn graphics(&self) -> Result<Vec<GraphicEntry>> {
        let graphics: Vec<(Uuid, IndexGraphic)> = self
            .index_read()
            .graphics
            .iter()
            .map(|(id, g)| (*id, g.clone()))
            .collect();
        let mut out = Vec::new();
        for (id, g) in &graphics {
            if let Some(entry) = self.entry(*id, g)? {
                out.push(entry);
            }
        }
        out.sort_by(|a, b| a.manifest_id.cmp(&b.manifest_id).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    /// One graphic by its stable id; `None` when the library has none with that id.
    pub fn graphic(&self, id: Uuid) -> Result<Option<GraphicEntry>> {
        let g = self.index_read().graphics.get(&id).cloned();
        match g {
            Some(g) => self.entry(id, &g),
            None => Ok(None),
        }
    }

    /// The current version's hash of a graphic, from the index in memory (no disk read): what
    /// the playout actor resolves an OGraf `graphicId` through.
    pub fn current_version_of(&self, id: Uuid) -> Option<String> {
        self.index_read()
            .graphics
            .get(&id)
            .and_then(|g| g.versions.last())
            .map(|v| v.hash.clone())
    }

    /// The editor's newest publication of graphic `id` (ADR 0146 §4): the version with the
    /// latest `published_at_utc_ms`, or `None` when every version is a plain import. Read from
    /// the index in memory, which is the persisted index: an engine restart changes nothing.
    pub fn newest_publication_of(&self, id: Uuid) -> Option<String> {
        self.index_read()
            .graphics
            .get(&id)?
            .versions
            .iter()
            .filter_map(|v| {
                v.published_at_utc_ms
                    .map(|at| (at, v.imported_at_utc_ms, v))
            })
            .max_by_key(|(at, imported, _)| (*at, *imported))
            .map(|(_, _, v)| v.hash.clone())
    }

    /// Record that an editor Save published `hash` (idempotent). The version must already be
    /// in the library; written through the same index write path as an import.
    pub fn mark_publication(&self, hash: &str) -> Result<()> {
        let _writer = self.writers.lock().unwrap_or_else(|p| p.into_inner());
        let mut index = self.index_read().clone();
        let now = crate::outputs::utc_ms();
        let entry = index
            .graphics
            .values_mut()
            .flat_map(|g| g.versions.iter_mut())
            .find(|v| v.hash == hash)
            .ok_or_else(|| anyhow::anyhow!("version {hash} is not in the library"))?;
        if entry.published_at_utc_ms.is_none() {
            entry.published_at_utc_ms = Some(now);
        }
        self.save_index(&index)?;
        *self.index_write() = index;
        Ok(())
    }

    /// The stable graphic id a version belongs to.
    pub fn graphic_id_of(&self, hash: &str) -> Result<Option<Uuid>> {
        Ok(self.index_read().graphic_of(hash))
    }

    /// Every version's hash → its graphic id, read from the index once (for a request that
    /// looks several instances up).
    pub fn version_graphic_ids(&self) -> BTreeMap<String, Uuid> {
        let index = self.index_read();
        index
            .graphics
            .iter()
            .flat_map(|(id, g)| g.versions.iter().map(move |v| (v.hash.clone(), *id)))
            .collect()
    }

    /// Remove a graphic and every one of its versions from storage. `Ok(false)` when there was
    /// no such graphic. The caller checks `graphic_in_use` first (409 while in use).
    pub fn delete_graphic(&self, id: Uuid) -> Result<bool> {
        let _writer = self.writers.lock().unwrap_or_else(|p| p.into_inner());
        let mut index = self.index_read().clone();
        let Some(g) = index.graphics.remove(&id) else {
            return Ok(false);
        };
        for v in &g.versions {
            if valid_hash(&v.hash) {
                let dir = self.root.join(&v.hash);
                if dir.is_dir() {
                    fs::remove_dir_all(&dir)
                        .with_context(|| format!("removing version {}", v.hash))?;
                }
            }
        }
        self.reconcile(&mut index)?;
        self.save_index(&index)?;
        *self.index_write() = index;
        Ok(true)
    }

    /// Reconcile the index in memory with the version directories on disk and write it back
    /// when anything changed. `open` does this once; imports and deletes do it as part of
    /// their own write.
    pub fn rescan(&self) -> Result<()> {
        let _writer = self.writers.lock().unwrap_or_else(|p| p.into_inner());
        let mut index = self.index_read().clone();
        if self.reconcile(&mut index)? {
            self.save_index(&index)?;
        }
        *self.index_write() = index;
        Ok(())
    }

    fn entry(&self, id: Uuid, g: &IndexGraphic) -> Result<Option<GraphicEntry>> {
        let Some(current) = g.versions.last() else {
            return Ok(None);
        };
        let version = match self.version(&current.hash) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(graphic = %id, hash = %current.hash, error = %e, "library index names a version that cannot be read");
                return Ok(None);
            }
        };
        let m = &version.manifest;
        Ok(Some(GraphicEntry {
            id,
            manifest_id: g.manifest_id.clone(),
            name: m["name"]
                .as_str()
                .or(m["id"].as_str())
                .unwrap_or_default()
                .to_owned(),
            description: m["description"].as_str().map(str::to_owned),
            thumbnails: m["thumbnails"].as_array().cloned().unwrap_or_default(),
            current: current.hash.clone(),
            manifest_url: version.manifest_url(),
            versions: g.versions.clone(),
        }))
    }

    /// `index.json` as stored (an unreadable or missing file is an empty index to rebuild).
    fn read_index_file(&self) -> Result<IndexFile> {
        let path = self.root.join(INDEX_FILE);
        let mut index: IndexFile = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "library index unreadable; rebuilding it");
                IndexFile::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => IndexFile::default(),
            Err(e) => return Err(e.into()),
        };
        index.schema_version = 1;
        Ok(index)
    }

    /// One directory scan: a version the index does not know joins the graphic with its
    /// manifest id, under the id its `.graphic-id` sidecar names when that graphic is new to
    /// the index; a version whose directory is gone leaves. `true` when anything changed.
    /// Callers hold `writers`.
    fn reconcile(&self, index: &mut IndexFile) -> Result<bool> {
        self.scans.fetch_add(1, Ordering::Relaxed);
        let mut changed = false;
        let on_disk: std::collections::BTreeSet<String> = fs::read_dir(&self.root)?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .filter(|n| valid_hash(n))
            .collect();
        for g in index.graphics.values_mut() {
            let before = g.versions.len();
            g.versions.retain(|v| on_disk.contains(&v.hash));
            changed |= g.versions.len() != before;
        }
        let before = index.graphics.len();
        index.graphics.retain(|_, g| !g.versions.is_empty());
        changed |= index.graphics.len() != before;
        for hash in &on_disk {
            if index.graphic_of(hash).is_some() {
                continue;
            }
            let Ok(version) = self.version(hash) else {
                continue;
            };
            let Some(manifest_id) = version.manifest["id"].as_str() else {
                continue;
            };
            let imported_at = fs::metadata(self.root.join(hash))
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
                .unwrap_or(0);
            let id = record(
                index,
                manifest_id,
                hash,
                imported_at,
                self.read_graphic_id(hash),
            );
            self.write_graphic_id(hash, id);
            changed = true;
        }
        Ok(changed)
    }

    fn save_index(&self, index: &IndexFile) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(index)?;
        crate::settings::fs::atomic_write(
            &crate::settings::fs::RealFs,
            &self.root.join(INDEX_FILE),
            &bytes,
        )
        .map_err(|e| anyhow::anyhow!("writing the library index: {}", e.source))
    }

    /// The graphic id a version directory names in its sidecar, if any.
    fn read_graphic_id(&self, hash: &str) -> Option<Uuid> {
        let text = fs::read_to_string(self.root.join(hash).join(GRAPHIC_ID_FILE)).ok()?;
        Uuid::parse_str(text.trim()).ok()
    }

    /// Write the sidecar once; an existing one is left alone (it was written with the same id
    /// when the version was first indexed).
    fn write_graphic_id(&self, hash: &str, id: Uuid) {
        let path = self.root.join(hash).join(GRAPHIC_ID_FILE);
        match fs::File::create_new(&path) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(id.to_string().as_bytes()) {
                    tracing::warn!(hash, error = %e, "cannot write the version's graphic id");
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => tracing::warn!(hash, error = %e, "cannot write the version's graphic id"),
        }
    }

    /// Record a just-published version under its manifest id (idempotent for a re-import),
    /// reconciling the index with the directories in the same write.
    fn index_version(&self, manifest_id: &str, hash: &str) -> Result<()> {
        let _writer = self.writers.lock().unwrap_or_else(|p| p.into_inner());
        let mut index = self.index_read().clone();
        let id = match index.graphic_of(hash) {
            Some(id) => id,
            None => record(
                &mut index,
                manifest_id,
                hash,
                crate::outputs::utc_ms(),
                self.read_graphic_id(hash),
            ),
        };
        self.write_graphic_id(hash, id);
        self.reconcile(&mut index)?;
        self.save_index(&index)?;
        *self.index_write() = index;
        Ok(())
    }

    pub fn import_folder(&self, source: &Path) -> Result<PackageVersion> {
        ensure!(
            fs::symlink_metadata(source)?.file_type().is_dir(),
            "package must be a folder, not a link"
        );
        let source = source.canonicalize()?;
        ensure!(
            !self.root.starts_with(&source),
            "source contains library storage"
        );
        let stage = self.stage()?;
        let mut budget = Budget::default();
        copy_folder(&source, &source, &stage.0, &mut budget)?;
        // ADR 0065: import one graphic from a collection, capturing ONLY the named immediate
        // parent sidecar. No sibling assets, ancestor search, or links; local takes precedence.
        let name = crate::recovery::SIDECAR;
        if !stage.0.join(name).exists()
            && let Some(parent) = source.parent()
        {
            let path = parent.join(name);
            match fs::symlink_metadata(&path) {
                Ok(meta) => {
                    ensure!(
                        meta.file_type().is_file(),
                        "parent recovery sidecar is not a regular file"
                    );
                    budget.entry()?;
                    budget.path(name)?;
                    budget.bytes(meta.len())?;
                    let bytes = read_limited(&path)?;
                    ensure!(
                        bytes.len() as u64 == meta.len(),
                        "parent sidecar changed during import"
                    );
                    fs::File::create_new(stage.0.join(name))?.write_all(&bytes)?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        self.publish(&stage)
    }

    /// Stored/deflated ZIPs only. Header limits are checked before extraction; actual decoded
    /// lengths and CRCs are checked while reading. No links, aliases or overwrites.
    pub fn import_zip(&self, source: &Path) -> Result<PackageVersion> {
        let file = fs::File::open(source)?;
        ensure!(
            file.metadata()?.len() <= MAX_TOTAL_BYTES,
            "zip exceeds compressed size limit"
        );
        let mut archive = zip::ZipArchive::new(file).context("invalid zip archive")?;
        ensure!(archive.len() <= MAX_FILES, "zip exceeds entry limit");
        archive
            .validate_header_consistency()
            .context("zip header consistency check failed")?;
        let stage = self.stage()?;
        let mut budget = Budget::default();
        let mut names = std::collections::BTreeSet::new();
        // Complete preflight: a bad late entry must not leave partially published content.
        for index in 0..archive.len() {
            let entry = archive.by_index(index)?;
            budget.entry()?;
            ensure!(
                !entry.encrypted() && !entry.is_symlink(),
                "encrypted zip entries and links are not allowed"
            );
            let raw = entry.name()?;
            let raw = raw.trim_end_matches('/');
            ensure!(!raw.split('/').any(|p| p == "."), "zip path alias");
            safe_relative(raw)?;
            budget.path(raw)?;
            ensure!(entry.enclosed_name().is_some(), "zip path escapes package");
            ensure!(
                names.insert(raw.to_lowercase()),
                "duplicate or case-colliding zip path"
            );
            let kind = entry.unix_mode().unwrap_or(0) & 0o170000;
            ensure!(
                kind == 0 || kind == 0o100000 || (kind == 0o040000 && entry.is_dir()),
                "zip special files are not allowed"
            );
            if !entry.is_dir() {
                budget.bytes(entry.size())?;
                ensure!(
                    entry.size() <= entry.compressed_size().max(1).saturating_mul(200),
                    "zip compression ratio exceeds limit"
                );
            }
        }
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index)?;
            let enclosed = entry.enclosed_name().context("zip path escapes package")?;
            let destination = stage.0.join(enclosed);
            if entry.is_dir() {
                fs::create_dir_all(destination)?;
            } else {
                fs::create_dir_all(destination.parent().unwrap())?;
                let size = entry.size();
                let mut data = Vec::new();
                (&mut entry).take(size + 1).read_to_end(&mut data)?;
                ensure!(
                    data.len() as u64 == size,
                    "zip decoded size differs from declared size"
                );
                fs::File::create_new(destination)?.write_all(&data)?;
            }
        }
        self.publish(&stage)
    }

    /// A published version by content hash: its one manifest, read and parsed. The playout
    /// engine resolves a rundown item's `graphic.versionHash` through this (ADR 0123 §6); the
    /// stable graphic id ↔ versions index is [`Library::graphics`] (M4-E).
    pub fn version(&self, hash: &str) -> Result<PackageVersion> {
        ensure!(valid_hash(hash), "invalid content hash");
        let root = self.root.join(hash);
        ensure!(
            fs::symlink_metadata(&root)?.is_dir(),
            "version is not a regular directory"
        );
        let files = inventory(&root)?;
        let mut manifests = files.keys().filter(|p| p.ends_with(".ograf.json"));
        let manifest_path = manifests.next().context("version has no manifest")?.clone();
        ensure!(manifests.next().is_none(), "version has multiple manifests");
        let manifest: Value = serde_json::from_slice(&self.read_asset(hash, &manifest_path)?)
            .context("manifest is not valid JSON")?;
        Ok(PackageVersion {
            content_hash: hash.to_owned(),
            manifest_path,
            manifest,
        })
    }

    /// A compiled validator for one of a version's schemas (a custom action's payload schema),
    /// resolving `$ref`s inside that package only, offline (ADR 0024).
    pub fn schema_validator(
        &self,
        version: &PackageVersion,
        schema: &Value,
    ) -> Result<jsonschema::Validator> {
        ensure!(valid_hash(&version.content_hash), "invalid content hash");
        compile_package_schema(
            &self.root.join(&version.content_hash),
            &version.manifest_path,
            schema,
        )
    }

    /// Read a regular asset only from a published version; no directory index or fallback.
    pub fn read_asset(&self, hash: &str, asset: &str) -> Result<Vec<u8>> {
        ensure!(valid_hash(hash), "invalid content hash");
        let version_root = self.root.join(hash);
        ensure!(
            fs::symlink_metadata(&version_root)?.is_dir(),
            "version is not a regular directory"
        );
        let path = contained_file(&version_root, asset)?;
        read_limited(&path)
    }

    /// Resolve only a published local Library manifest. Unknown URLs are conservative; never
    /// fetch arbitrary URLs or perform self-HTTP. Known versions with invalid metadata fail.
    pub fn resolve_recovery(&self, url: &str) -> Result<crate::recovery::ResolvedDeclaration> {
        let Some(rest) = url.strip_prefix("/library/") else {
            return Ok(Default::default());
        };
        let Some((hash, encoded)) = rest.split_once('/') else {
            return Ok(Default::default());
        };
        if hash.len() != 64
            || !hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || !self.root.join(hash).is_dir()
        {
            return Ok(Default::default());
        }
        let mut path = Vec::new();
        let mut bytes = encoded.bytes();
        while let Some(b) = bytes.next() {
            if b == b'%' {
                let hex = [
                    bytes.next().context("bad URL escape")?,
                    bytes.next().context("bad URL escape")?,
                ];
                path.push(u8::from_str_radix(std::str::from_utf8(&hex)?, 16)?);
            } else {
                path.push(b);
            }
        }
        let path = String::from_utf8(path)?;
        ensure!(
            path.ends_with(".ograf.json"),
            "recovery URL must name a manifest"
        );
        let manifest: Value = serde_json::from_slice(&self.read_asset(hash, &path)?)?;
        resolve_declaration(&self.root.join(hash), &path, &manifest)
    }

    /// Bounded immutable inventory for editor transfers; excludes the library's id sidecar.
    pub fn editor_inventory(&self, hash: &str) -> Result<BTreeMap<String, Vec<u8>>> {
        self.version(hash)?;
        let root = self
            .resolve_editor_location(&format!("library-{hash}"))?
            .context("version is outside library storage")?;
        let files = inventory(&root)?;
        let mut budget = Budget::default();
        for (path, size) in &files {
            budget.entry()?;
            budget.path(path)?;
            budget.bytes(*size)?;
        }
        files
            .into_keys()
            .map(|path| {
                let bytes = self.read_asset(hash, &path)?;
                Ok((path, bytes))
            })
            .collect()
    }

    /// Stable non-path resource id lookup for a future approved native reveal bridge.
    /// Only indexed versions with a regular directory immediately inside the library qualify.
    pub fn resolve_editor_location(&self, resource_id: &str) -> Result<Option<PathBuf>> {
        let Some(hash) = resource_id
            .strip_prefix("library-")
            .filter(|h| valid_hash(h))
        else {
            return Ok(None);
        };
        if self.index_read().graphic_of(hash).is_none() {
            return Ok(None);
        }
        let path = self.root.join(hash);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return Ok(None);
        };
        if !meta.file_type().is_dir() {
            return Ok(None);
        }
        let resolved = path.canonicalize()?;
        Ok((resolved.parent() == Some(self.root.as_path())).then_some(resolved))
    }

    /// Create a new validated version, never modifying any source file. The caller owns the
    /// editor write guard and checks its revision before preparing this candidate.
    pub fn editor_copy(&self, hash: &str, manifest: Value) -> Result<PackageVersion> {
        self.editor_copy_with_files(hash, manifest, BTreeMap::new())
    }

    /// Additional content may only add files or repeat byte-identical ones. In particular,
    /// a thumbnail can never overwrite the original code, even at a colliding filename.
    pub fn editor_copy_with_files(
        &self,
        hash: &str,
        manifest: Value,
        additions: BTreeMap<String, Vec<u8>>,
    ) -> Result<PackageVersion> {
        let version = self.version(hash)?;
        let mut files = self.editor_inventory(hash)?;
        for (path, bytes) in additions {
            safe_relative(&path)?;
            ensure!(
                path != version.manifest_path,
                "cannot replace manifest with asset"
            );
            if let Some(original) = files.get(&path) {
                ensure!(original == &bytes, "cannot overwrite original package file");
            } else {
                files.insert(path, bytes);
            }
        }
        let mut budget = Budget::default();
        for (path, bytes) in &files {
            budget.entry()?;
            budget.path(path)?;
            budget.bytes(bytes.len() as u64)?;
        }
        let stage = self.stage()?;
        for (path, bytes) in files {
            let target = stage.0.join(&path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let bytes = if path == version.manifest_path {
                serde_json::to_vec_pretty(&manifest)?
            } else {
                bytes
            };
            let mut file = fs::File::create_new(target)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        self.publish(&stage)
    }

    /// A place for an upload that `import_zip` will read, beside the import staging
    /// directories under the library root (same filesystem, engine-owned, never served). The
    /// guard removes the file when dropped, on every exit path (R-E finding 3).
    pub fn stage_upload(&self) -> Result<StagedUpload> {
        let path = self
            .root
            .join(format!(".upload-{}.zip", crate::new_token()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(&path).context("creating the upload file")?;
        Ok(StagedUpload(path))
    }

    fn stage(&self) -> Result<Stage> {
        // A random sibling keeps the final rename on the same filesystem; no shared staging root.
        let path = self.root.join(format!(".staging-{}", crate::new_token()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&path)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&path)?;
        Ok(Stage(path))
    }

    fn publish(&self, stage: &Stage) -> Result<PackageVersion> {
        let files = inventory(&stage.0)?;
        let manifests: Vec<_> = files
            .keys()
            .filter(|p| p.ends_with(".ograf.json"))
            .collect();
        ensure!(!manifests.is_empty(), "package has no .ograf.json manifest");
        ensure!(
            manifests.len() == 1,
            "package has multiple manifests; import each graphic folder separately"
        );
        let manifest_path = manifests[0].to_string();
        let manifest: Value = serde_json::from_slice(&read_limited(&stage.0.join(&manifest_path))?)
            .context("manifest is not valid JSON")?;
        validate_manifest(&stage.0, &manifest_path, &manifest)?;
        resolve_declaration(&stage.0, &manifest_path, &manifest)?;
        let mut hasher = Sha256::new();
        hasher.update(b"noplayout-package-v1\0");
        for (path, size) in &files {
            hasher.update((path.len() as u64).to_be_bytes());
            hasher.update(path.as_bytes());
            hasher.update(size.to_be_bytes());
            hasher.update(read_limited(&stage.0.join(path))?);
        }
        let content_hash: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let destination = self.root.join(&content_hash);
        if destination.exists() {
            ensure!(
                inventory(&destination)? == files,
                "stored version differs from its content hash"
            );
            for path in files.keys() {
                ensure!(
                    contained_file(&destination, path)?.is_file(),
                    "stored asset is not regular"
                );
                ensure!(
                    read_limited(&destination.join(path))? == read_limited(&stage.0.join(path))?,
                    "stored version content differs"
                );
            }
        } else if let Err(error) = fs::rename(&stage.0, &destination) {
            // Another importer may have published the same immutable version concurrently.
            if !destination.is_dir() {
                return Err(error.into());
            }
            ensure!(
                inventory(&destination)? == files,
                "concurrent version differs"
            );
            for path in files.keys() {
                ensure!(
                    read_limited(&contained_file(&destination, path)?)?
                        == read_limited(&stage.0.join(path))?,
                    "concurrent version content differs"
                );
            }
        }
        if let Some(id) = manifest["id"].as_str() {
            self.index_version(id, &content_hash)?;
        }
        Ok(PackageVersion {
            content_hash,
            manifest_path,
            manifest,
        })
    }
}

/// Add `hash` to the graphic with `manifest_id` (the identity, ADR 0126 §5), creating the
/// graphic when the library has none: under `preferred` (a version's sidecar id) when that id is
/// free, else a fresh stable id. The newest version goes last. Answers the graphic's id.
fn record(
    index: &mut IndexFile,
    manifest_id: &str,
    hash: &str,
    imported_at_utc_ms: u64,
    preferred: Option<Uuid>,
) -> Uuid {
    let entry = VersionEntry {
        hash: hash.to_owned(),
        imported_at_utc_ms,
        published_at_utc_ms: None,
    };
    if let Some((id, g)) = index
        .graphics
        .iter_mut()
        .find(|(_, g)| g.manifest_id == manifest_id)
    {
        g.versions.push(entry);
        g.versions.sort_by_key(|v| v.imported_at_utc_ms);
        return *id;
    }
    let id = preferred
        .filter(|p| !index.graphics.contains_key(p))
        .unwrap_or_else(Uuid::now_v7);
    index.graphics.insert(
        id,
        IndexGraphic {
            manifest_id: manifest_id.to_owned(),
            versions: vec![entry],
        },
    );
    id
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn resolve_declaration(
    root: &Path,
    manifest_path: &str,
    manifest: &Value,
) -> Result<crate::recovery::ResolvedDeclaration> {
    use crate::recovery::{Declaration, DeclarationSource, ResolvedDeclaration, SIDECAR, sidecar};
    let mut declarations = BTreeMap::new();
    // Same precedence for ZIPs with a nested single graphic: nearest sidecar, then root.
    let local = Path::new(manifest_path).parent().unwrap().join(SIDECAR);
    let relative = if root.join(&local).exists() {
        local
    } else {
        PathBuf::from(SIDECAR)
    };
    if root.join(&relative).exists() {
        let path = portable_path(&relative)?;
        declarations = sidecar(&read_limited(&contained_file(root, &path)?)?)?;
    }
    let id = manifest["id"].as_str().context("manifest id missing")?;
    let (declaration, source) = if let Some(value) = manifest.get("v_noplayout") {
        (
            Declaration::parse(value.clone())?,
            DeclarationSource::Manifest,
        )
    } else if let Some(d) = declarations.remove(id) {
        (d, DeclarationSource::Sidecar)
    } else {
        (Declaration::default(), DeclarationSource::Implicit)
    };
    Ok(ResolvedDeclaration {
        declaration,
        source,
        graphic_name: manifest["name"].as_str().unwrap_or(id).to_string(),
    })
}

struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// An uploaded package file under the library root, removed when dropped
/// ([`Library::stage_upload`]).
#[derive(Debug)]
pub struct StagedUpload(PathBuf);
impl StagedUpload {
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for StagedUpload {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[derive(Default)]
struct Budget {
    entries: usize,
    bytes: u64,
    paths: BTreeMap<String, String>,
}
impl Budget {
    fn path(&mut self, path: &str) -> Result<()> {
        let mut prefix = String::new();
        for part in path.split('/') {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            let key = prefix.to_lowercase();
            if let Some(previous) = self.paths.get(&key) {
                ensure!(previous == &prefix, "case-colliding package path");
            } else {
                self.paths.insert(key, prefix.clone());
            }
        }
        Ok(())
    }

    fn entry(&mut self) -> Result<()> {
        self.entries += 1;
        ensure!(self.entries <= MAX_FILES, "package exceeds entry limit");
        Ok(())
    }
    fn bytes(&mut self, bytes: u64) -> Result<()> {
        ensure!(bytes <= MAX_FILE_BYTES, "asset exceeds file size limit");
        self.bytes = self
            .bytes
            .checked_add(bytes)
            .context("package size overflow")?;
        ensure!(
            self.bytes <= MAX_TOTAL_BYTES,
            "package exceeds total size limit"
        );
        Ok(())
    }
}

fn copy_folder(root: &Path, source: &Path, target: &Path, budget: &mut Budget) -> Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        budget.entry()?;
        let relative = portable_path(entry.path().strip_prefix(root)?)?;
        safe_relative(&relative)?;
        budget.path(&relative)?;
        let kind = fs::symlink_metadata(entry.path())?.file_type();
        let destination = target.join(entry.file_name());
        if kind.is_dir() {
            fs::create_dir(&destination)?;
            copy_folder(root, &entry.path(), &destination, budget)?;
        } else {
            ensure!(kind.is_file(), "links and special files are not allowed");
            let data = read_limited(&entry.path())?;
            budget.bytes(data.len() as u64)?;
            fs::File::create_new(destination)?.write_all(&data)?;
        }
    }
    Ok(())
}

fn portable_path(path: &Path) -> Result<String> {
    path.components()
        .map(|p| p.as_os_str().to_str().context("non-UTF8 package path"))
        .collect::<Result<Vec<_>>>()
        .map(|parts| parts.join("/"))
}

/// Every regular file of a package by portable path and size. The version root's
/// `.graphic-id` sidecar is library metadata, not package content: never hashed or compared.
fn inventory(root: &Path) -> Result<BTreeMap<String, u64>> {
    fn walk(root: &Path, dir: &Path, files: &mut BTreeMap<String, u64>) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if dir == root && entry.file_name() == GRAPHIC_ID_FILE {
                continue;
            }
            let metadata = fs::symlink_metadata(entry.path())?;
            ensure!(
                !metadata.file_type().is_symlink(),
                "stored package contains a link"
            );
            if metadata.is_dir() {
                walk(root, &entry.path(), files)?;
            } else {
                ensure!(metadata.is_file(), "package contains a special file");
                let path = portable_path(entry.path().strip_prefix(root)?)?;
                safe_relative(&path)?;
                files.insert(path, metadata.len());
            }
        }
        Ok(())
    }
    ensure!(
        fs::symlink_metadata(root)?.is_dir(),
        "package root is not a regular directory"
    );
    let mut files = BTreeMap::new();
    walk(root, root, &mut files)?;
    Ok(files)
}

/// Conservative, platform-independent relative paths; the same package must be safe on Windows.
fn safe_relative(path: &str) -> Result<PathBuf> {
    ensure!(
        !path.is_empty() && !path.starts_with('/'),
        "asset path is not relative"
    );
    ensure!(
        path.split('/').count() <= 64,
        "asset path exceeds depth limit"
    );
    let mut result = PathBuf::new();
    for part in path.split('/') {
        if part == "." {
            continue;
        }
        ensure!(!part.is_empty() && part != "..", "asset path traversal");
        ensure!(
            !part.ends_with(['.', ' '])
                && !part
                    .chars()
                    .any(|c| c.is_control() || "\\:%?#<>\"|*".contains(c)),
            "unsafe asset path"
        );
        let stem = part.split('.').next().unwrap().to_ascii_uppercase();
        ensure!(
            ![
                "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
                "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8",
                "LPT9"
            ]
            .contains(&stem.as_str()),
            "reserved asset name"
        );
        result.push(part);
    }
    ensure!(!result.as_os_str().is_empty(), "empty asset path");
    Ok(result)
}

fn contained_file(root: &Path, relative: &str) -> Result<PathBuf> {
    let relative = safe_relative(relative)?;
    let mut path = root.to_path_buf();
    for part in relative.components() {
        path.push(part);
        ensure!(
            !fs::symlink_metadata(&path)?.file_type().is_symlink(),
            "asset contains a link"
        );
    }
    let path = path.canonicalize()?;
    ensure!(
        path.starts_with(root) && path.is_file(),
        "asset escapes package or is not a file"
    );
    Ok(path)
}

fn read_limited(path: &Path) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= MAX_FILE_BYTES,
        "asset exceeds file size limit"
    );
    Ok(data)
}

struct OfflineSchemas {
    package: Option<PathBuf>,
}
impl Retrieve for OfflineSchemas {
    fn retrieve(
        &self,
        uri: &Uri<String>,
    ) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        let uri = uri.as_str();
        if let Some(name) = uri.strip_prefix(SCHEMA_PREFIX)
            && let Some((_, bytes)) = SCHEMAS.iter().find(|(path, _)| *path == name)
        {
            return Ok(serde_json::from_str(bytes)?);
        }
        if let (Some(root), Some(path)) = (&self.package, uri.strip_prefix("noplayout:/")) {
            let bytes = read_limited(&contained_file(root, path)?)?;
            let value = serde_json::from_slice(&bytes)?;
            check_references(&value, false)?;
            return Ok(value);
        }
        Err(format!("schema reference is not available offline: {uri}").into())
    }
}

fn check_references(value: &Value, manifest_root: bool) -> Result<()> {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if matches!(
                    key.as_str(),
                    "$ref" | "$dynamicRef" | "$recursiveRef" | "$schema"
                ) {
                    let uri = value
                        .as_str()
                        .context("schema reference must be a string")?;
                    if key == "$schema"
                        && ((manifest_root && uri == MANIFEST_SCHEMA)
                            || uri == "https://json-schema.org/draft/2020-12/schema")
                    {
                        continue;
                    }
                    let path = uri.split('#').next().unwrap();
                    if !path.is_empty() {
                        safe_relative(path).context("remote or escaping schema reference")?;
                    }
                }
                check_references(value, false)?;
            }
        }
        Value::Array(values) => {
            for value in values {
                check_references(value, false)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_manifest(root: &Path, path: &str, manifest: &Value) -> Result<()> {
    let schema: Value = serde_json::from_str(SCHEMAS[0].1)?;
    let validator = jsonschema::options()
        .with_retriever(OfflineSchemas { package: None })
        .build(&schema)
        .map_err(|e| anyhow::anyhow!("vendored manifest schema: {e}"))?;
    if let Some(error) = validator.iter_errors(manifest).next() {
        bail!("manifest {}: {}", error.instance_path(), error);
    }
    ensure!(
        manifest["supportsRealTime"] == true,
        "supportsRealTime must be true; non-real-time-only graphics are not supported"
    );
    check_references(manifest, true)?;
    let parent = Path::new(path).parent().unwrap();
    let main = safe_relative(manifest["main"].as_str().unwrap())?;
    let main = parent.join(main).to_string_lossy().replace('\\', "/");
    contained_file(root, &main).context("main module is missing or outside the package")?;
    if let Some(schema) = manifest.get("schema") {
        compile_package_schema(root, path, schema)?;
    }
    if let Some(actions) = manifest["customActions"].as_array() {
        for action in actions {
            if let Some(schema) = action.get("schema").filter(|s| !s.is_null()) {
                compile_package_schema(root, path, schema)?;
            }
        }
    }
    Ok(())
}

fn compile_package_schema(
    root: &Path,
    path: &str,
    schema: &Value,
) -> Result<jsonschema::Validator> {
    let schema_root = root.join(Path::new(path).parent().context("manifest has no parent")?);
    jsonschema::options()
        .with_draft(jsonschema::Draft::Draft202012)
        .with_base_uri("noplayout:/manifest.json")
        .with_retriever(OfflineSchemas {
            package: Some(schema_root),
        })
        .build(schema)
        .map_err(|e| anyhow::anyhow!("package schema is invalid or unavailable offline: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_enforce_file_total_and_entry_boundaries_without_large_allocations() {
        let mut budget = Budget::default();
        assert!(budget.bytes(MAX_FILE_BYTES + 1).is_err());
        let mut budget = Budget::default();
        for _ in 0..4 {
            budget.bytes(MAX_FILE_BYTES).unwrap();
        }
        assert_eq!(budget.bytes, MAX_TOTAL_BYTES);
        assert!(budget.bytes(1).is_err());
        let mut budget = Budget {
            entries: MAX_FILES - 1,
            ..Budget::default()
        };
        budget.entry().unwrap();
        assert!(budget.entry().is_err());
        assert!(safe_relative(&"x/".repeat(65)).is_err());
    }

    /// ADR 0146 §4: a publication marker is written into the index by Save, distinguishes a
    /// Save from a plain import of the same graphic, and is still there when the library is
    /// opened again (an engine restart).
    #[test]
    fn publication_markers_persist_across_reopen_and_imports_do_not_count() {
        let root = std::env::temp_dir().join(format!("np-lib-pub-{}", crate::new_token()));
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/basketball-ograf-package");
        let library = Library::open(root.join("library")).unwrap();
        let imported = library
            .import_folder(&fixtures.join("bball-scorebug"))
            .unwrap();
        let id = library
            .graphic_id_of(&imported.content_hash)
            .unwrap()
            .unwrap();
        assert_eq!(
            library.newest_publication_of(id),
            None,
            "an import is not a Save"
        );
        assert!(library.mark_publication("not-a-version").is_err());
        library.mark_publication(&imported.content_hash).unwrap();
        assert_eq!(
            library.newest_publication_of(id),
            Some(imported.content_hash.clone())
        );
        // Idempotent: marking again keeps the first stamp.
        let first = library.index_read().graphics[&id].versions[0].published_at_utc_ms;
        library.mark_publication(&imported.content_hash).unwrap();
        assert_eq!(
            library.index_read().graphics[&id].versions[0].published_at_utc_ms,
            first
        );
        drop(library);
        let reopened = Library::open(root.join("library")).unwrap();
        assert_eq!(
            reopened.newest_publication_of(id),
            Some(imported.content_hash),
            "the marker is in the index file, not in process memory"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// M4-E (ADR 0125 §6): the index gives each manifest id one stable graphic id at its first
    /// import, lists versions newest last, survives a missing index file (rebuilt from the
    /// directories), and a delete removes the versions and the entry.
    #[test]
    fn index_assigns_stable_graphic_ids_lists_versions_and_deletes() {
        let root = std::env::temp_dir().join(format!("np-lib-{}", crate::new_token()));
        let library = Library::open(root.join("library")).unwrap();
        assert!(library.graphics().unwrap().is_empty());
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/basketball-ograf-package");
        let scorebug = library
            .import_folder(&fixtures.join("bball-scorebug"))
            .unwrap();
        let ticker = library
            .import_folder(&fixtures.join("bball-ticker"))
            .unwrap();
        let list = library.graphics().unwrap();
        assert_eq!(
            list.iter()
                .map(|g| g.manifest_id.as_str())
                .collect::<Vec<_>>(),
            vec!["bball-scorebug", "bball-ticker"]
        );
        let sb = &list[0];
        assert_eq!(sb.name, "Basketball – Scorebug");
        assert_eq!(sb.current, scorebug.content_hash);
        assert_eq!(sb.manifest_url, scorebug.manifest_url());
        assert_eq!(sb.versions.len(), 1);
        assert_eq!(sb.thumbnails.len(), 2);
        assert!(sb.description.is_some());
        // Re-importing the same content keeps one version and the same id.
        library
            .import_folder(&fixtures.join("bball-scorebug"))
            .unwrap();
        let again = library.graphic(sb.id).unwrap().unwrap();
        assert_eq!(again.versions.len(), 1);
        assert_eq!(
            library.graphic_id_of(&scorebug.content_hash).unwrap(),
            Some(sb.id)
        );
        assert_eq!(library.graphic_id_of(&"0".repeat(64)).unwrap(), None);
        // A changed package with the same manifest id is a second version of the same graphic,
        // and becomes the current one.
        let edited = root.join("edited");
        copy_dir(&fixtures.join("bball-scorebug"), &edited);
        fs::write(edited.join("extra.txt"), b"v2").unwrap();
        let v2 = library.import_folder(&edited).unwrap();
        assert_ne!(v2.content_hash, scorebug.content_hash);
        let sb2 = library.graphic(sb.id).unwrap().unwrap();
        assert_eq!(sb2.current, v2.content_hash);
        assert_eq!(sb2.versions.len(), 2);
        assert_eq!(sb2.versions[0].hash, scorebug.content_hash);
        // The index file is rebuilt from the directories when it is missing.
        fs::remove_file(root.join("library").join(INDEX_FILE)).unwrap();
        let rebuilt = Library::open(root.join("library")).unwrap();
        let list = rebuilt.graphics().unwrap();
        assert_eq!(list.len(), 2, "{list:?}");
        let sb3 = list
            .iter()
            .find(|g| g.manifest_id == "bball-scorebug")
            .unwrap();
        assert_eq!(sb3.versions.len(), 2);
        // R-E finding 10: the id is persisted beside each version (`.graphic-id`), so a
        // rebuild keeps it and saved shows still match the listing.
        assert_eq!(sb3.id, sb.id, "a rebuilt index keeps the graphic id");
        assert_eq!(
            fs::read_to_string(
                root.join("library")
                    .join(&v2.content_hash)
                    .join(GRAPHIC_ID_FILE)
            )
            .unwrap()
            .trim(),
            sb.id.to_string()
        );
        // R-E finding 5: reads come from the index in memory; no directory scan.
        let scans = rebuilt.index_scans();
        rebuilt.graphics().unwrap();
        rebuilt.graphic(sb.id).unwrap();
        rebuilt.graphic_id_of(&v2.content_hash).unwrap();
        assert_eq!(rebuilt.version_graphic_ids().len(), 3);
        assert_eq!(rebuilt.index_scans(), scans, "reads scan nothing");
        rebuilt.rescan().unwrap();
        assert_eq!(rebuilt.index_scans(), scans + 1);
        // Delete removes every version directory and the entry; an unknown id is `false`.
        let tk = list
            .iter()
            .find(|g| g.manifest_id == "bball-ticker")
            .unwrap();
        assert!(rebuilt.delete_graphic(tk.id).unwrap());
        assert!(!rebuilt.delete_graphic(tk.id).unwrap());
        assert!(rebuilt.version(&ticker.content_hash).is_err());
        assert_eq!(rebuilt.graphics().unwrap().len(), 1);
        assert!(rebuilt.graphic(tk.id).unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    fn copy_dir(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for e in fs::read_dir(from).unwrap() {
            let e = e.unwrap();
            let dest = to.join(e.file_name());
            if e.path().is_dir() {
                copy_dir(&e.path(), &dest);
            } else {
                fs::copy(e.path(), dest).unwrap();
            }
        }
    }

    /// M4-D1: a published version is found again by its hash, with its one manifest, and its
    /// action schemas compile into validators that resolve offline.
    #[test]
    fn version_lookup_and_action_schema_validator() {
        let root = std::env::temp_dir().join(format!("np-lib-{}", crate::new_token()));
        let library = Library::open(root.join("library")).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/basketball-ograf-package/bball-scorebug");
        let imported = library.import_folder(&fixture).unwrap();
        let version = library.version(&imported.content_hash).unwrap();
        assert_eq!(version.manifest_path, imported.manifest_path);
        assert_eq!(version.manifest["id"], "bball-scorebug");
        assert!(library.version("not-a-hash").is_err());
        assert!(library.version(&"0".repeat(64)).is_err());
        let action = version.manifest["customActions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == "addPoints")
            .unwrap();
        let validator = library
            .schema_validator(&version, &action["schema"])
            .unwrap();
        assert!(validator.is_valid(&serde_json::json!({"team": "home", "points": 2})));
        let mut errors: Vec<String> = validator
            .iter_errors(&serde_json::json!({"team": "nobody", "points": 9}))
            .map(|e| e.instance_path().to_string())
            .collect();
        errors.sort();
        assert_eq!(errors, vec!["/points", "/team"]);
        let _ = fs::remove_dir_all(root);
    }
}
