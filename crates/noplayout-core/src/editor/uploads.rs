//! Content-addressed editor uploads. Callers serialize writes with Library::editor_writes.
use super::{fonts, package::ResolvedFont, references};
use crate::{
    designed::{Asset, FontExtension, FontMediaType, FontRecord, FontStyle, api::UploadedAsset},
    settings::fs::{RealFs, atomic_write},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_UPLOADS: usize = 384;
const MAX_STORE_BYTES: u64 = 1024 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
enum Record {
    Image(UploadedAsset),
    /// Legacy uploads had no transported attestation; never infer permission for them.
    Font(FontRecord),
    FontUpload {
        font: FontRecord,
        #[serde(rename = "redistributionConfirmed")]
        redistribution_confirmed: bool,
    },
}
pub struct Uploads {
    root: PathBuf,
}
fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl Uploads {
    /// editor_data is the editor directory, not a user-selected path or the library root.
    pub fn open(editor_data: &Path) -> Result<Self> {
        let root = editor_data.join("uploads");
        fs::create_dir_all(&root)?;
        ensure!(
            fs::symlink_metadata(&root)?.file_type().is_dir(),
            "invalid upload store"
        );
        Ok(Self { root })
    }
    fn records(&self) -> Result<Vec<Record>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let path = entry?.path();
            if path.extension().is_none_or(|s| s != "json") {
                continue;
            }
            ensure!(out.len() < MAX_UPLOADS, "upload record limit");
            ensure!(
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(is_hash),
                "invalid upload key"
            );
            out.push(serde_json::from_slice(&read(&path, 64 * 1024)?)?);
        }
        Ok(out)
    }
    fn put(&self, hash: &str, bytes: &[u8], record: Record) -> Result<()> {
        ensure!(bytes.len() <= MAX_BYTES, "upload exceeds byte limit");
        let path = self.root.join(format!("{hash}.bin"));
        if !path.exists() {
            ensure!(self.records()?.len() < MAX_UPLOADS, "upload store full");
            let mut size = 0u64;
            for entry in fs::read_dir(&self.root)? {
                let path = entry?.path();
                ensure!(
                    fs::symlink_metadata(&path)?.file_type().is_file(),
                    "non-file in upload store"
                );
                size = size
                    .checked_add(fs::metadata(path)?.len())
                    .ok_or_else(|| anyhow::anyhow!("upload size overflow"))?;
            }
            ensure!(
                size.saturating_add(bytes.len() as u64)
                    .saturating_add(64 * 1024)
                    <= MAX_STORE_BYTES,
                "upload store full"
            );
            atomic_write(&RealFs, &path, bytes).map_err(|e| anyhow::anyhow!(e.to_string()))?;
        } else {
            ensure!(
                fonts::sha256(&read(&path, MAX_BYTES as u64)?) == hash,
                "stored upload changed"
            );
        }
        atomic_write(
            &RealFs,
            &self.root.join(format!("{hash}.json")),
            &serde_json::to_vec(&record)?,
        )
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        Ok(())
    }
    /// Fully decode a bounded still PNG before recording any bytes.
    pub fn put_image(&self, bytes: &[u8]) -> Result<UploadedAsset> {
        validate_png(bytes)?;
        let asset = UploadedAsset {
            hash: fonts::sha256(bytes),
            asset: Asset {
                media_type: "image/png".into(),
                extension: "png".into(),
            },
        };
        self.put(&asset.hash, bytes, Record::Image(asset.clone()))?;
        Ok(asset)
    }
    pub fn put_font(
        &self,
        bytes: &[u8],
        filename: &str,
        redistribution_confirmed: bool,
    ) -> Result<FontRecord> {
        ensure!(bytes.len() <= MAX_BYTES, "font exceeds byte limit");
        let reading = fonts::read_fs_type(bytes)
            .map_err(|_| anyhow::anyhow!("unsupported or invalid font"))?;
        let hash = fonts::sha256(bytes);
        let record = if let Some(bundled) = fonts::bundled_by_hash(&hash) {
            bundled.record.clone()
        } else {
            let base = filename.rsplit(['/', '\\']).next().unwrap_or_default();
            let family = base.rsplit_once('.').map(|(s, _)| s).unwrap_or(base);
            ensure!(
                !family.trim().is_empty()
                    && family.chars().count() <= 256
                    && !family.chars().any(char::is_control),
                "invalid font name"
            );
            let (extension, media_type) = match reading.outlines {
                fonts::Outlines::TrueType => (FontExtension::Ttf, FontMediaType::Ttf),
                fonts::Outlines::Cff => (FontExtension::Otf, FontMediaType::Otf),
            };
            // C1 confirmation is explicit and bound to these bytes, not a family or filename.
            FontRecord {
                hash: hash.clone(),
                family: family.into(),
                style: FontStyle::Normal,
                weight: 400,
                media_type,
                extension,
                licence_hash: None,
                embedding: fonts::sfnt_embedding(
                    bytes,
                    fonts::licence_verdict(None, redistribution_confirmed),
                ),
            }
        };
        self.put(
            &hash,
            bytes,
            Record::FontUpload {
                font: record.clone(),
                redistribution_confirmed,
            },
        )?;
        Ok(record)
    }
    pub fn list_fonts(&self) -> Result<Vec<FontRecord>> {
        let mut fonts = fonts::bundled()
            .iter()
            .map(|f| f.record.clone())
            .collect::<Vec<_>>();
        for record in self.records()? {
            let font = match record {
                Record::Font(font) | Record::FontUpload { font, .. } => Some(font),
                Record::Image(_) => None,
            };
            if let Some(font) = font
                && !fonts.iter().any(|f| f.hash == font.hash)
            {
                fonts.push(font);
            }
        }
        Ok(fonts)
    }
    fn get(&self, hash: &str) -> Result<Option<(Record, Vec<u8>)>> {
        if !is_hash(hash) {
            return Ok(None);
        }
        let path = self.root.join(format!("{hash}.json"));
        if !path.exists() {
            return Ok(None);
        }
        let record = serde_json::from_slice(&read(&path, 64 * 1024)?)?;
        let bytes = read(&self.root.join(format!("{hash}.bin")), MAX_BYTES as u64)?;
        ensure!(fonts::sha256(&bytes) == hash, "upload hash mismatch");
        Ok(Some((record, bytes)))
    }
    pub fn asset(&self, hash: &str) -> Result<Option<Vec<u8>>> {
        Ok(match self.get(hash)? {
            Some((Record::Image(_), bytes)) => Some(bytes),
            _ => None,
        })
    }
    pub fn font(&self, hash: &str) -> Result<Option<ResolvedFont>> {
        if let Some(font) = fonts::bundled_by_hash(hash) {
            return Ok(Some(ResolvedFont::from(font)));
        }
        Ok(match self.get(hash)? {
            Some((record, bytes)) => {
                let (mut record, confirmed) = match record {
                    Record::Font(record) => (record, false),
                    Record::FontUpload {
                        font,
                        redistribution_confirmed,
                    } => (font, redistribution_confirmed),
                    Record::Image(_) => return Ok(None),
                };
                record.embedding =
                    fonts::sfnt_embedding(&bytes, fonts::licence_verdict(None, confirmed));
                Some(ResolvedFont {
                    record,
                    bytes,
                    licence: None,
                })
            }
            _ => None,
        })
    }
}
/// Validate dimensions before decode, process rows without a full-raster allocation, and
/// require a single complete PNG ending exactly at IEND. Browser inputs normalize to stills.
pub fn validate_png(bytes: &[u8]) -> Result<(u32, u32)> {
    ensure!(bytes.len() <= MAX_BYTES, "upload exceeds byte limit");
    let (w, h) = references::png_dimensions(bytes)?;
    ensure!(
        u64::from(w) * u64::from(h) <= 16_777_216,
        "image exceeds pixel limit"
    );
    let mut at = 8usize;
    let mut ended = false;
    while at < bytes.len() {
        let header = bytes
            .get(at..at + 8)
            .ok_or_else(|| anyhow::anyhow!("truncated PNG chunk"))?;
        let length = u32::from_be_bytes(header[..4].try_into()?) as usize;
        let end = at
            .checked_add(length)
            .and_then(|n| n.checked_add(12))
            .filter(|n| *n <= bytes.len())
            .ok_or_else(|| anyhow::anyhow!("invalid PNG chunk"))?;
        if &header[4..8] == b"IEND" {
            ensure!(length == 0 && end == bytes.len(), "trailing PNG data");
            ended = true;
            break;
        }
        at = end;
    }
    ensure!(ended, "missing PNG end");
    let mut decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(bytes),
        png::Limits {
            bytes: 64 * 1024 * 1024,
        },
    );
    decoder.ignore_checksums(false);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info()?;
    ensure!(
        reader.info().animation_control.is_none(),
        "animated PNG must be normalized to a still"
    );
    while reader.next_row()?.is_some() {}
    reader.finish()?;
    Ok((w, h))
}
fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    ensure!(
        fs::symlink_metadata(path)?.file_type().is_file(),
        "upload is not a regular file"
    );
    let file = fs::File::open(path)?;
    ensure!(file.metadata()?.len() <= limit, "upload too large");
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "upload grew");
    Ok(bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn runtime_asset_bytes_are_hash_verified_and_distinct_from_reference_storage() {
        let data = super::super::testing::temp_dir("uploads");
        let store = Uploads::open(&data).unwrap();
        let png = super::super::testing::solid_png(16, 16, [1, 2, 3]);
        let uploaded = store.put_image(&png).unwrap();
        assert_eq!(store.asset(&uploaded.hash).unwrap(), Some(png));
        assert!(store.asset("../../escape").unwrap().is_none());
        fs::write(
            store.root.join(format!("{}.bin", uploaded.hash)),
            b"corrupt",
        )
        .unwrap();
        assert!(store.asset(&uploaded.hash).is_err());
        let _ = fs::remove_dir_all(data);
    }
}
