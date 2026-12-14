//! Editor reference images (ADR 0162 §D4, franky D4.3): PNGs a designer lays under the canvas
//! to line things up. A contained store under the editor's data directory, separate from the
//! library's runtime assets and from the document records; never exported, never a runtime
//! pixel (ADR 0145 §9 clean capture ignores references). Content-addressed by SHA-256 so the
//! same picture uploaded twice is one file, and a hash in a document can never name a path.
//!
//! Limits are E's (ADR 0162): one PNG of at most [`MAX_REFERENCE_BYTES`], at most
//! [`MAX_DIMENSION`] on a side, and a store of at most [`MAX_STORE_BYTES`] in total. When an
//! upload would not fit, the least recently used references (last upload or download, a
//! `{hash}.used` stamp beside each file) are evicted until it does; the editor shows a missing
//! reference as "choose it again". Only a file that alone exceeds the store is refused.
use crate::designed::Asset;
use crate::designed::api::UploadedAsset;
use crate::settings::fs::SettingsFs;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One reference image, before and after decoding by the browser; 16 MiB is far above any
/// 4K frame grab and far below anything that would strain the 8 GB M2 as a texture.
pub const MAX_REFERENCE_BYTES: usize = 16 * 1024 * 1024;
/// Widest/tallest PNG accepted (the browser would otherwise allocate the decoded bitmap).
pub const MAX_DIMENSION: u32 = 8192;
/// Everything under `references/` together.
pub const MAX_STORE_BYTES: u64 = 1024 * 1024 * 1024;
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReferenceError {
    /// Not a PNG, or a PNG we will not hand to the browser (dimensions, truncated header).
    #[error("not an acceptable PNG")]
    NotPng,
    /// Over [`MAX_REFERENCE_BYTES`].
    #[error("reference too large")]
    TooLarge,
    /// Adding this file would take the store over [`MAX_STORE_BYTES`] even with everything
    /// else evicted: the file alone is bigger than the store.
    #[error("reference store full")]
    StoreFull,
    /// Malformed hash or no such file.
    #[error("no such reference")]
    NotFound,
    #[error("reference storage failed")]
    Storage,
}
type Result<T> = std::result::Result<T, ReferenceError>;

fn storage(error: impl std::fmt::Display) -> ReferenceError {
    tracing::error!(operation = "editor reference storage", reason = %error, "editor operation failed");
    ReferenceError::Storage
}

/// Synchronous; callers run it on a blocking thread ([`ReferenceStore::put`] / [`get`]).
#[derive(Clone)]
pub struct ReferenceStore {
    root: PathBuf,
    fs: Arc<dyn SettingsFs>,
    capacity: u64,
    now_ms: Arc<dyn Fn() -> u64 + Send + Sync>,
}

impl std::fmt::Debug for ReferenceStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReferenceStore")
            .field("root", &self.root)
            .field("capacity", &self.capacity)
            .finish()
    }
}

/// One stored reference as the eviction pass sees it.
struct Entry {
    hash: String,
    len: u64,
    last_used_ms: u64,
}

impl ReferenceStore {
    /// `editor_data` is the same directory the document store uses; references live in a
    /// sibling folder of the records, never under the library.
    pub fn open(editor_data: &Path, fs: Arc<dyn SettingsFs>) -> Result<Self> {
        let root = editor_data.join("references");
        fs.mkdir(&root).map_err(storage)?;
        Ok(Self {
            root,
            fs,
            capacity: MAX_STORE_BYTES,
            now_ms: Arc::new(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0)
            }),
        })
    }

    /// A smaller store and a controlled clock, for tests of the eviction order.
    pub fn with_limits(
        mut self,
        capacity: u64,
        now_ms: Arc<dyn Fn() -> u64 + Send + Sync>,
    ) -> Self {
        self.capacity = capacity;
        self.now_ms = now_ms;
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Validate, hash, write once. The same bytes are one file; the answer is the same either
    /// way. The write is tmp + rename so a crash leaves no half file under a valid name.
    /// When the file would not fit, the least recently used references (last upload or
    /// download) go first until it does; the editor treats a missing reference as "choose it
    /// again". Only a file that alone exceeds the store is refused as `StoreFull`.
    pub fn put(&self, bytes: &[u8]) -> Result<UploadedAsset> {
        if bytes.len() > MAX_REFERENCE_BYTES {
            return Err(ReferenceError::TooLarge);
        }
        png_dimensions(bytes)?;
        let hash = hex(&Sha256::digest(bytes));
        let path = self.path_of(&hash);
        let len = bytes.len() as u64;
        if self.fs.len(&path).is_err() {
            if len > self.capacity {
                tracing::warn!(
                    adding = len,
                    capacity = self.capacity,
                    "editor reference store full"
                );
                return Err(ReferenceError::StoreFull);
            }
            self.make_room(len)?;
            let tmp = self.root.join(format!("{hash}.tmp"));
            let _ = self.fs.remove(&tmp);
            self.fs.create(&tmp).map_err(storage)?;
            self.fs.write(&tmp, bytes).map_err(storage)?;
            self.fs.sync_file(&tmp).map_err(storage)?;
            self.fs.rename(&tmp, &path).map_err(storage)?;
            self.fs.sync_dir(&self.root).map_err(storage)?;
        }
        self.touch(&hash);
        Ok(UploadedAsset {
            hash,
            asset: Asset {
                media_type: "image/png".into(),
                extension: "png".into(),
            },
        })
    }

    /// The PNG bytes for a hash. A hash that is not 64 lowercase hex digits is `NotFound`
    /// before any path is built: nothing from the wire ever becomes a path component.
    pub fn get(&self, hash: &str) -> Result<Vec<u8>> {
        if !is_hash(hash) {
            return Err(ReferenceError::NotFound);
        }
        match self.fs.read(&self.path_of(hash)) {
            Ok(bytes) => {
                self.touch(hash);
                Ok(bytes)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(ReferenceError::NotFound),
            Err(e) => Err(storage(e)),
        }
    }

    fn path_of(&self, hash: &str) -> PathBuf {
        self.root.join(format!("{hash}.png"))
    }

    fn used_path_of(&self, hash: &str) -> PathBuf {
        self.root.join(format!("{hash}.used"))
    }

    /// Record "used now". Best effort: a failed sidecar write only ages the entry early.
    fn touch(&self, hash: &str) {
        let path = self.used_path_of(hash);
        let stamp = (self.now_ms)().to_string();
        let written = match self.fs.create(&path) {
            Ok(()) => self.fs.write(&path, stamp.as_bytes()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                self.fs.write(&path, stamp.as_bytes())
            }
            Err(e) => Err(e),
        };
        if let Err(e) = written {
            tracing::warn!(hash, reason = %e, "editor reference last-used stamp not written");
        }
    }

    fn entries(&self) -> Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for path in self.fs.list(&self.root).map_err(storage)? {
            if !path.extension().is_some_and(|e| e == "png") {
                continue;
            }
            let Some(hash) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_hash(hash) {
                continue;
            }
            let len = self.fs.len(&path).map_err(storage)?;
            let last_used_ms = self
                .fs
                .read(&self.used_path_of(hash))
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .and_then(|s| s.trim().parse().ok())
                .or_else(|| {
                    // No stamp (older store, failed write): the file's own time.
                    self.fs.modified(&path).ok().and_then(|t| {
                        t.duration_since(std::time::UNIX_EPOCH)
                            .ok()
                            .map(|d| d.as_millis() as u64)
                    })
                })
                .unwrap_or(0);
            entries.push(Entry {
                hash: hash.to_owned(),
                len,
                last_used_ms,
            });
        }
        Ok(entries)
    }

    /// Evict least recently used until `incoming` fits under the capacity.
    fn make_room(&self, incoming: u64) -> Result<()> {
        let mut entries = self.entries()?;
        let mut used: u64 = entries.iter().map(|e| e.len).sum();
        if used.saturating_add(incoming) <= self.capacity {
            return Ok(());
        }
        // Oldest first; ties by hash so the order is stable.
        entries.sort_by(|a, b| {
            a.last_used_ms
                .cmp(&b.last_used_ms)
                .then_with(|| a.hash.cmp(&b.hash))
        });
        for entry in entries {
            if used.saturating_add(incoming) <= self.capacity {
                break;
            }
            self.fs
                .remove(&self.path_of(&entry.hash))
                .map_err(storage)?;
            let _ = self.fs.remove(&self.used_path_of(&entry.hash));
            used = used.saturating_sub(entry.len);
            tracing::info!(
                hash = %entry.hash,
                bytes = entry.len,
                last_used_ms = entry.last_used_ms,
                "editor reference evicted (least recently used)"
            );
        }
        self.fs.sync_dir(&self.root).map_err(storage)?;
        Ok(())
    }
}

fn is_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// PNG signature + IHDR, nothing else: width and height within [`MAX_DIMENSION`], non-zero.
/// We do not decode; the browser does, and it gets only what passed here.
pub fn png_dimensions(bytes: &[u8]) -> Result<(u32, u32)> {
    // 8 signature + 4 length + 4 "IHDR" + 13 data (+ 4 crc, not required to be present here).
    if bytes.len() < 8 + 4 + 4 + 13 || bytes[..8] != PNG_SIGNATURE || &bytes[12..16] != b"IHDR" {
        return Err(ReferenceError::NotPng);
    }
    let length = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if length != 13 {
        return Err(ReferenceError::NotPng);
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(ReferenceError::NotPng);
    }
    Ok((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::fs::RealFs;

    /// A minimal, structurally valid PNG header; the body is not decoded here.
    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let mut v = PNG_SIGNATURE.to_vec();
        v.extend_from_slice(&13u32.to_be_bytes());
        v.extend_from_slice(b"IHDR");
        v.extend_from_slice(&width.to_be_bytes());
        v.extend_from_slice(&height.to_be_bytes());
        v.extend_from_slice(&[8, 6, 0, 0, 0]);
        v.extend_from_slice(&[0, 0, 0, 0]); // crc (not checked)
        v.extend_from_slice(&0u32.to_be_bytes());
        v.extend_from_slice(b"IEND");
        v.extend_from_slice(&[0xAE, 0x42, 0x60, 0x82]);
        v
    }

    fn store() -> (ReferenceStore, PathBuf) {
        let root =
            std::env::temp_dir().join(format!("np-editor-references-{}", crate::new_token()));
        std::fs::create_dir_all(&root).unwrap();
        (ReferenceStore::open(&root, Arc::new(RealFs)).unwrap(), root)
    }

    #[test]
    fn a_png_is_stored_once_by_content_hash_and_read_back() {
        let (store, root) = store();
        let bytes = png(1920, 1080);
        let first = store.put(&bytes).unwrap();
        let second = store.put(&bytes).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.asset.media_type, "image/png");
        assert_eq!(first.asset.extension, "png");
        assert!(is_hash(&first.hash));
        assert_eq!(store.get(&first.hash).unwrap(), bytes);
        assert_eq!(pngs(&store), vec![first.hash.clone()]);
        // Contained: a sibling of the records folder, nothing under the library.
        assert_eq!(store.root(), root.join("references"));
        let _ = std::fs::remove_dir_all(root);
    }

    /// The `.png` files present, by hash, sorted.
    fn pngs(store: &ReferenceStore) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(store.root())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "png"))
            .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn a_full_store_evicts_least_recently_used_by_upload_or_download_time() {
        let (store, root) = store();
        let clock = Arc::new(std::sync::atomic::AtomicU64::new(1_000));
        let tick = {
            let clock = clock.clone();
            move || clock.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        };
        let a = png(16, 1);
        let b = png(16, 2);
        let c = png(16, 3);
        let d = png(16, 4);
        let one = a.len() as u64;
        // Room for three. Stamps: a=1000, b=1001, c=1002.
        let store = store.with_limits(one * 3, Arc::new(tick));
        let ha = store.put(&a).unwrap().hash;
        let hb = store.put(&b).unwrap().hash;
        let hc = store.put(&c).unwrap().hash;
        // Downloading `a` (1003) makes it the most recently used; `b` is now the oldest.
        store.get(&ha).unwrap();
        // d (1004) evicts b.
        let hd = store.put(&d).unwrap().hash;
        let mut expect = vec![ha.clone(), hc.clone(), hd.clone()];
        expect.sort();
        assert_eq!(pngs(&store), expect);
        assert_eq!(store.get(&hb).unwrap_err(), ReferenceError::NotFound);
        assert!(!store.root().join(format!("{hb}.used")).exists());
        // Re-uploading an existing file counts as a use (d=1005, a=1006): `c` is the oldest.
        store.put(&d).unwrap();
        store.put(&a).unwrap();
        let e = png(16, 5);
        store.put(&e).unwrap();
        assert_eq!(store.get(&hc).unwrap_err(), ReferenceError::NotFound);
        assert_eq!(pngs(&store).len(), 3);
        // A file bigger than the whole store is the only refusal, and evicts nothing.
        let mut huge = png(16, 6);
        huge.resize((one * 3 + 1) as usize, 0);
        assert_eq!(store.put(&huge).unwrap_err(), ReferenceError::StoreFull);
        assert_eq!(pngs(&store).len(), 3);
        // A file needing everything evicts everything, oldest first, and fits.
        let mut big = png(16, 7);
        big.resize((one * 3) as usize, 0);
        let hbig = store.put(&big).unwrap().hash;
        assert_eq!(pngs(&store), vec![hbig]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn not_a_png_too_big_or_too_wide_is_refused_and_nothing_is_written() {
        let (store, root) = store();
        assert_eq!(store.put(b"<svg/>").unwrap_err(), ReferenceError::NotPng);
        assert_eq!(
            store.put(&png(MAX_DIMENSION + 1, 10)).unwrap_err(),
            ReferenceError::NotPng
        );
        assert_eq!(store.put(&png(0, 10)).unwrap_err(), ReferenceError::NotPng);
        let mut jpeg_in_disguise = PNG_SIGNATURE.to_vec();
        jpeg_in_disguise.extend_from_slice(&[0xFF; 40]);
        assert_eq!(
            store.put(&jpeg_in_disguise).unwrap_err(),
            ReferenceError::NotPng
        );
        let mut big = png(16, 16);
        big.resize(MAX_REFERENCE_BYTES + 1, 0);
        assert_eq!(store.put(&big).unwrap_err(), ReferenceError::TooLarge);
        assert_eq!(pngs(&store).len(), 0);
        assert_eq!(std::fs::read_dir(store.root()).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_hash_from_the_wire_never_becomes_a_path() {
        let (store, root) = store();
        for bad in [
            "",
            "../../etc/passwd",
            "ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0",
            "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
        ] {
            assert_eq!(
                store.get(bad).unwrap_err(),
                ReferenceError::NotFound,
                "{bad:?}"
            );
        }
        assert_eq!(
            store.get(&"0".repeat(64)).unwrap_err(),
            ReferenceError::NotFound
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
