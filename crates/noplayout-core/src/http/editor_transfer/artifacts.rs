//! Bounded immutable export cache. Caller holds the shared library editor-write guard.
use crate::designed::api::{ArchiveArtifact, ExportState, ZipMediaType};
use crate::settings::fs::{RealFs, atomic_write};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub const TTL_MS: u64 = 10 * 60 * 1000;
pub const MAX_JOBS: usize = 16;
pub const MAX_ARTIFACT_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_CACHE_BYTES: u64 = 256 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
struct Record {
    expires: u64,
    source_version: String,
    filename: String,
    state: ExportState,
}
pub struct Store {
    root: PathBuf,
    now: u64,
}
fn artifact(state: &ExportState) -> Option<&ArchiveArtifact> {
    match state {
        ExportState::Designed(s) => s.artifact.as_ref(),
        ExportState::Coded(s) => s.artifact.as_ref(),
    }
}
fn job_id(state: &ExportState) -> &str {
    match state {
        ExportState::Designed(s) => &s.job_id,
        ExportState::Coded(s) => &s.job_id,
    }
}
fn hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn filename(name: &str) -> String {
    let mut result: String = name
        .chars()
        .take(64)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if result.is_empty() {
        result = "graphic".into();
    }
    format!("{result}.zip")
}
impl Store {
    pub fn open(data: &Path, now: u64) -> Result<Self> {
        let root = data.join("editor").join("exports");
        fs::create_dir_all(&root)?;
        ensure!(
            fs::symlink_metadata(&root)?.file_type().is_dir(),
            "invalid artifact directory"
        );
        Ok(Self { root, now })
    }
    fn records(&self) -> Result<Vec<(PathBuf, Record)>> {
        let mut result = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let path = entry?.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            ensure!(result.len() < MAX_JOBS + 1, "export cache index too large");
            ensure!(
                fs::symlink_metadata(&path)?.file_type().is_file(),
                "invalid artifact record"
            );
            let bytes = read(&path, 64 * 1024)?;
            let record: Record = serde_json::from_slice(&bytes)?;
            ensure!(
                uuid::Uuid::parse_str(job_id(&record.state)).is_ok(),
                "invalid job id"
            );
            result.push((path, record));
        }
        result.sort_by(|(_, a), (_, b)| {
            (a.expires, job_id(&a.state)).cmp(&(b.expires, job_id(&b.state)))
        });
        Ok(result)
    }
    fn prune(&self, reserve: u64, new_job: bool) -> Result<()> {
        let mut records = self.records()?;
        for (path, r) in &records {
            if r.expires <= self.now {
                fs::remove_file(path)?;
            }
        }
        records.retain(|(_, r)| r.expires > self.now);
        loop {
            let hashes: BTreeSet<_> = records
                .iter()
                .filter_map(|(_, r)| artifact(&r.state).map(|a| a.hash.clone()))
                .collect();
            let mut size = 0u64;
            for entry in fs::read_dir(&self.root)? {
                let path = entry?.path();
                if path.extension().is_none_or(|e| e != "zip") {
                    continue;
                }
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();
                ensure!(
                    hash(stem) && fs::symlink_metadata(&path)?.file_type().is_file(),
                    "invalid cached archive"
                );
                if !hashes.contains(stem) {
                    fs::remove_file(path)?;
                } else {
                    size = size
                        .checked_add(fs::metadata(path)?.len())
                        .ok_or_else(|| anyhow::anyhow!("cache size overflow"))?;
                }
            }
            if records.len() + usize::from(new_job) <= MAX_JOBS
                && size.saturating_add(reserve) <= MAX_CACHE_BYTES
            {
                break;
            }
            ensure!(!records.is_empty(), "artifact exceeds cache capacity");
            let (path, _) = records.remove(0);
            fs::remove_file(path)?;
        }
        Ok(())
    }
    pub fn put(
        &self,
        mut state: ExportState,
        source_version: String,
        name: &str,
        zip: Option<Vec<u8>>,
    ) -> Result<ExportState> {
        ensure!(hash(&source_version), "invalid prepared version");
        let size = zip.as_ref().map_or(0, |z| z.len() as u64);
        ensure!(size <= MAX_ARTIFACT_BYTES, "archive exceeds artifact limit");
        self.prune(size, true)?;
        let id = job_id(&state).to_owned();
        ensure!(uuid::Uuid::parse_str(&id).is_ok(), "invalid job id");
        if let Some(zip) = zip {
            let hash = crate::editor::fonts::sha256(&zip);
            let path = self.root.join(format!("{hash}.zip"));
            if !path.exists() {
                atomic_write(&RealFs, &path, &zip).map_err(|e| anyhow::anyhow!(e.to_string()))?;
            }
            let a = ArchiveArtifact {
                artifact_id: hash.clone(),
                hash: hash.clone(),
                byte_length: zip.len() as u64,
                media_type: ZipMediaType::Zip,
                download_url: format!("/api/v1/editor/artifacts/{hash}"),
            };
            match &mut state {
                ExportState::Designed(s) => s.artifact = Some(a),
                ExportState::Coded(s) => s.artifact = Some(a),
            }
        }
        let record = Record {
            expires: self.now.saturating_add(TTL_MS),
            source_version,
            filename: filename(name),
            state: state.clone(),
        };
        atomic_write(
            &RealFs,
            &self.root.join(format!("{id}.json")),
            &serde_json::to_vec(&record)?,
        )
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        Ok(state)
    }
    pub fn state(&self, id: &str) -> Result<Option<ExportState>> {
        self.prune(0, false)?;
        if uuid::Uuid::parse_str(id).is_err() {
            return Ok(None);
        }
        Ok(self
            .records()?
            .into_iter()
            .find(|(_, r)| job_id(&r.state) == id)
            .map(|(_, r)| r.state))
    }
    pub fn download(&self, id: &str) -> Result<Option<(Vec<u8>, String)>> {
        self.prune(0, false)?;
        if !hash(id) {
            return Ok(None);
        }
        let record = self
            .records()?
            .into_iter()
            .find(|(_, r)| artifact(&r.state).is_some_and(|a| a.artifact_id == id));
        let Some((_, record)) = record else {
            return Ok(None);
        };
        let bytes = read(&self.root.join(format!("{id}.zip")), MAX_ARTIFACT_BYTES)?;
        ensure!(
            crate::editor::fonts::sha256(&bytes) == id,
            "artifact content changed"
        );
        Ok(Some((bytes, record.filename)))
    }
}
fn read(path: &Path, cap: u64) -> Result<Vec<u8>> {
    ensure!(
        fs::symlink_metadata(path)?.file_type().is_file(),
        "not a regular cache file"
    );
    let f = fs::File::open(path)?;
    ensure!(f.metadata()?.len() <= cap, "cache file too large");
    let mut bytes = Vec::new();
    f.take(cap + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= cap, "cache file grew");
    Ok(bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::designed::api::{ChecklistStatus as C, CodedExportPreparation, ExportChecklist};
    fn state() -> ExportState {
        ExportState::Coded(CodedExportPreparation {
            job_id: uuid::Uuid::now_v7().to_string(),
            graphic_id: "coded".into(),
            graphic_revision: 1,
            request_id: "test".into(),
            checklist: ExportChecklist {
                manifest_valid: C::Pass,
                no_external_dependencies: C::Pass,
                thumbnail_rendered: C::Pass,
                font_embedding: C::Pass,
            },
            issues: vec![],
            artifact: None,
        })
    }
    #[test]
    fn cache_total_byte_cap_evicts_oldest_artifacts() {
        let data = crate::editor::testing::temp_dir("artifact-bytes");
        let store = Store::open(&data, 100).unwrap();
        let mut ids = Vec::new();
        for i in 0..=MAX_CACHE_BYTES / MAX_ARTIFACT_BYTES {
            let prepared = store
                .put(
                    state(),
                    "a".repeat(64),
                    "bounded",
                    Some(vec![i as u8; MAX_ARTIFACT_BYTES as usize]),
                )
                .unwrap();
            ids.push(artifact(&prepared).unwrap().artifact_id.clone());
        }
        assert!(store.download(&ids[0]).unwrap().is_none());
        assert!(store.download(ids.last().unwrap()).unwrap().is_some());
        let bytes: u64 = fs::read_dir(&store.root)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "zip"))
            .map(|p| fs::metadata(p).unwrap().len())
            .sum();
        assert!(bytes <= MAX_CACHE_BYTES);
        let _ = fs::remove_dir_all(data);
    }
    #[test]
    fn cache_expires_and_evicts_jobs_and_orphan_archives() {
        let data = crate::editor::testing::temp_dir("artifacts");
        let store = Store::open(&data, 100).unwrap();
        let first = store
            .put(
                state(),
                "a".repeat(64),
                "unsafe\r\n/path",
                Some(vec![1, 2, 3]),
            )
            .unwrap();
        let id = artifact(&first).unwrap().artifact_id.clone();
        assert!(
            store
                .download(&id)
                .unwrap()
                .unwrap()
                .1
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        );
        for _ in 0..MAX_JOBS {
            store.put(state(), "a".repeat(64), "n", None).unwrap();
        }
        assert!(store.state(job_id(&first)).unwrap().is_none());
        assert!(store.download(&id).unwrap().is_none());
        let later = Store::open(&data, 100 + TTL_MS).unwrap();
        assert_eq!(later.records().unwrap().len(), MAX_JOBS);
        later.prune(0, false).unwrap();
        assert!(later.records().unwrap().is_empty());
        assert!(
            store
                .put(
                    state(),
                    "a".repeat(64),
                    "n",
                    Some(vec![0; MAX_ARTIFACT_BYTES as usize + 1])
                )
                .is_err()
        );
        let _ = fs::remove_dir_all(data);
    }
}
