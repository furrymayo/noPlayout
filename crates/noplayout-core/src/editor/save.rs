//! Save is publication (ADR 0146 §3–4, ADR 0159). One transaction: validate the WHOLE
//! candidate → capture the clean thumbnail → build the package in memory → publish it as an
//! immutable library version → commit the document record (revision + package hash, the one
//! atomic commit point) → tell playout so rundown items re-pin on their next load/TAKE.
//!
//! Nothing here touches a channel: the on-air instance keeps its pinned version; the editor
//! renderer that captures the thumbnail is a separate low-priority process (ADR 0145).
use crate::designed::Document;
use crate::designed::api::{ChecklistStatus, DocumentResource, ExportChecklist, Issue};
use crate::editor::package::{self, ResolvedFont, Sources};
use crate::editor::runtime::RuntimeArtifact;
use crate::editor::{EditorError, EditorHandle};
use crate::library::Library;
use crate::playout::PlayoutHandle;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use uuid::Uuid;
mod capture;
pub use capture::ProductionThumbnailer;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The clean full-raster PNG of a document's In terminal state with default data (ADR 0145
/// §9: no reference, guides, handles or hidden filter). The editor renderer role implements
/// it; a build without one answers `Err`, and Save fails closed with that Issue.
pub trait Thumbnailer: Send + Sync {
    fn capture(&self, document: &Document) -> BoxFuture<'_, Result<Vec<u8>, Issue>>;
}

/// No editor renderer: every capture is refused with a plain reason (never a placeholder).
pub struct NoThumbnailer;
impl Thumbnailer for NoThumbnailer {
    fn capture(&self, _document: &Document) -> BoxFuture<'_, Result<Vec<u8>, Issue>> {
        Box::pin(async {
            Err(Issue {
                reason_code: "thumbnailUnavailable".into(),
                reason: package::wording::THUMBNAIL_UNAVAILABLE.into(),
                r#where: "Package".into(),
                technical: Some("no editor renderer is available to capture it".into()),
                schema_path: None,
            })
        })
    }
}

/// Content-addressed editor uploads (assets, imported fonts) by hash; `None` when unknown.
pub type AssetSource = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;
pub type FontSource = Arc<dyn Fn(&str) -> Option<ResolvedFont> + Send + Sync>;

#[derive(Debug)]
pub enum SaveError {
    /// Missing document, moved revision, invalid candidate, store busy/unavailable/storage.
    Editor(EditorError),
    /// The candidate cannot become a package: the fail-closed checklist and plain Issues.
    Rejected {
        checklist: ExportChecklist,
        issues: Vec<Issue>,
    },
    /// The library refused or failed to store the built package (nothing was committed).
    Publish(String),
}
impl From<EditorError> for SaveError {
    fn from(e: EditorError) -> Self {
        Self::Editor(e)
    }
}

#[derive(Debug, Clone)]
pub struct Saved {
    pub resource: DocumentResource,
    pub package_hash: String,
    /// The library's stable graphic id for this document (rundown items name it).
    pub graphic_id: Option<Uuid>,
    /// Rundown items of the open show that re-pinned to the new version.
    pub repinned_items: Vec<Uuid>,
    /// Build warnings (none unless font fallback is allowed).
    pub issues: Vec<Issue>,
}

/// Everything Save needs; one per engine, shared by the route.
pub struct Saver {
    editor: EditorHandle,
    library: Library,
    staging: PathBuf,
    runtime: RuntimeArtifact,
    thumbnailer: Arc<dyn Thumbnailer>,
    assets: AssetSource,
    fonts: FontSource,
    playout: Arc<OnceLock<PlayoutHandle>>,
}

impl std::fmt::Debug for Saver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saver")
            .field("staging", &self.staging)
            .field("runtime", &self.runtime)
            .finish_non_exhaustive()
    }
}

impl Saver {
    /// `staging` must be outside the library root (the package is imported from it).
    pub fn new(
        editor: EditorHandle,
        library: Library,
        staging: PathBuf,
        runtime: RuntimeArtifact,
        thumbnailer: Arc<dyn Thumbnailer>,
        playout: Arc<OnceLock<PlayoutHandle>>,
    ) -> Self {
        // The engine stages under <editor>/staging. Read the separate upload store by hash;
        // references never participate in Save or export. Tests may still inject resolvers.
        let upload_root = staging.parent().map(std::path::Path::to_path_buf);
        let font_root = upload_root.clone();
        Self {
            editor,
            library,
            staging,
            runtime,
            thumbnailer,
            assets: Arc::new(move |hash| {
                super::uploads::Uploads::open(upload_root.as_ref()?)
                    .ok()?
                    .asset(hash)
                    .ok()
                    .flatten()
            }),
            fonts: Arc::new(move |hash| {
                super::uploads::Uploads::open(font_root.as_ref()?)
                    .ok()?
                    .font(hash)
                    .ok()
                    .flatten()
            }),
            playout,
        }
    }
    pub fn with_assets(mut self, assets: AssetSource) -> Self {
        self.assets = assets;
        self
    }
    pub fn with_fonts(mut self, fonts: FontSource) -> Self {
        self.fonts = fonts;
        self
    }

    /// Tell playout about every publication the store already holds (engine start, after
    /// playout opened its last show): a show saved before a Save re-pins on open/TAKE too
    /// (ADR 0146 §4). Best effort; a graphic the library no longer has is skipped.
    pub async fn announce_publications(&self) {
        let Some(playout) = self.playout.get().cloned() else {
            return;
        };
        let publications = match self.editor.publications().await {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(error = %e, "publications could not be read for playout");
                return;
            }
        };
        let library = self.library.clone();
        let hashes: Vec<String> = publications.into_iter().map(|p| p.package_hash).collect();
        let Ok(resolved) = tokio::task::spawn_blocking(move || {
            hashes
                .into_iter()
                .filter_map(|hash| {
                    library
                        .graphic_id_of(&hash)
                        .ok()
                        .flatten()
                        .map(|id| (id, hash))
                })
                .collect::<Vec<_>>()
        })
        .await
        else {
            return;
        };
        for (graphic_id, hash) in resolved {
            if let Err(e) = playout.graphic_published(graphic_id, hash).await {
                tracing::warn!(error = %e, graphic = %graphic_id, "publication not announced to playout");
            }
        }
    }

    /// Save `document` as revision `base + 1` of `id`. A gesture never publishes; this does.
    pub async fn save(
        &self,
        id: String,
        base: u64,
        document: Document,
    ) -> Result<Saved, SaveError> {
        // 1. The whole candidate, before anything is touched (ADR 0146 §3).
        if document.id != id || document.validate().is_err() {
            return Err(EditorError::Invalid.into());
        }
        // 2. A moved base fails before the expensive work; the commit re-checks atomically.
        let current = self.editor.get(id.clone()).await?;
        if current.revision != base {
            return Err(EditorError::Conflict {
                current_revision: current.revision,
            }
            .into());
        }
        if !self.runtime.is_playable() {
            return Err(SaveError::Rejected {
                checklist: ExportChecklist {
                    manifest_valid: ChecklistStatus::Fail,
                    no_external_dependencies: ChecklistStatus::Pending,
                    thumbnail_rendered: ChecklistStatus::Pending,
                    font_embedding: ChecklistStatus::Pending,
                },
                issues: vec![Issue {
                    reason_code: "runtimeUnavailable".into(),
                    reason: package::wording::RUNTIME_UNAVAILABLE.into(),
                    r#where: "Package".into(),
                    technical: Some(format!(
                        "embedded runtime status {:?}",
                        self.runtime.status()
                    )),
                    schema_path: None,
                }],
            });
        }
        // 3. The clean thumbnail (ADR 0145 §9); no renderer means no Save, never a placeholder.
        let thumbnail = match self.thumbnailer.capture(&document).await {
            Ok(png) => png,
            Err(issue) => {
                return Err(SaveError::Rejected {
                    checklist: ExportChecklist {
                        manifest_valid: ChecklistStatus::Pending,
                        no_external_dependencies: ChecklistStatus::Pending,
                        thumbnail_rendered: ChecklistStatus::Fail,
                        font_embedding: ChecklistStatus::Pending,
                    },
                    issues: vec![issue],
                });
            }
        };
        // 4–5. Build in memory, then publish through the library (blocking file work).
        let revision = base + 1;
        let runtime = self.runtime.clone();
        let assets = self.assets.clone();
        let fonts = self.fonts.clone();
        let library = self.library.clone();
        let staging = self.staging.clone();
        let candidate = document.clone();
        let published = tokio::task::spawn_blocking(move || {
            let asset = |hash: &str| assets(hash);
            let font = |hash: &str| fonts(hash);
            let built = package::build(&Sources {
                document: &candidate,
                revision,
                runtime: &runtime,
                thumbnail_png: &thumbnail,
                asset: &asset,
                font: &font,
                // Save publishes exactly what the designer sees; a font that cannot be
                // embedded is a refusal, not a silent substitution (ADR 0147 §8).
                allow_font_fallback: false,
            })
            .map_err(|e| SaveError::Rejected {
                checklist: e.checklist,
                issues: e.issues,
            })?;
            let version = package::publish(&built, &staging, &library)
                .map_err(|e| SaveError::Publish(e.to_string()))?;
            // The publication marker lives in the library index (ADR 0146 §4): playout derives
            // "newest publication of this graphic" from it on every show open, so a show
            // opened after an engine restart re-pins too. Failing to mark is a failed Save:
            // the version stays in the library unused, like a conflict at the commit point.
            library
                .mark_publication(&version.content_hash)
                .map_err(|e| SaveError::Publish(e.to_string()))?;
            let graphic_id = library.graphic_id_of(&version.content_hash).ok().flatten();
            Ok::<_, SaveError>((version.content_hash, graphic_id, built.issues))
        })
        .await
        .map_err(|_| SaveError::Editor(EditorError::Unavailable))??;
        let (package_hash, graphic_id, issues) = published;
        // 6. The commit point. A conflict here leaves an unused immutable version behind.
        let resource = self
            .editor
            .commit(id, base, document, package_hash.clone())
            .await?;
        // 7. Playout re-pins rundown items on this graphic (ADR 0146 §4). Failure to reach
        // playout does not undo a committed Save; the next load resolves anyway.
        let mut repinned_items = Vec::new();
        if let (Some(playout), Some(graphic_id)) = (self.playout.get(), graphic_id) {
            match playout
                .graphic_published(graphic_id, package_hash.clone())
                .await
            {
                Ok(items) => repinned_items = items,
                Err(e) => {
                    tracing::warn!(error = %e, graphic = %graphic_id, "publication not announced to playout");
                }
            }
        }
        Ok(Saved {
            resource,
            package_hash,
            graphic_id,
            repinned_items,
            issues,
        })
    }
}

#[cfg(test)]
mod tests;
