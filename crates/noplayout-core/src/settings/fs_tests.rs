use super::fs::*;
use std::path::Path;
#[test]
fn atomic_file_write_distinguishes_before_rename_from_after_rename_failure() {
    let fs = FaultFs::default();
    let dir = Path::new("profile");
    let path = dir.join("settings.json");
    fs.mkdir(dir).unwrap();
    atomic_write(&fs, &path, b"old").unwrap();
    fs.fail(Op::SyncFile, "settings.json.tmp");
    assert!(!atomic_write(&fs, &path, b"bad").unwrap_err().committed);
    assert_eq!(fs.read(&path).unwrap(), b"old");
    fs.fail(Op::SyncDir, "profile");
    assert!(atomic_write(&fs, &path, b"new").unwrap_err().committed);
    assert_eq!(fs.read(&path).unwrap(), b"new");
    fs.power_cut();
    assert_eq!(fs.read(&path).unwrap(), b"old");
}
#[test]
fn real_files_are_private_and_replacement_is_atomic() {
    let dir = std::env::temp_dir().join(format!("noplayout-settings-{}", uuid::Uuid::now_v7()));
    let fs = RealFs;
    fs.mkdir(&dir).unwrap();
    let path = dir.join("settings.json");
    atomic_write(&fs, &path, b"one").unwrap();
    atomic_write(&fs, &path, b"two").unwrap();
    assert_eq!(fs.read(&path).unwrap(), b"two");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}
