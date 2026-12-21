//! The content-addressed media store (ADR 0177 §2.5): `<data>/media/<sha256>.<ext>`, written
//! through the settings `fs` layer's `atomic_write` (temp + fsync + rename) and never edited in
//! place. A new image is a new hash. Nothing is deleted here (§2.6: no garbage collection in
//! this slice; `TODO(D-064)` "clean unused images", STATUS.md).

use super::{MediaType, is_sha256_hex, sha256_hex};
use crate::settings::fs::{SettingsFs, WriteError, atomic_write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const MEDIA_DIR: &str = "media";

#[derive(Clone)]
pub struct MediaStore {
    fs: Arc<dyn SettingsFs>,
    root: PathBuf,
}

impl std::fmt::Debug for MediaStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaStore")
            .field("root", &self.root)
            .finish()
    }
}

/// `<sha256>.<ext>` for a store file or a `/media/` route path; `None` unless the hash is 64
/// lowercase hex digits and the extension is one of §4.5's (§7).
pub fn parse_file_name(name: &str) -> Option<(String, MediaType)> {
    let (sha, ext) = name.rsplit_once('.')?;
    if !is_sha256_hex(sha) {
        return None;
    }
    Some((sha.to_owned(), MediaType::from_ext(ext)?))
}

pub fn file_name(sha: &str, media_type: MediaType) -> String {
    format!("{sha}.{}", media_type.ext())
}

/// The root-relative value `effective_data` substitutes for a pinned image (§3.1).
pub fn route_path(sha: &str, media_type: MediaType) -> String {
    format!("/{MEDIA_DIR}/{}", file_name(sha, media_type))
}

impl MediaStore {
    pub fn new(fs: Arc<dyn SettingsFs>, data: &Path) -> Self {
        Self {
            fs,
            root: data.join(MEDIA_DIR),
        }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn path(&self, sha: &str, media_type: MediaType) -> PathBuf {
        self.root.join(file_name(sha, media_type))
    }

    /// Write `bytes` under their hash and answer it. A file already there with the same hash
    /// is left alone (content-addressed: same name, same bytes); a damaged one is replaced.
    ///
    /// Two fetches of identical bytes (two URLs serving the same logo) may land here at once.
    /// On Windows a rename cannot replace a destination another writer has open at that
    /// instant (`MoveFileExW` answers access denied), so a failed rename is checked against the
    /// destination: when it already holds these very bytes, the other writer won and the write
    /// is done. POSIX renames never fail that way; the check is harmless there.
    pub fn write(&self, bytes: &[u8], media_type: MediaType) -> Result<String, WriteError> {
        let sha = sha256_hex(bytes);
        let path = self.path(&sha, media_type);
        let present = || self.fs.read(&path).is_ok_and(|existing| existing == bytes);
        if present() {
            return Ok(sha);
        }
        self.fs.mkdir(&self.root).map_err(|source| WriteError {
            committed: false,
            source,
        })?;
        match atomic_write(self.fs.as_ref(), &path, bytes) {
            Ok(()) => Ok(sha),
            Err(_) if present() => Ok(sha),
            Err(e) => Err(e),
        }
    }

    /// Read the file and compare its hash (§6.2a): `Ok(false)` for a missing or mismatched
    /// file, an error for an unreadable one.
    pub fn verify(&self, sha: &str, media_type: MediaType) -> std::io::Result<bool> {
        match self.fs.read(&self.path(sha, media_type)) {
            Ok(bytes) => Ok(sha256_hex(&bytes) == sha),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub fn read(&self, sha: &str, media_type: MediaType) -> std::io::Result<Vec<u8>> {
        self.fs.read(&self.path(sha, media_type))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::fs::{FaultFs, Op};

    #[test]
    fn store_writes_by_hash_atomically_verifies_and_never_edits_in_place() {
        let fs = FaultFs::default();
        let store = MediaStore::new(Arc::new(fs.clone()), Path::new("/data"));
        let bytes = super::super::sniff::fixtures::png(4, 4);
        let sha = store.write(&bytes, MediaType::Png).unwrap();
        assert_eq!(sha, sha256_hex(&bytes));
        assert_eq!(
            store.path(&sha, MediaType::Png),
            PathBuf::from(format!("/data/media/{sha}.png"))
        );
        let ops: Vec<Op> = fs.trace().iter().map(|(op, _)| *op).collect();
        assert!(
            ops.ends_with(&[
                Op::Mkdir,
                Op::Create,
                Op::Write,
                Op::SyncFile,
                Op::Rename,
                Op::SyncDir
            ]),
            "{ops:?}"
        );
        assert!(
            fs.files()
                .keys()
                .all(|p| !p.to_string_lossy().contains(".tmp-"))
        );
        assert!(store.verify(&sha, MediaType::Png).unwrap());
        assert!(!store.verify(&sha, MediaType::Jpeg).unwrap());
        assert!(!store.verify(&"0".repeat(64), MediaType::Png).unwrap());
        // Writing the same bytes again touches nothing.
        let before = fs.trace().len();
        assert_eq!(store.write(&bytes, MediaType::Png).unwrap(), sha);
        assert_eq!(fs.trace().len(), before + 1, "one read, no write");
        // A damaged file is replaced, never patched.
        fs.write(&store.path(&sha, MediaType::Png), b"damaged")
            .unwrap();
        assert!(!store.verify(&sha, MediaType::Png).unwrap());
        assert_eq!(store.write(&bytes, MediaType::Png).unwrap(), sha);
        assert!(store.verify(&sha, MediaType::Png).unwrap());
        // A rename that lost to an identical concurrent writer (Windows refuses to replace an
        // open destination) is a success when the destination holds these bytes; an unrelated
        // rename failure is still an error; neither leaves a temp file behind.
        let other = super::super::sniff::fixtures::png(9, 9);
        let other_sha = sha256_hex(&other);
        fs.write(&store.path(&sha, MediaType::Png), b"damaged")
            .unwrap();
        fs.fail(Op::Rename, &format!("{sha}.png"));
        // The winner's bytes land before our rename is attempted (FaultFs fails the next rename
        // to that name): the lost race.
        fs.write(&store.path(&sha, MediaType::Png), &bytes).unwrap();
        assert_eq!(store.write(&bytes, MediaType::Png).unwrap(), sha);
        assert!(
            fs.files()
                .keys()
                .all(|p| !p.to_string_lossy().contains(".tmp-"))
        );
        fs.fail(Op::Rename, &format!("{other_sha}.png"));
        assert!(store.write(&other, MediaType::Png).is_err());
        assert!(!store.verify(&other_sha, MediaType::Png).unwrap());
        assert!(
            fs.files()
                .keys()
                .all(|p| !p.to_string_lossy().contains(".tmp-"))
        );
        assert_eq!(store.write(&other, MediaType::Png).unwrap(), other_sha);
        assert_eq!(
            parse_file_name(&format!("{sha}.png")),
            Some((sha.clone(), MediaType::Png))
        );
        assert_eq!(
            route_path(&sha, MediaType::Svg),
            format!("/media/{sha}.svg")
        );
        for bad in [
            format!("{sha}.PNG"),
            format!("{sha}.exe"),
            format!("{}.png", &sha[..63]),
            format!("{}G.png", &sha[..63]),
            format!("../{sha}.png"),
            sha.clone(),
        ] {
            assert_eq!(parse_file_name(&bad), None, "{bad}");
        }
    }
}
