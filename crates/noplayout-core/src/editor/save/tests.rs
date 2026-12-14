//! Save = publish, end to end on a real store and library with a fake thumbnail capture: the
//! transaction order, the commit point, the refusals and the playout announcement.
use super::*;
use crate::editor::testing::{
    PLAYABLE_RUNTIME, example_asset, example_document, solid_png, temp_dir,
};
use crate::settings::fs::RealFs;
use std::sync::Mutex;

/// A capture that answers a solid full-raster PNG, counting calls; or refuses.
struct FakeCapture {
    calls: Mutex<u32>,
    refuse: bool,
}
impl Thumbnailer for FakeCapture {
    fn capture(&self, document: &Document) -> BoxFuture<'_, Result<Vec<u8>, Issue>> {
        *self.calls.lock().unwrap() += 1;
        let (w, h) = (document.raster.width, document.raster.height);
        let refuse = self.refuse;
        Box::pin(async move {
            if refuse {
                return Err(Issue {
                    reason_code: "captureTimeout".into(),
                    reason: package::wording::THUMBNAIL_INVALID.into(),
                    r#where: "Package".into(),
                    technical: None,
                    schema_path: None,
                });
            }
            Ok(solid_png(w, h, [1, 2, 3]))
        })
    }
}

struct Fixture {
    root: PathBuf,
    editor: EditorHandle,
    library: Library,
    playout: Arc<OnceLock<PlayoutHandle>>,
}
impl Fixture {
    async fn new() -> Self {
        let root = temp_dir("save");
        let editor = EditorHandle::open(root.join("editor"), Arc::new(RealFs))
            .await
            .unwrap();
        let library = Library::open(root.join("library")).unwrap();
        Self {
            root,
            editor,
            library,
            playout: Arc::new(OnceLock::new()),
        }
    }
    fn saver(&self, runtime: &str, capture: Arc<FakeCapture>) -> Saver {
        Saver::new(
            self.editor.clone(),
            self.library.clone(),
            self.root.join("staging"),
            RuntimeArtifact::from_code(runtime),
            capture,
            self.playout.clone(),
        )
        .with_assets(Arc::new(|hash: &str| {
            (hash == "9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3")
                .then(example_asset)
        }))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn capture(refuse: bool) -> Arc<FakeCapture> {
    Arc::new(FakeCapture {
        calls: Mutex::new(0),
        refuse,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn save_publishes_an_immutable_version_and_commits_revision_plus_package_hash() {
    let fx = Fixture::new().await;
    let capture = capture(false);
    let saver = fx.saver(PLAYABLE_RUNTIME, capture.clone());
    let document = example_document();
    let created = fx.editor.create(document.clone()).await.unwrap();
    assert_eq!(created.revision, 0);

    let saved = saver
        .save(document.id.clone(), 0, document.clone())
        .await
        .unwrap();
    assert_eq!(saved.resource.revision, 1);
    assert_eq!(saved.resource.document, document);
    assert_eq!(*capture.calls.lock().unwrap(), 1);
    // The library holds exactly that version, grouped under the document's manifest id.
    let graphics = fx.library.graphics().unwrap();
    assert_eq!(graphics.len(), 1);
    assert_eq!(graphics[0].manifest_id, document.id);
    assert_eq!(Some(graphics[0].id), saved.graphic_id);
    assert_eq!(
        fx.library.current_version_of(graphics[0].id).as_deref(),
        Some(saved.package_hash.as_str())
    );
    // The commit point: one publication, revision 1, that hash.
    let publications = fx.editor.publications().await.unwrap();
    assert_eq!(publications.len(), 1);
    assert_eq!(publications[0].document_id, document.id);
    assert_eq!(publications[0].document_revision, 1);
    assert_eq!(publications[0].package_hash, saved.package_hash);
    assert!(saved.repinned_items.is_empty(), "no playout service yet");

    // A second Save with a change publishes another version; the first one stays.
    let mut changed = document.clone();
    changed.name = "Renamed".into();
    let again = saver.save(document.id.clone(), 1, changed).await.unwrap();
    assert_eq!(again.resource.revision, 2);
    assert_ne!(again.package_hash, saved.package_hash);
    let graphics = fx.library.graphics().unwrap();
    assert_eq!(graphics.len(), 1, "same graphic, two versions");
    assert_eq!(graphics[0].versions.len(), 2);
    assert_eq!(
        fx.library.current_version_of(graphics[0].id).as_deref(),
        Some(again.package_hash.as_str())
    );
    // Saving the same content again is still a new revision, so a new version: the manifest
    // carries the revision (ADR 0147 §2). The library groups all three under one graphic.
    let same = saver
        .save(document.id.clone(), 2, again.resource.document.clone())
        .await
        .unwrap();
    assert_eq!(same.resource.revision, 3);
    assert_ne!(same.package_hash, again.package_hash);
    let graphics = fx.library.graphics().unwrap();
    assert_eq!(graphics.len(), 1);
    assert_eq!(graphics[0].versions.len(), 3);
    assert_eq!(
        fx.editor.publications().await.unwrap().len(),
        1,
        "one per document"
    );
    fx.editor.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn save_refuses_a_moved_base_an_invalid_candidate_and_an_unknown_document() {
    let fx = Fixture::new().await;
    let capture = capture(false);
    let saver = fx.saver(PLAYABLE_RUNTIME, capture.clone());
    let document = example_document();
    fx.editor.create(document.clone()).await.unwrap();
    saver
        .save(document.id.clone(), 0, document.clone())
        .await
        .unwrap();
    // Stale base: 409 with the current revision, before any capture or build.
    match saver.save(document.id.clone(), 0, document.clone()).await {
        Err(SaveError::Editor(EditorError::Conflict { current_revision })) => {
            assert_eq!(current_revision, 1)
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        *capture.calls.lock().unwrap(),
        1,
        "no capture for a conflict"
    );
    // Id mismatch is invalid.
    let mut other = document.clone();
    other.id = "other-id".into();
    assert!(matches!(
        saver.save(document.id.clone(), 1, other).await,
        Err(SaveError::Editor(EditorError::Invalid))
    ));
    // An unknown document.
    let mut unknown = document.clone();
    unknown.id = "nobody".into();
    assert!(matches!(
        saver.save("nobody".into(), 0, unknown).await,
        Err(SaveError::Editor(EditorError::NotFound))
    ));
    assert_eq!(fx.editor.publications().await.unwrap().len(), 1);
    fx.editor.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn save_fails_closed_without_a_thumbnail_or_a_playable_runtime_and_commits_nothing() {
    let fx = Fixture::new().await;
    let document = example_document();
    fx.editor.create(document.clone()).await.unwrap();
    // No capture: rejected on the thumbnail line, nothing published or committed.
    let saver = fx.saver(PLAYABLE_RUNTIME, capture(true));
    match saver.save(document.id.clone(), 0, document.clone()).await {
        Err(SaveError::Rejected { checklist, issues }) => {
            assert_eq!(checklist.thumbnail_rendered, ChecklistStatus::Fail);
            assert_eq!(issues[0].reason_code, "captureTimeout");
        }
        other => panic!("{other:?}"),
    }
    // The production default without an editor renderer says so plainly.
    let saver = Saver::new(
        fx.editor.clone(),
        fx.library.clone(),
        fx.root.join("staging"),
        RuntimeArtifact::from_code(PLAYABLE_RUNTIME),
        Arc::new(NoThumbnailer),
        fx.playout.clone(),
    );
    match saver.save(document.id.clone(), 0, document.clone()).await {
        Err(SaveError::Rejected { issues, .. }) => {
            assert_eq!(issues[0].reason_code, "thumbnailUnavailable");
        }
        other => panic!("{other:?}"),
    }
    // A stub runtime is refused before capture.
    let stub = capture(false);
    let saver = fx.saver("export default class extends HTMLElement {}", stub.clone());
    match saver.save(document.id.clone(), 0, document.clone()).await {
        Err(SaveError::Rejected { checklist, issues }) => {
            assert_eq!(checklist.manifest_valid, ChecklistStatus::Fail);
            assert_eq!(issues[0].reason_code, "runtimeUnavailable");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(*stub.calls.lock().unwrap(), 0);
    // A missing asset is a build refusal.
    let saver = Saver::new(
        fx.editor.clone(),
        fx.library.clone(),
        fx.root.join("staging"),
        RuntimeArtifact::from_code(PLAYABLE_RUNTIME),
        capture(false),
        fx.playout.clone(),
    );
    match saver.save(document.id.clone(), 0, document.clone()).await {
        Err(SaveError::Rejected { issues, .. }) => {
            assert!(
                issues.iter().any(|i| i.reason_code == "assetMissing"),
                "{issues:?}"
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(fx.library.graphics().unwrap().is_empty());
    assert!(fx.editor.publications().await.unwrap().is_empty());
    assert_eq!(
        fx.editor.get(document.id.clone()).await.unwrap().revision,
        0
    );
    fx.editor.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn production_thumbnailer_unavailable_refuses_save_and_changes_no_revision_or_library() {
    let fx = Fixture::new().await;
    let doc = example_document();
    fx.editor.create(doc.clone()).await.unwrap();
    let thumbnailer = super::ProductionThumbnailer::new(
        None,
        fx.root.join("editor"),
        RuntimeArtifact::from_code(PLAYABLE_RUNTIME),
    );
    let saver = Saver::new(
        fx.editor.clone(),
        fx.library.clone(),
        fx.root.join("staging"),
        RuntimeArtifact::from_code(PLAYABLE_RUNTIME),
        Arc::new(thumbnailer),
        fx.playout.clone(),
    );
    match saver.save(doc.id.clone(), 0, doc.clone()).await {
        Err(SaveError::Rejected { checklist, issues }) => {
            assert_eq!(checklist.thumbnail_rendered, ChecklistStatus::Fail);
            assert_eq!(issues[0].reason_code, "thumbnailUnavailable");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(fx.editor.get(doc.id).await.unwrap().revision, 0);
    assert!(fx.library.graphics().unwrap().is_empty());
    assert!(fx.editor.publications().await.unwrap().is_empty());
    fx.editor.close().await.unwrap();
}
