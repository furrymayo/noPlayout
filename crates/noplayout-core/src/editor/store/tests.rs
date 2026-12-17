use super::*;
use crate::settings::fs::{FaultFs, Op};
fn doc() -> Document {
    crate::designed::parse_document(include_bytes!(
        "../../../../../fixtures/designed/contract-example/document.json"
    ))
    .unwrap()
}
// Settings' fault filesystem intentionally models files, not directory entries. Supply the
// directory listing semantics required by the nested document store, without changing it.
#[derive(Clone)]
struct TreeFs(FaultFs);
macro_rules! forward {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $out:ty;)*) => {$(
        fn $name(&self, $($arg: $ty),*) -> std::io::Result<$out> { self.0.$name($($arg),*) }
    )*};
}
impl SettingsFs for TreeFs {
    forward! {
        create(path: &std::path::Path) -> ();
        write(path: &std::path::Path, bytes: &[u8]) -> ();
        sync_file(path: &std::path::Path) -> ();
        rename(from: &std::path::Path, to: &std::path::Path) -> ();
        sync_dir(path: &std::path::Path) -> ();
        read(path: &std::path::Path) -> Vec<u8>;
        len(path: &std::path::Path) -> u64;
        modified(path: &std::path::Path) -> std::time::SystemTime;
        remove(path: &std::path::Path) -> ();
        mkdir(path: &std::path::Path) -> ();
    }
    fn list(&self, path: &std::path::Path) -> std::io::Result<Vec<PathBuf>> {
        self.0.list(path)?; // preserve injected List failures
        let mut entries = BTreeSet::new();
        for file in self.0.files().keys() {
            if let Ok(relative) = file.strip_prefix(path)
                && let Some(first) = relative.components().next()
            {
                entries.insert(path.join(first));
            }
        }
        Ok(entries.into_iter().collect())
    }
}
fn test_fs(fs: &FaultFs) -> Arc<dyn SettingsFs> {
    Arc::new(TreeFs(fs.clone()))
}
fn setup() -> (FaultFs, Store) {
    let fs = FaultFs::default();
    let store = Store::open(PathBuf::from("profile"), test_fs(&fs)).unwrap();
    (fs, store)
}
#[test]
fn abandoned_uncommitted_directory_is_not_a_document() {
    let (fs, mut store) = setup();
    // An interrupted first create can leave a directory and temp but no commit record.
    let key = key(&doc().id);
    let temp = store.root.join(&key).join("document.json.tmp-abandoned");
    fs.create(&temp).unwrap();
    fs.write(&temp, b"partial").unwrap();
    fs.sync_file(&temp).unwrap();
    fs.sync_dir(temp.parent().unwrap()).unwrap();
    let reopened = Store::open(PathBuf::from("profile"), test_fs(&fs)).unwrap();
    assert!(reopened.list().unwrap().is_empty());
    assert!(store.create(doc()).is_ok());
}
#[test]
fn create_write_failures_do_not_publish_partial_document() {
    for op in [Op::Create, Op::Write, Op::SyncFile, Op::Rename] {
        let (fs, mut store) = setup();
        fs.fail(op, "document.json");
        assert_eq!(store.create(doc()), Err(EditorError::Storage));
        assert!(store.list().unwrap().is_empty());
        assert!(store.publications().unwrap().is_empty());
        assert!(
            !fs.files()
                .keys()
                .any(|p| p.to_string_lossy().contains(".tmp-"))
        );
        assert!(store.create(doc()).is_ok());
    }
}
#[test]
fn tombstone_before_rename_failure_keeps_original_and_backup() {
    for op in [Op::Write, Op::SyncFile, Op::Rename] {
        let (fs, mut store) = setup();
        let original = store.create(doc()).unwrap();
        fs.fail(op, "document.json");
        assert_eq!(
            store.delete(original.id.clone(), 0),
            Err(EditorError::Storage)
        );
        assert_eq!(store.read(&original.id).unwrap().resource, original);
        fs.power_cut();
        let reopened = Store::open(PathBuf::from("profile"), test_fs(&fs)).unwrap();
        assert_eq!(reopened.read(&original.id).unwrap().resource, original);
    }
}
#[test]
fn directory_sync_after_commit_never_reverts_in_memory() {
    let (fs, mut store) = setup();
    let original = store.create(doc()).unwrap();
    // write() syncs the parent, backup atomic_write syncs the child, then the commit sync.
    fs.fail_after(Op::SyncDir, &key(&original.id), 1);
    assert_eq!(
        store.delete(original.id.clone(), 0),
        Err(EditorError::Durability {
            current_revision: 0
        })
    );
    assert!(matches!(
        store.read(&original.id),
        Err(EditorError::NotFound)
    ));
    // A power loss may retain old OR new record, but neither has a mismatched publication.
    fs.power_cut();
    let reopened = Store::open(PathBuf::from("profile"), test_fs(&fs)).unwrap();
    assert_eq!(reopened.read(&original.id).unwrap().resource, original);
}
#[test]
fn corrupt_future_and_oversized_records_fail_closed_without_rewriting() {
    for replacement in [
        b"{broken".to_vec(),
        b"{\"formatVersion\":2}".to_vec(),
        vec![b' '; RECORD_LIMIT as usize + 1],
    ] {
        let (fs, mut store) = setup();
        let original = store.create(doc()).unwrap();
        let path = store.record_path(&key(&original.id));
        fs.write(&path, &replacement).unwrap();
        let before = fs.files();
        assert!(Store::open(PathBuf::from("profile"), test_fs(&fs)).is_err());
        assert_eq!(fs.files(), before);
    }
}
#[test]
fn readonly_failure_keeps_draft_unchanged() {
    let (fs, mut store) = setup();
    let original = store.create(doc()).unwrap();
    fs.read_only(true);
    assert_eq!(
        store.delete(original.id.clone(), 0),
        Err(EditorError::Storage)
    );
    assert_eq!(store.read(&original.id).unwrap().resource, original);
}
