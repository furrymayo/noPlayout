//! Real filesystem/actor tests. No CEF, package generation or on-air claim.
use noplayout_core::designed::{Document, parse_document};
use noplayout_core::editor::{EditorError, EditorHandle};
use noplayout_core::settings::fs::RealFs;
use std::path::PathBuf;
use std::sync::Arc;

struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("noplayout-editor-{}", uuid::Uuid::now_v7())))
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn document() -> Document {
    parse_document(include_bytes!(
        "../../../fixtures/designed/contract-example/document.json"
    ))
    .unwrap()
}

#[tokio::test]
async fn create_is_private_revision_zero_and_survives_restart() {
    let root = Root::new();
    let handle = EditorHandle::open(root.0.clone(), Arc::new(RealFs))
        .await
        .unwrap();
    let doc = document();
    let resource = handle.create(doc.clone()).await.unwrap();
    assert_eq!(resource.id, doc.id);
    assert_eq!(resource.revision, 0);
    assert_eq!(resource.document, doc);
    assert!(handle.publications().await.unwrap().is_empty());
    assert_eq!(handle.list().await.unwrap().len(), 1);
    handle.close().await.unwrap();
    let reopened = EditorHandle::open(root.0.clone(), Arc::new(RealFs))
        .await
        .unwrap();
    assert_eq!(reopened.get(doc.id).await.unwrap(), resource);
    reopened.close().await.unwrap();
}

#[tokio::test]
async fn duplicate_has_new_portable_identity_and_never_publishes() {
    let root = Root::new();
    let handle = EditorHandle::open(root.0.clone(), Arc::new(RealFs))
        .await
        .unwrap();
    let source = handle.create(document()).await.unwrap();
    let copy = handle
        .duplicate(source.id.clone(), 0, "Copy".into())
        .await
        .unwrap();
    assert_ne!(copy.id, source.id);
    assert_eq!(copy.id, copy.document.id);
    assert_eq!(copy.document.name, "Copy");
    assert_eq!(copy.document.elements, source.document.elements);
    assert_eq!(copy.revision, 0);
    assert!(handle.publications().await.unwrap().is_empty());
    assert!(matches!(
        handle.duplicate(source.id, 1, "Copy".into()).await,
        Err(EditorError::Conflict {
            current_revision: 0
        })
    ));
    handle.close().await.unwrap();
}

#[tokio::test]
async fn invalid_candidate_and_duplicate_identity_touch_nothing() {
    let root = Root::new();
    let handle = EditorHandle::open(root.0.clone(), Arc::new(RealFs))
        .await
        .unwrap();
    let mut bad = document();
    bad.raster.width = 0;
    assert!(matches!(
        handle.create(bad).await,
        Err(EditorError::Invalid)
    ));
    assert!(handle.list().await.unwrap().is_empty());
    let first = handle.create(document()).await.unwrap();
    assert!(matches!(
        handle.create(first.document.clone()).await,
        Err(EditorError::Conflict { .. })
    ));
    assert_eq!(handle.get(first.id.clone()).await.unwrap(), first);
    handle.close().await.unwrap();
}

#[tokio::test]
async fn delete_checks_revision_and_keeps_tombstone_across_restart() {
    let root = Root::new();
    let handle = EditorHandle::open(root.0.clone(), Arc::new(RealFs))
        .await
        .unwrap();
    let resource = handle.create(document()).await.unwrap();
    assert!(matches!(
        handle.delete(resource.id.clone(), 2).await,
        Err(EditorError::Conflict {
            current_revision: 0
        })
    ));
    handle.delete(resource.id.clone(), 0).await.unwrap();
    assert!(matches!(
        handle.get(resource.id.clone()).await,
        Err(EditorError::NotFound)
    ));
    handle.close().await.unwrap();
    let reopened = EditorHandle::open(root.0.clone(), Arc::new(RealFs))
        .await
        .unwrap();
    assert!(reopened.list().await.unwrap().is_empty());
    assert!(matches!(
        reopened.create(resource.document).await,
        Err(EditorError::Conflict { .. })
    ));
    reopened.close().await.unwrap();
}

#[tokio::test]
async fn concurrent_creates_have_one_winner_and_dropped_reply_does_not_cancel_write() {
    let root = Root::new();
    let handle = EditorHandle::open(root.0.clone(), Arc::new(RealFs))
        .await
        .unwrap();
    let (a, b) = tokio::join!(handle.create(document()), handle.create(document()));
    assert_ne!(a.is_ok(), b.is_ok());
    assert_eq!(handle.list().await.unwrap().len(), 1);
    // Once enqueued the owner, not the HTTP task, owns the transaction.
    let mut doc = document();
    doc.id = "another".into();
    let mut pending = Box::pin(handle.create(doc));
    tokio::select! { biased; _ = &mut pending => {}, _ = tokio::task::yield_now() => {} }
    drop(pending);
    assert!(handle.get("another".into()).await.is_ok());
    handle.close().await.unwrap();
}

#[tokio::test]
async fn portable_id_is_never_used_as_a_host_path() {
    let root = Root::new();
    let handle = EditorHandle::open(root.0.clone(), Arc::new(RealFs))
        .await
        .unwrap();
    let mut doc = document();
    doc.id = "../../outside".into();
    let created = handle.create(doc).await.unwrap();
    assert_eq!(handle.get(created.id).await.unwrap().revision, 0);
    let entries = std::fs::read_dir(root.0.join("designed")).unwrap();
    for entry in entries {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert_eq!(name.len(), 64);
        assert!(name.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    handle.close().await.unwrap();
}
