//! Harness-only atomic receipts; failure leaves the previous complete name intact.
use std::{fs, io, path::Path};
pub(super) fn write_with(
    root: &Path,
    name: &str,
    writer: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> Result<(), String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if Path::new(name).components().count() != 1
        || !Path::new(name)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err("unsafe receipt name".into());
    }
    let temporary = root.join(format!(
        ".{name}.pending-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| e.to_string())?;
    let result = writer(&mut file).and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temporary, root.join(name)));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(|e| e.to_string())
}
pub(super) fn json(root: &Path, name: &str, value: &serde_json::Value) -> Result<(), String> {
    use std::io::Write;
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    write_with(root, name, |f| f.write_all(&bytes))
}
#[test]
fn failed_receipt_write_never_exposes_partial_final() {
    use std::io::Write;
    let root = std::env::temp_dir().join(format!("m5-receipt-atomic-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Remove(std::path::PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(root.clone());
    fs::write(root.join("receipt.json"), b"original").unwrap();
    assert!(
        write_with(&root, "receipt.json", |file| {
            file.write_all(b"partial")?;
            Err(io::Error::from(io::ErrorKind::StorageFull))
        })
        .is_err()
    );
    assert_eq!(fs::read(root.join("receipt.json")).unwrap(), b"original");
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
}
