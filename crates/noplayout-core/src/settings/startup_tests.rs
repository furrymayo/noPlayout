use super::*;
use super::{
    api_tests::get,
    fs::{FaultFs, Op, SettingsFs, atomic_write},
    store_tests::{Fake, open},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
#[tokio::test]
async fn harness_startup_keeps_environment_resources_while_loading_other_settings() {
    let fs = FaultFs::default();
    let mut saved = Settings::default();
    saved.channels[0].name = "Saved channel".into();
    saved.ui.clock24h = false;
    seed(&fs, "settings.json", &serde_json::to_vec(&saved).unwrap());
    let fake = Fake::default();
    let mut environment = RunningResources::from_settings(&Settings::default());
    environment.channels.get_mut("1").unwrap().name = "Environment channel".into();
    fake.0.lock().unwrap().running = environment.clone();
    let (h, report) = SettingsStore::open_in_mode(
        PathBuf::from("profile"),
        Arc::new(fs),
        fake.clone(),
        SettingsMode::Harness,
    )
    .await
    .unwrap();
    assert_eq!(report.running, environment);
    assert_eq!(h.snapshot().document, saved);
    assert!(h.snapshot().status.harness_mode);
    assert_eq!(h.snapshot().status.loaded_from, LoadedFrom::Settings);
    let mut next = saved.clone();
    next.ui.clock24h = true;
    h.put(h.snapshot().rev, serde_json::to_value(next).unwrap(), false)
        .await
        .unwrap();
    h.reapply().await.unwrap();
    assert_eq!(fake.running(), environment);
    assert!(fake.0.lock().unwrap().applied.is_empty());
    h.close().await;
}

fn seed(fs: &FaultFs, name: &str, bytes: &[u8]) {
    fs.mkdir(Path::new("profile")).unwrap();
    atomic_write(fs, &Path::new("profile").join(name), bytes).unwrap();
}
#[tokio::test]
async fn startup_apply_failure_uses_last_successfully_applied_not_merely_parsed() {
    let fs = FaultFs::default();
    let old = Settings::default();
    let mut bad = old.clone();
    bad.channels[0].name = "Video Board".into();
    seed(&fs, "settings.json", &serde_json::to_vec(&bad).unwrap());
    seed(
        &fs,
        "settings.last-good.json",
        &serde_json::to_vec(&old).unwrap(),
    );
    let r = Fake::default();
    r.0.lock().unwrap().fail = Some("Video Board, starting the channel".into());
    let (h, _) = SettingsStore::open(PathBuf::from("profile"), Arc::new(fs.clone()), r.clone())
        .await
        .unwrap();
    let view = get(&h).await;
    assert_eq!(view.document, old);
    assert_eq!(view.status.loaded_from, LoadedFrom::LastGood);
    assert_eq!(r.running(), RunningResources::from_settings(&old));
    assert_eq!(
        serde_json::from_slice::<Settings>(
            &fs.read(Path::new("profile/settings.last-good.json"))
                .unwrap()
        )
        .unwrap(),
        old
    );
    assert_eq!(view.status.rejected.len(), 1);
    h.close().await;
    let (fresh, r) = open(&fs).await;
    assert_eq!(get(&fresh).await.document, old);
    assert_eq!(r.running(), RunningResources::from_settings(&old));
    fresh.close().await;
}
#[tokio::test]
async fn future_version_without_supported_last_good_runs_defaults_without_overwriting() {
    let fs = FaultFs::default();
    let newer = br#"{"schemaVersion":44,"anything":"kept"}"#;
    seed(&fs, "settings.json", newer);
    let (h, _) = open(&fs).await;
    let view = get(&h).await;
    assert_eq!(view.document, Settings::default());
    assert!(view.status.newer_version_held);
    assert_eq!(view.status.loaded_from, LoadedFrom::Defaults);
    fs.fail(Op::Write, "settings.v44");
    assert_eq!(h.replace_newer(view.rev).await.unwrap_err().status, 503);
    assert!(h.snapshot().status.newer_version_held);
    assert_eq!(h.snapshot().rev, view.rev);
    assert_eq!(fs.read(Path::new("profile/settings.json")).unwrap(), newer);
    h.close().await;
    let (fresh, _) = open(&fs).await;
    assert!(get(&fresh).await.status.newer_version_held);
    fresh.close().await;
}
#[tokio::test]
async fn invalid_put_keeps_revision_resources_disk_and_next_start_unchanged() {
    let fs = FaultFs::default();
    let (h, r) = open(&fs).await;
    let old = get(&h).await;
    let files = fs.files();
    let mut v = serde_json::to_value(&old.document).unwrap();
    v["channels"][0]["layers"] = serde_json::json!(0);
    let p = h.put(old.rev, v, false).await.unwrap_err();
    assert_eq!(p.status, 422);
    assert_eq!(p.extra["errors"][0]["path"], "/channels/0/layers");
    let view = get(&h).await;
    assert_eq!(view.document, old.document);
    assert_eq!(view.rev, old.rev);
    assert_eq!(r.running(), RunningResources::from_settings(&old.document));
    assert_eq!(fs.files(), files);
    h.close().await;
    let (fresh, _) = open(&fs).await;
    assert_eq!(get(&fresh).await.document, old.document);
    fresh.close().await;
}
#[tokio::test]
async fn abandoned_atomic_temps_are_cleaned_at_start_but_unknown_files_stay() {
    let fs = FaultFs::default();
    let (h, _) = open(&fs).await;
    h.close().await;
    let temp = format!(
        "profile/settings.last-good.json.tmp-{}",
        uuid::Uuid::now_v7()
    );
    fs.create(Path::new(&temp)).unwrap();
    fs.write(Path::new(&temp), b"truncated").unwrap();
    fs.create(Path::new("profile/other.tmp-do-not-touch"))
        .unwrap();
    let (fresh, _) = open(&fs).await;
    assert!(!fs.files().contains_key(Path::new(&temp)));
    assert!(
        fs.files()
            .contains_key(Path::new("profile/other.tmp-do-not-touch"))
    );
    fresh.close().await;
}
