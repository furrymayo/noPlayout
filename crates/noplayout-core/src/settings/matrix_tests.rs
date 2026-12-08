//! PLAN §7 M4 task 1 / E-054. Each case checks the HTTP view, actual running set,
//! persisted bytes and a NEW actor using the same filesystem, not just an error code.
use super::api_tests::get;

#[tokio::test]
async fn preview_setting_put_persists_and_reloads_true_false_and_null() {
    use super::api_tests::request;
    let dir = std::env::temp_dir().join(format!("preview-settings-{}", crate::new_token()));
    let disk = std::sync::Arc::new(super::fs::RealFs);
    std::fs::create_dir_all(&dir).unwrap();
    for setting in [
        serde_json::json!(true),
        serde_json::json!(false),
        serde_json::Value::Null,
    ] {
        let f = Fake::default();
        let (h, _) = SettingsStore::open(dir.clone(), disk.clone(), f.clone())
            .await
            .unwrap();
        let old = h.snapshot();
        let mut doc = value(&old.document);
        doc["ui"]["previewMonitors"] = setting.clone();
        let before = f.0.lock().unwrap().applied.len();
        let (status, _, _) = request(
            routes(h.clone()),
            "PUT",
            "/api/v1/settings",
            &format!("If-Match: \"{}\"\r\n", old.rev),
            &doc.to_string(),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            f.0.lock().unwrap().applied.len(),
            before,
            "preview preference never plans a channel/output step"
        );
        let bytes = std::fs::read(dir.join("settings.json")).unwrap();
        let persisted: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(persisted["ui"]["previewMonitors"], setting);
        h.close().await;
        let (reloaded, _) = SettingsStore::open(dir.clone(), disk.clone(), Fake::default())
            .await
            .unwrap();
        assert_eq!(
            value(&reloaded.snapshot().document)["ui"]["previewMonitors"],
            setting
        );
        reloaded.close().await;
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
use super::fs::RealFs;
use super::fs::{FaultFs, Op, SettingsFs};
use super::store_tests::{Fake, open};
use super::*;
use std::path::Path;
#[cfg(unix)]
use std::{path::PathBuf, sync::Arc};
fn value(doc: &Settings) -> serde_json::Value {
    serde_json::to_value(doc).unwrap()
}
fn stored(fs: &FaultFs, name: &str) -> Settings {
    serde_json::from_slice(&fs.read(&Path::new("profile").join(name)).unwrap()).unwrap()
}
async fn assert_view(h: &SettingsHandle, f: &Fake, doc: &Settings, rev: u64) {
    let view = get(h).await;
    assert_eq!(view.document, *doc);
    assert_eq!(view.rev, rev);
    assert_eq!(f.running(), RunningResources::from_settings(doc));
}
async fn next(fs: &FaultFs, doc: &Settings) {
    let (h, f) = open(fs).await;
    assert_view(&h, &f, doc, h.snapshot().rev).await;
    h.close().await;
}
fn rejected(fs: &FaultFs, reason: &str) {
    let files = fs.files();
    assert!(
        files
            .iter()
            .any(|(p, b)| p.extension().is_some_and(|e| e == "txt")
                && String::from_utf8_lossy(b).contains(reason))
    );
    assert!(
        files
            .keys()
            .any(|p| p.parent() == Some(Path::new("profile/rejected"))
                && p.extension().is_some_and(|e| e == "json"))
    );
}
async fn save_fault(op: Op) {
    let fs = FaultFs::default();
    let (h, f) = open(&fs).await;
    let old = get(&h).await;
    let mut doc = old.document.clone();
    doc.server.port += 1;
    doc.channels[0].format = crate::channelspec::FORMATS[1].1.into();
    let before = f.0.lock().unwrap().applied.len();
    fs.fail(
        op,
        if op == Op::Rename {
            "settings.json"
        } else {
            "settings.json.tmp"
        },
    );
    let e = h.put(old.rev, value(&doc), true).await.unwrap_err();
    assert_eq!(e.status, 503);
    assert_eq!(e.extra["outcome"], "saveFailedUndone", "GAP-E9 row 3");
    assert!(e.detail.contains("couldn't be saved"));
    assert_eq!(
        f.0.lock().unwrap().applied.len(),
        before + 2,
        "all resources applied before save fault"
    );
    assert_view(&h, &f, &old.document, old.rev).await;
    assert_eq!(stored(&fs, "settings.json"), old.document);
    assert_eq!(stored(&fs, "settings.last-good.json"), old.document);
    assert!(
        !fs.files()
            .keys()
            .any(|p| p.to_string_lossy().contains(".tmp-"))
    );
    rejected(&fs, "saving settings");
    h.close().await;
    next(&fs, &old.document).await;
}
#[tokio::test]
async fn settings_temp_write_failure_undoes_all_resources() {
    save_fault(Op::Write).await;
}
#[tokio::test]
async fn settings_temp_fsync_failure_undoes_all_resources() {
    save_fault(Op::SyncFile).await;
}
#[tokio::test]
async fn settings_rename_failure_undoes_all_resources() {
    save_fault(Op::Rename).await;
}
async fn pending_fault(op: Op) {
    let fs = FaultFs::default();
    let (h, f) = open(&fs).await;
    let old = get(&h).await;
    let mut doc = old.document.clone();
    doc.server.port += 1;
    let before = f.0.lock().unwrap().applied.len();
    fs.fail(
        op,
        if op == Op::Rename {
            "settings.pending.json"
        } else {
            "settings.pending.json.tmp"
        },
    );
    let e = h.put(old.rev, value(&doc), true).await.unwrap_err();
    assert_eq!(e.status, 503);
    assert_eq!(e.extra["outcome"], "pendingWriteFailed", "GAP-E9 row 2");
    assert_view(&h, &f, &old.document, old.rev).await;
    assert_eq!(f.0.lock().unwrap().applied.len(), before);
    assert_eq!(stored(&fs, "settings.json"), old.document);
    assert!(
        !fs.files()
            .contains_key(Path::new("profile/settings.pending.json"))
    );
    h.close().await;
    next(&fs, &old.document).await;
}
#[tokio::test]
async fn pending_fsync_failure_changes_nothing() {
    pending_fault(Op::SyncFile).await;
}
#[tokio::test]
async fn pending_rename_failure_changes_nothing() {
    pending_fault(Op::Rename).await;
}
#[tokio::test]
async fn directory_fsync_failure_commits_new_rev_warns_and_retries_every_five_seconds() {
    let fs = FaultFs::default();
    let (h, f) = open(&fs).await;
    let old = get(&h).await;
    let mut doc = old.document.clone();
    doc.server.port += 1;
    fs.fail_after(Op::SyncDir, "profile", 1); // first is the pending rename, second is commit.
    let result = h.put(old.rev, value(&doc), true).await.unwrap();
    assert_eq!(result.rev, old.rev + 1);
    assert_eq!(result.warnings[0].kind, WarningKind::DirFsync);
    assert_view(&h, &f, &doc, old.rev + 1).await;
    assert_eq!(stored(&fs, "settings.json"), doc);
    assert_eq!(stored(&fs, "settings.last-good.json"), old.document);
    assert!(
        fs.files()
            .contains_key(Path::new("profile/settings.pending.json"))
    );
    let count = fs
        .trace()
        .iter()
        .filter(|(op, _)| *op == Op::SyncDir)
        .count();
    tokio::time::sleep(std::time::Duration::from_millis(5200)).await;
    assert!(
        fs.trace()
            .iter()
            .filter(|(op, _)| *op == Op::SyncDir)
            .count()
            > count
    );
    assert!(get(&h).await.status.warnings.is_empty());
    assert_eq!(stored(&fs, "settings.last-good.json"), doc);
    h.close().await;
    next(&fs, &doc).await;
}
#[tokio::test]
async fn last_good_write_failure_is_committed_with_warning_next_start_repairs_it() {
    let fs = FaultFs::default();
    let (h, f) = open(&fs).await;
    let old = get(&h).await;
    let mut doc = old.document.clone();
    doc.server.port += 1;
    fs.fail(Op::Write, "settings.last-good.json.tmp");
    let result = h.put(old.rev, value(&doc), true).await.unwrap();
    assert_eq!(result.warnings[0].kind, WarningKind::LastGood);
    assert_view(&h, &f, &doc, old.rev + 1).await;
    assert_eq!(stored(&fs, "settings.json"), doc);
    assert_eq!(stored(&fs, "settings.last-good.json"), old.document);
    h.close().await;
    next(&fs, &doc).await;
    assert_eq!(stored(&fs, "settings.last-good.json"), doc);
}
#[tokio::test]
async fn pending_delete_failure_then_startup_hash_match_deletes_leftover_without_rejection() {
    let fs = FaultFs::default();
    let (h, f) = open(&fs).await;
    let old = get(&h).await;
    let mut doc = old.document.clone();
    doc.server.port += 1;
    fs.fail(Op::Remove, "settings.pending.json");
    h.put(old.rev, value(&doc), true).await.unwrap();
    assert_view(&h, &f, &doc, old.rev + 1).await;
    assert_eq!(stored(&fs, "settings.json"), doc);
    assert_eq!(stored(&fs, "settings.last-good.json"), doc);
    assert!(
        fs.files()
            .contains_key(Path::new("profile/settings.pending.json"))
    );
    h.close().await;
    let (fresh, r) = open(&fs).await;
    assert_view(&fresh, &r, &doc, fresh.snapshot().rev).await;
    assert!(fresh.snapshot().status.rejected.is_empty());
    assert!(
        !fs.files()
            .contains_key(Path::new("profile/settings.pending.json"))
    );
    fresh.close().await;
}
#[tokio::test]
async fn power_cut_discards_unconfirmed_rename_old_settings_and_interrupted_candidate_on_start() {
    let fs = FaultFs::default();
    let (h, f) = open(&fs).await;
    let old = get(&h).await;
    let mut doc = old.document.clone();
    doc.server.port += 1;
    fs.fail_after(Op::SyncDir, "profile", 1);
    let result = h.put(old.rev, value(&doc), true).await.unwrap();
    assert_eq!(result.warnings[0].kind, WarningKind::DirFsync);
    assert_view(&h, &f, &doc, old.rev + 1).await;
    assert_eq!(stored(&fs, "settings.json"), doc);
    assert!(
        fs.files()
            .contains_key(Path::new("profile/settings.pending.json"))
    );
    h.close().await;
    fs.power_cut();
    assert_eq!(stored(&fs, "settings.json"), old.document);
    next(&fs, &old.document).await;
    rejected(&fs, "interrupted apply");
}
#[tokio::test]
async fn crash_after_pending_write_keeps_old_view_resources_and_next_start_rejects_candidate() {
    let fs = FaultFs::default();
    let (h, f) = open(&fs).await;
    let old = get(&h).await;
    let mut doc = old.document.clone();
    doc.server.port += 1;
    fs.crash_after(Op::Rename, "settings.pending.json");
    assert_eq!(
        h.put(old.rev, value(&doc), true).await.unwrap_err().status,
        503
    );
    assert_view(&h, &f, &old.document, old.rev).await;
    assert_eq!(stored(&fs, "settings.json"), old.document);
    assert!(
        fs.files()
            .contains_key(Path::new("profile/settings.pending.json"))
    );
    next(&fs, &old.document).await;
    rejected(&fs, "interrupted apply");
}
#[tokio::test]
async fn crash_after_settings_rename_before_last_good_keeps_new_resources_and_next_start_loads_new()
{
    let fs = FaultFs::default();
    let (h, f) = open(&fs).await;
    let old = get(&h).await;
    let mut doc = old.document.clone();
    doc.server.port += 1;
    fs.crash_after(Op::Create, "settings.last-good.json.tmp");
    assert_eq!(
        h.put(old.rev, value(&doc), true).await.unwrap_err().status,
        503
    );
    assert_view(&h, &f, &doc, old.rev + 1).await;
    assert_eq!(stored(&fs, "settings.json"), doc);
    assert_eq!(stored(&fs, "settings.last-good.json"), old.document);
    assert!(
        fs.files()
            .contains_key(Path::new("profile/settings.pending.json"))
    );
    next(&fs, &doc).await;
    assert_eq!(stored(&fs, "settings.last-good.json"), doc);
}
#[tokio::test]
async fn failed_undo_reports_degraded_following_put_plans_running_set_and_reapply_clears() {
    let fs = FaultFs::default();
    let (h, f) = open(&fs).await;
    let old = get(&h).await;
    let mut doc = old.document.clone();
    doc.server.port += 1;
    doc.channels[0].format = crate::channelspec::FORMATS[1].1.into();
    doc.rosstalk.enabled = true;
    {
        let mut s = f.0.lock().unwrap();
        s.fail = Some("RossTalk, starting the listener".into());
        s.undo_fail = Some("Main, restarting the renderer".into());
    }
    let error = h.put(old.rev, value(&doc), true).await.unwrap_err();
    assert_eq!(error.status, 503);
    assert!(error.extra["degraded"].is_array());
    assert_eq!(error.extra["outcome"], "degraded", "GAP-E9 row 8");
    assert_eq!(
        error.extra["degraded"][0]["channelId"], "1",
        "D16: failed undo keeps structural channel identity"
    );
    let snapshot = get(&h).await;
    assert_eq!(snapshot.document, old.document);
    assert_eq!(snapshot.rev, old.rev);
    assert_eq!(h.degraded().len(), 1);
    assert!(
        h.degraded()
            .iter()
            .all(|d| !d.error.contains("Nothing changed")),
        "degraded errors must not claim rollback succeeded"
    );
    assert_eq!(f.running().listener, Some(old.document.server.clone()));
    assert_eq!(
        f.running().channels["1"].format,
        crate::channelspec::FORMATS[1].1
    );
    assert_eq!(stored(&fs, "settings.json"), old.document);
    rejected(&fs, "rollback:");
    doc.server = old.document.server.clone();
    f.0.lock().unwrap().fail = Some("RossTalk, starting the listener".into());
    let before = f.0.lock().unwrap().applied.len();
    assert_eq!(
        h.put(old.rev, value(&doc), true).await.unwrap_err().status,
        503
    );
    assert_eq!(
        f.0.lock().unwrap().applied.len(),
        before,
        "running channel already matches candidate; don't restart it again"
    );
    h.reapply().await.unwrap();
    assert!(h.degraded().is_empty());
    assert_view(&h, &f, &old.document, old.rev + 1).await;
    h.close().await;
    next(&fs, &old.document).await;
}
#[tokio::test]
async fn failed_step_that_cannot_restore_itself_is_degraded_not_nothing_changed() {
    let fs = FaultFs::default();
    let (h, f) = open(&fs).await;
    let old = get(&h).await;
    let mut doc = old.document.clone();
    doc.server.port += 1;
    {
        let mut s = f.0.lock().unwrap();
        s.fail = Some("Remote control, starting the listener".into());
        s.failed_internal_restore = true;
    }
    let error = h.put(old.rev, value(&doc), true).await.unwrap_err();
    assert_eq!(error.status, 503);
    assert!(error.extra["degraded"].is_array());
    let view = get(&h).await;
    assert_eq!(view.document, old.document);
    assert_eq!(view.rev, old.rev);
    assert_eq!(view.status.degraded.len(), 1);
    assert_eq!(f.running().listener, Some(doc.server));
    assert_eq!(stored(&fs, "settings.json"), old.document);
    h.reapply().await.unwrap();
    assert_view(&h, &f, &old.document, old.rev + 1).await;
    assert!(h.degraded().is_empty());
    h.close().await;
    next(&fs, &old.document).await;
}
#[tokio::test]
async fn degraded_channel_id_survives_failed_apply_and_status_export() {
    let fs = FaultFs::default();
    let (h, f) = open(&fs).await;
    let old = get(&h).await;
    let mut doc = old.document.clone();
    doc.channels[0].name = "Display".into();
    doc.channels[0].format = crate::channelspec::FORMATS[1].1.into();
    {
        let mut state = f.0.lock().unwrap();
        state.fail = Some("Display, restarting the renderer".into());
        state.failed_internal_restore = true;
    }
    let error = h.put(old.rev, value(&doc), true).await.unwrap_err();
    assert_eq!(error.extra["degraded"][0]["channelId"], "1");
    let status = crate::diagnostics::settings_status_for_export(&get(&h).await.status);
    assert_eq!(status["degraded"][0]["channelId"], "1");
    h.close().await;
}

#[cfg(unix)]
#[tokio::test]
async fn read_only_directory_refuses_pending_no_changes_then_next_start_loads_old() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("noplayout-settings-ro-{}", uuid::Uuid::now_v7()));
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700));
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let f = Fake::default();
    let (h, _) = SettingsStore::open(dir.clone(), Arc::new(RealFs), f.clone())
        .await
        .unwrap();
    let old = get(&h).await;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let mut doc = old.document.clone();
    doc.server.port += 1;
    assert_eq!(
        h.put(old.rev, value(&doc), true).await.unwrap_err().status,
        503
    );
    assert_view(&h, &f, &old.document, old.rev).await;
    assert_eq!(
        std::fs::read(dir.join("settings.json")).unwrap(),
        serde_json::to_vec_pretty(&old.document).unwrap()
    );
    h.close().await;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let r = Fake::default();
    let (fresh, _) = SettingsStore::open(dir, Arc::new(RealFs), r.clone())
        .await
        .unwrap();
    assert_view(&fresh, &r, &old.document, fresh.snapshot().rev).await;
    fresh.close().await;
}
