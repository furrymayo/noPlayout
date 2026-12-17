//! One bounded blocking owner for private authoring documents. The atomic record is the
//! future publication commit point; revision zero is NEVER a playable library package.
use crate::designed::{
    Document, MAX_DOCUMENT_BYTES,
    api::{DocumentResource, DocumentRow},
};
use crate::settings::fs::{SettingsFs, atomic_write};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

const RECORD_LIMIT: u64 = MAX_DOCUMENT_BYTES as u64 + 4096;
const MAX_DOCUMENTS: usize = 4096;
const MAILBOX_SIZE: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditorError {
    #[error("document not found")]
    NotFound,
    #[error("document changed")]
    Conflict { current_revision: u64 },
    #[error("invalid document")]
    Invalid,
    #[error("editor queue full")]
    Busy,
    #[error("editor unavailable")]
    Unavailable,
    #[error("document storage failed")]
    Storage,
    #[error("document committed but directory sync failed")]
    Durability { current_revision: u64 },
    #[error("publication is in use or unavailable")]
    PublicationUnavailable,
}
type Result<T> = std::result::Result<T, EditorError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Publication {
    pub document_id: String,
    pub document_revision: u64,
    pub package_hash: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    format_version: u32,
    resource: DocumentResource,
    publication: Option<Publication>,
    deleted: bool,
}
struct Store {
    root: PathBuf,
    fs: Arc<dyn SettingsFs>,
    keys: BTreeSet<String>,
}
fn key(id: &str) -> String {
    Sha256::digest(id.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
fn is_key(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn storage(error: impl std::fmt::Display) -> EditorError {
    tracing::error!(operation = "editor document storage", reason = %error, "editor operation failed");
    EditorError::Storage
}
impl Store {
    fn open(data: PathBuf, fs: Arc<dyn SettingsFs>) -> Result<Self> {
        let root = data.join("designed");
        fs.mkdir(&root).map_err(storage)?;
        let mut store = Self {
            root,
            fs,
            keys: BTreeSet::new(),
        };
        for path in store.fs.list(&store.root).map_err(storage)? {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_key(name) {
                continue;
            }
            if store.keys.len() >= MAX_DOCUMENTS {
                return Err(EditorError::Storage);
            }
            // No fallback overwrites a corrupt or future-version document. Keep original bytes
            // untouched; the service fails closed pending an explicit recovery operation.
            // A never-committed New can leave its directory behind. Ignore only an
            // absent current AND absent backup, never permission/corruption failures.
            if let Err(error) = store.fs.len(&store.record_path(name)) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    return Err(storage(error));
                }
                match store
                    .fs
                    .len(&store.root.join(name).join("document.last-good.json"))
                {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(storage(e)),
                    Ok(_) => return Err(EditorError::Storage),
                }
            }
            store.read_key(name)?;
            store.keys.insert(name.into());
        }
        Ok(store)
    }
    fn record_path(&self, key: &str) -> PathBuf {
        self.root.join(key).join("document.json")
    }
    fn read_key(&self, key: &str) -> Result<Record> {
        let path = self.record_path(key);
        if self.fs.len(&path).map_err(storage)? > RECORD_LIMIT {
            return Err(EditorError::Storage);
        }
        let bytes = self.fs.read(&path).map_err(storage)?;
        if bytes.len() as u64 > RECORD_LIMIT {
            return Err(EditorError::Storage);
        }
        let record: Record = serde_json::from_slice(&bytes).map_err(storage)?;
        if record.format_version != 1
            || record.resource.id != record.resource.document.id
            || self::key(&record.resource.id) != key
        {
            return Err(EditorError::Storage);
        }
        record.resource.document.validate().map_err(storage)?;
        match &record.publication {
            None if record.resource.revision == 0 => {}
            Some(p)
                if p.document_id == record.resource.id
                    && p.document_revision == record.resource.revision
                    && p.document_revision > 0
                    && is_key(&p.package_hash) => {}
            _ => return Err(EditorError::Storage),
        }
        Ok(record)
    }
    fn read(&self, id: &str) -> Result<Record> {
        let key = key(id);
        if !self.keys.contains(&key) {
            return Err(EditorError::NotFound);
        }
        let record = self.read_key(&key)?;
        if record.resource.id != id || record.deleted {
            return Err(EditorError::NotFound);
        }
        Ok(record)
    }
    fn write(&mut self, next: Record, old: Option<&Record>) -> Result<DocumentResource> {
        let key = key(&next.resource.id);
        let directory = self.root.join(&key);
        self.fs.mkdir(&directory).map_err(storage)?;
        // Persist the parent directory entry before the child record's commit point.
        self.fs.sync_dir(&self.root).map_err(storage)?;
        if let Some(old) = old {
            let bytes = serde_json::to_vec(old).map_err(storage)?;
            atomic_write(
                self.fs.as_ref(),
                &directory.join("document.last-good.json"),
                &bytes,
            )
            .map_err(storage)?;
        }
        let bytes = serde_json::to_vec(&next).map_err(storage)?;
        let outcome = atomic_write(self.fs.as_ref(), &self.record_path(&key), &bytes);
        match outcome {
            Ok(()) => {
                self.keys.insert(key);
                Ok(next.resource)
            }
            Err(e) if e.committed => {
                self.keys.insert(key);
                tracing::error!(operation = "editor document commit", revision = next.resource.revision, reason = %e, "directory sync failed after commit");
                Err(EditorError::Durability {
                    current_revision: next.resource.revision,
                })
            }
            Err(e) => Err(storage(e)),
        }
    }
    fn create(&mut self, document: Document) -> Result<DocumentResource> {
        document.validate().map_err(|_| EditorError::Invalid)?;
        let key = key(&document.id);
        if self.keys.contains(&key) {
            return Err(EditorError::Conflict {
                current_revision: self.read_key(&key)?.resource.revision,
            });
        }
        if self.keys.len() >= MAX_DOCUMENTS {
            return Err(EditorError::Busy);
        }
        let resource = DocumentResource {
            id: document.id.clone(),
            document,
            revision: 0,
        };
        self.write(
            Record {
                format_version: 1,
                resource,
                publication: None,
                deleted: false,
            },
            None,
        )
    }
    fn at_revision(&self, id: &str, revision: u64) -> Result<Record> {
        let record = self.read(id)?;
        if record.resource.revision != revision {
            return Err(EditorError::Conflict {
                current_revision: record.resource.revision,
            });
        }
        Ok(record)
    }
    fn duplicate(&mut self, id: String, revision: u64, name: String) -> Result<DocumentResource> {
        let mut doc = self.at_revision(&id, revision)?.resource.document;
        doc.id = uuid::Uuid::now_v7().to_string();
        doc.name = name;
        self.create(doc)
    }
    /// The Save commit point (ADR 0146 §3, ADR 0159): the package is already an immutable,
    /// synced library version; this one atomic record write makes `document` revision
    /// `base + 1` the saved base and binds it to `package_hash`. A moved revision is a
    /// conflict (the published version stays an unused immutable blob).
    fn commit(
        &mut self,
        id: String,
        base: u64,
        document: Document,
        package_hash: String,
    ) -> Result<DocumentResource> {
        let old = self.at_revision(&id, base)?;
        if document.id != id || document.validate().is_err() || !is_key(&package_hash) {
            return Err(EditorError::Invalid);
        }
        let revision = base + 1;
        let next = Record {
            format_version: 1,
            resource: DocumentResource {
                id: id.clone(),
                document,
                revision,
            },
            publication: Some(Publication {
                document_id: id,
                document_revision: revision,
                package_hash,
            }),
            deleted: false,
        };
        self.write(next, Some(&old))
    }
    fn rename_private(&mut self, id: String, base: u64, name: String) -> Result<DocumentResource> {
        let old = self.at_revision(&id, base)?;
        if old.publication.is_some() {
            return Err(EditorError::PublicationUnavailable);
        }
        let mut next = old.clone();
        next.resource.document.name = name;
        next.resource
            .document
            .validate()
            .map_err(|_| EditorError::Invalid)?;
        self.write(next, Some(&old))
    }
    fn delete(&mut self, id: String, revision: u64) -> Result<()> {
        let old = self.at_revision(&id, revision)?;
        // TODO(M5-E): saved deletion must query playout's rundown/on-air usage through its
        // actor before committing. Fail closed, never bypass the existing in-use rule; STATUS.md.
        if old.publication.is_some() {
            return Err(EditorError::PublicationUnavailable);
        }
        let mut next = old.clone();
        next.deleted = true;
        self.write(next, Some(&old))?;
        Ok(())
    }
    fn list(&self) -> Result<Vec<DocumentRow>> {
        let mut rows = Vec::new();
        for key in &self.keys {
            let record = self.read_key(key)?;
            if !record.deleted {
                rows.push(DocumentRow {
                    id: record.resource.id,
                    name: record.resource.document.name,
                    revision: record.resource.revision,
                    thumbnail_url: None,
                });
            }
        }
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(rows)
    }
    fn publications(&self) -> Result<Vec<Publication>> {
        let mut publications = Vec::new();
        for key in &self.keys {
            let record = self.read_key(key)?;
            if !record.deleted
                && let Some(publication) = record.publication
            {
                publications.push(publication);
            }
        }
        Ok(publications)
    }
}

enum Command {
    Create(Box<Document>, oneshot::Sender<Result<DocumentResource>>),
    Get(String, oneshot::Sender<Result<DocumentResource>>),
    List(oneshot::Sender<Result<Vec<DocumentRow>>>),
    Duplicate(
        String,
        u64,
        String,
        oneshot::Sender<Result<DocumentResource>>,
    ),
    RenamePrivate(
        String,
        u64,
        String,
        oneshot::Sender<Result<DocumentResource>>,
    ),
    Delete(String, u64, oneshot::Sender<Result<()>>),
    Commit(
        String,
        u64,
        Box<Document>,
        String,
        oneshot::Sender<Result<DocumentResource>>,
    ),
    Publications(oneshot::Sender<Result<Vec<Publication>>>),
    Close(oneshot::Sender<()>),
}
/// Cloneable bounded mailbox. Blocking disk/schema work never runs on an action/HTTP worker.
/// Integrator must open exactly once per engine data directory and share this handle.
#[derive(Clone)]
pub struct EditorHandle {
    tx: mpsc::Sender<Command>,
}
impl EditorHandle {
    pub async fn open(data: PathBuf, fs: Arc<dyn SettingsFs>) -> Result<Self> {
        let mut store = tokio::task::spawn_blocking(move || Store::open(data, fs))
            .await
            .map_err(storage)??;
        let (tx, mut rx) = mpsc::channel(MAILBOX_SIZE);
        std::thread::Builder::new()
            .name("editor-documents".into())
            .spawn(move || {
                while let Some(command) = rx.blocking_recv() {
                    match command {
                        Command::Create(doc, reply) => {
                            let _ = reply.send(store.create(*doc));
                        }
                        Command::Get(id, reply) => {
                            let _ = reply.send(store.read(&id).map(|r| r.resource));
                        }
                        Command::List(reply) => {
                            let _ = reply.send(store.list());
                        }
                        Command::Duplicate(id, revision, name, reply) => {
                            let _ = reply.send(store.duplicate(id, revision, name));
                        }
                        Command::RenamePrivate(id, base, name, reply) => {
                            let _ = reply.send(store.rename_private(id, base, name));
                        }
                        Command::Delete(id, revision, reply) => {
                            let _ = reply.send(store.delete(id, revision));
                        }
                        Command::Commit(id, base, document, hash, reply) => {
                            let _ = reply.send(store.commit(id, base, *document, hash));
                        }
                        Command::Publications(reply) => {
                            let _ = reply.send(store.publications());
                        }
                        Command::Close(reply) => {
                            let _ = reply.send(());
                            break;
                        }
                    }
                }
            })
            .map_err(storage)?;
        Ok(Self { tx })
    }
    async fn request<T>(
        &self,
        make: impl FnOnce(oneshot::Sender<Result<T>>) -> Command,
    ) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        self.tx.try_send(make(tx)).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => EditorError::Busy,
            mpsc::error::TrySendError::Closed(_) => EditorError::Unavailable,
        })?;
        rx.await.map_err(|_| EditorError::Unavailable)?
    }
    pub async fn create(&self, document: Document) -> Result<DocumentResource> {
        self.request(|r| Command::Create(Box::new(document), r))
            .await
    }
    pub async fn get(&self, id: String) -> Result<DocumentResource> {
        self.request(|r| Command::Get(id, r)).await
    }
    pub async fn list(&self) -> Result<Vec<DocumentRow>> {
        self.request(Command::List).await
    }
    pub async fn duplicate(
        &self,
        id: String,
        revision: u64,
        name: String,
    ) -> Result<DocumentResource> {
        self.request(|r| Command::Duplicate(id, revision, name, r))
            .await
    }
    /// Rename a private revision-zero draft without publishing it. Published renames use Saver.
    pub async fn rename_private(
        &self,
        id: String,
        base: u64,
        name: String,
    ) -> Result<DocumentResource> {
        self.request(|r| Command::RenamePrivate(id, base, name, r))
            .await
    }
    pub async fn delete(&self, id: String, revision: u64) -> Result<()> {
        self.request(|r| Command::Delete(id, revision, r)).await
    }
    /// Save's commit point: see [`Store::commit`]. Callers publish the package first.
    pub async fn commit(
        &self,
        id: String,
        base: u64,
        document: Document,
        package_hash: String,
    ) -> Result<DocumentResource> {
        self.request(|r| Command::Commit(id, base, Box::new(document), package_hash, r))
            .await
    }
    pub async fn publications(&self) -> Result<Vec<Publication>> {
        self.request(Command::Publications).await
    }
    pub async fn close(&self) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Command::Close(tx))
            .await
            .map_err(|_| EditorError::Unavailable)?;
        rx.await.map_err(|_| EditorError::Unavailable)
    }
}

#[cfg(test)]
mod tests;
