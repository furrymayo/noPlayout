use super::fs::{FaultFs, Op, SettingsFs, atomic_write};
use super::*;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
#[derive(Default)]
pub(super) struct FakeState {
    pub running: RunningResources,
    /// Fail the next step with this label once.
    pub fail: Option<String>,
    /// Fail every step with this label (a port another program keeps).
    pub fail_every: Option<String>,
    pub failed_internal_restore: bool,
    pub undo_fail: Option<String>,
    pub applied: Vec<Step>,
    pub onair: usize,
}
#[derive(Clone, Default)]
pub(super) struct Fake(pub Arc<Mutex<FakeState>>);
impl SettingsResources for Fake {
    type Applied = (Step, RunningResources);
    fn running(&self) -> RunningResources {
        self.0.lock().unwrap().running.clone()
    }
    fn onair_count(&self, _: &str) -> usize {
        self.0.lock().unwrap().onair
    }
    async fn apply(&mut self, step: Step) -> Result<Self::Applied, StepError> {
        let mut s = self.0.lock().unwrap();
        if s.fail_every.as_ref() == Some(&step.label()) {
            return Err("Port 8686 is already used by another program.".into());
        }
        if s.fail.as_ref() == Some(&step.label()) {
            s.fail = None;
            if s.failed_internal_restore {
                set(&mut s.running, &step);
            }
            return Err("the name is in use on the network.".into());
        }
        let old = s.running.clone();
        s.applied.push(step.clone());
        set(&mut s.running, &step);
        Ok((step, old))
    }
    async fn undo(&mut self, (step, old): Self::Applied) -> Result<(), StepError> {
        let mut s = self.0.lock().unwrap();
        if s.undo_fail.as_ref() == Some(&step.label()) {
            s.undo_fail = None;
            return Err("the old setting couldn't be restored.".into());
        }
        match step {
            Step::Listener(_) => s.running.listener = old.listener,
            Step::RossTalk(..) => s.running.rosstalk = old.rosstalk,
            Step::ChannelRemove(id) => {
                if let Some(c) = old.channels.get(&id) {
                    s.running.channels.insert(id, c.clone());
                } else {
                    s.running.channels.remove(&id);
                }
            }
            Step::ChannelAdd(c) | Step::ChannelRestart(c) | Step::ChannelReconfigure(c) => {
                if let Some(old) = old.channels.get(&c.id) {
                    s.running.channels.insert(c.id, old.clone());
                } else {
                    s.running.channels.remove(&c.id);
                }
            }
        }
        Ok(())
    }
    fn commit(&mut self, _: Self::Applied) {}
}
fn set(r: &mut RunningResources, step: &Step) {
    match step {
        Step::Listener(s) => r.listener = Some(s.clone()),
        Step::ChannelAdd(c) | Step::ChannelRestart(c) | Step::ChannelReconfigure(c) => {
            r.channels.insert(c.id.clone(), c.clone());
        }
        Step::ChannelRemove(id) => {
            r.channels.remove(id);
        }
        Step::RossTalk(s, _) => r.rosstalk = Some(s.clone()),
    }
}
fn value(d: &Settings) -> serde_json::Value {
    serde_json::to_value(d).unwrap()
}
fn stored(fs: &FaultFs, file: &str) -> Settings {
    parse_document(
        serde_json::from_slice(&fs.read(&Path::new("profile").join(file)).unwrap()).unwrap(),
    )
    .unwrap()
}
pub(super) async fn open(fs: &FaultFs) -> (SettingsHandle, Fake) {
    let fake = Fake::default();
    let (h, _) = SettingsStore::open(PathBuf::from("profile"), Arc::new(fs.clone()), fake.clone())
        .await
        .unwrap();
    (h, fake)
}
async fn check(h: &SettingsHandle, fake: &Fake, doc: &Settings, rev: u64) {
    let snapshot = super::api_tests::get(h).await;
    assert_eq!(snapshot.document, *doc);
    assert_eq!(snapshot.rev, rev);
    assert!(plan(&fake.running(), doc).is_empty());
}
#[tokio::test]
async fn clean_profile_creates_last_good_on_first_successful_startup_apply() {
    let fs = FaultFs::default();
    let (h, fake) = open(&fs).await;
    let doc = Settings::default();
    let rev = h.snapshot().rev;
    check(&h, &fake, &doc, rev).await;
    assert_eq!(h.snapshot().status.loaded_from, LoadedFrom::Defaults);
    assert_eq!(stored(&fs, "settings.json"), doc);
    assert_eq!(stored(&fs, "settings.last-good.json"), doc);
    h.close().await;
    let (fresh, resources) = open(&fs).await;
    check(&fresh, &resources, &doc, fresh.snapshot().rev).await;
    assert_eq!(fresh.snapshot().status.loaded_from, LoadedFrom::Settings);
    fresh.close().await;
}
#[tokio::test]
async fn pending_write_fails_before_any_resource_changes() {
    let fs = FaultFs::default();
    let (h, fake) = open(&fs).await;
    let old = h.snapshot();
    let mut candidate = old.document.clone();
    candidate.server.port += 1;
    fs.fail(Op::Write, "settings.pending.json.tmp");
    let error = h.put(old.rev, value(&candidate), false).await.unwrap_err();
    assert_eq!(error.status, 503);
    assert_eq!(error.extra["outcome"], "pendingWriteFailed", "GAP-E9 row 2");
    check(&h, &fake, &old.document, old.rev).await;
    assert_eq!(stored(&fs, "settings.json"), old.document);
    assert!(
        !fs.files()
            .keys()
            .any(|p| p.to_string_lossy().contains("tmp"))
    );
    h.close().await;
    let (fresh, resources) = open(&fs).await;
    check(&fresh, &resources, &old.document, fresh.snapshot().rev).await;
    fresh.close().await;
}
#[tokio::test]
async fn two_concurrent_writers_commit_once_and_one_gets_409() {
    let fs = FaultFs::default();
    let (h, fake) = open(&fs).await;
    let old = h.snapshot();
    let mut candidate = old.document.clone();
    candidate.ui.clock24h = false;
    let mut events = h.subscribe();
    let (a, b) = tokio::join!(
        h.put(old.rev, value(&candidate), false),
        h.put(old.rev, value(&candidate), false)
    );
    assert!(a.is_ok() ^ b.is_ok());
    assert_eq!(a.err().or_else(|| b.err()).unwrap().status, 409);
    assert_eq!(events.recv().await.unwrap().rev, old.rev + 1);
    assert!(events.try_recv().is_err());
    check(&h, &fake, &candidate, old.rev + 1).await;
    assert_eq!(stored(&fs, "settings.json"), candidate);
    assert_eq!(stored(&fs, "settings.last-good.json"), candidate);
    h.close().await;
    let (fresh, resources) = open(&fs).await;
    check(&fresh, &resources, &candidate, fresh.snapshot().rev).await;
    fresh.close().await;
}
fn seed(fs: &FaultFs, name: &str, data: &[u8]) {
    fs.mkdir(Path::new("profile")).unwrap();
    atomic_write(fs, &Path::new("profile").join(name), data).unwrap();
}
async fn rejected_startup(data: &[u8]) {
    let fs = FaultFs::default();
    let old = Settings::default();
    seed(
        &fs,
        "settings.last-good.json",
        &serde_json::to_vec_pretty(&old).unwrap(),
    );
    seed(&fs, "settings.json", data);
    let (h, fake) = open(&fs).await;
    check(&h, &fake, &old, h.snapshot().rev).await;
    assert_eq!(h.snapshot().status.loaded_from, LoadedFrom::LastGood);
    assert_eq!(h.snapshot().status.rejected.len(), 1);
    assert!(
        fs.files()
            .iter()
            .any(|(p, b)| p.parent() == Some(Path::new("profile/rejected")) && b == data)
    );
    assert_eq!(stored(&fs, "settings.json"), old);
    h.close().await;
    let (fresh, resources) = open(&fs).await;
    check(&fresh, &resources, &old, fresh.snapshot().rev).await;
    fresh.close().await;
}
#[tokio::test]
async fn truncated_file_loads_last_good_and_archives_original_bytes() {
    rejected_startup(b"{\"schemaVersion\":1,").await;
}
#[tokio::test]
async fn invalid_value_loads_last_good_and_archives_original_bytes() {
    let mut bad = Settings::default();
    bad.channels[0].layers = 0;
    rejected_startup(&serde_json::to_vec(&bad).unwrap()).await;
}
/// R1-6: Reapply with nothing to do (empty plan, no degraded entries, no warnings) returns the
/// current revision and writes nothing, so an autosave in flight keeps its ETag.
#[tokio::test]
async fn reapply_with_nothing_to_do_keeps_the_revision_and_writes_nothing() {
    let fs = FaultFs::default();
    let (h, fake) = open(&fs).await;
    let before = h.snapshot();
    let files = fs.files();
    let writes = |fs: &FaultFs| {
        fs.trace()
            .iter()
            .filter(|(op, _)| matches!(op, Op::Create | Op::Write | Op::Rename | Op::Remove))
            .count()
    };
    let n = writes(&fs);
    let result = h.reapply().await.unwrap();
    assert_eq!(result.rev, before.rev);
    assert!(result.warnings.is_empty());
    assert_eq!(h.snapshot().rev, before.rev);
    assert_eq!(fs.files(), files, "a no-op reapply wrote a file");
    assert_eq!(writes(&fs), n, "a no-op reapply touched the filesystem");
    check(&h, &fake, &before.document, before.rev).await;
    h.close().await;
}

/// R1-9: removing a channel with graphics on air needs the same 428 confirmation a restart
/// does, with the same confirm flag and `restartNeeded` field.
#[tokio::test]
async fn removing_an_onair_channel_needs_the_restart_confirmation() {
    let fs = FaultFs::default();
    let (h, fake) = open(&fs).await;
    let mut two = h.snapshot().document.clone();
    let mut second = two.channels[0].clone();
    second.id = "2".into();
    second.name = "Video Board".into();
    two.channels.push(second);
    let rev = h.snapshot().rev;
    let rev = h.put(rev, value(&two), false).await.unwrap().rev;
    fake.0.lock().unwrap().onair = 3;
    let mut one = two.clone();
    one.channels.pop();
    let problem = h.put(rev, value(&one), false).await.unwrap_err();
    assert_eq!(problem.status, 428);
    assert_eq!(
        problem.detail,
        REMOVE_ONAIR_CONFIRMATION.replace("{n}", "2")
    );
    assert_eq!(
        problem.extra["restartNeeded"],
        serde_json::json!([{"channel":"2","name":"Video Board","onAir":3}])
    );
    assert_eq!(
        h.snapshot().rev,
        rev,
        "a refused confirmation changes nothing"
    );
    assert_eq!(fake.running().channels.len(), 2);
    let applied = h.put(rev, value(&one), true).await.unwrap();
    assert_eq!(applied.rev, rev + 1);
    assert_eq!(fake.running().channels.len(), 1);
    h.close().await;
}

fn migrate_v0(mut v: serde_json::Value) -> Result<serde_json::Value, String> {
    v["schemaVersion"] = serde_json::json!(1);
    Ok(v)
}
const MIGRATIONS: &[Migration] = &[(0, migrate_v0)];
async fn migration_open(fs: &FaultFs) -> (SettingsHandle, Fake) {
    let fake = Fake::default();
    let (h, _) = SettingsStore::open_with_migrations(
        PathBuf::from("profile"),
        Arc::new(fs.clone()),
        fake.clone(),
        MIGRATIONS,
    )
    .await
    .unwrap();
    (h, fake)
}
#[tokio::test]
async fn old_version_migrated_only_after_backup_written_and_synced() {
    let fs = FaultFs::default();
    let mut v = value(&Settings::default());
    v["schemaVersion"] = serde_json::json!(0);
    let bytes = serde_json::to_vec(&v).unwrap();
    seed(&fs, "settings.json", &bytes);
    let (h, fake) = migration_open(&fs).await;
    let doc = Settings::default();
    check(&h, &fake, &doc, h.snapshot().rev).await;
    assert_eq!(
        h.snapshot().status.migrated.as_ref().unwrap().from_version,
        0
    );
    assert!(
        fs.files()
            .iter()
            .any(|(p, b)| p.parent() == Some(Path::new("profile/backups")) && *b == bytes)
    );
    let trace = fs.trace();
    let backup = trace
        .iter()
        .position(|(op, p)| *op == Op::Rename && p.parent() == Some(Path::new("profile/backups")))
        .unwrap();
    let save = trace
        .iter()
        .rposition(|(op, p)| *op == Op::Rename && p.file_name().unwrap() == "settings.json")
        .unwrap();
    assert!(backup < save);
    assert_eq!(stored(&fs, "settings.json"), doc);
    h.close().await;
    let (fresh, resources) = open(&fs).await;
    check(&fresh, &resources, &doc, fresh.snapshot().rev).await;
    fresh.close().await;
}
#[tokio::test]
async fn old_version_migration_fails_validation_original_and_backup_stay() {
    let fs = FaultFs::default();
    let doc = Settings::default();
    seed(
        &fs,
        "settings.last-good.json",
        &serde_json::to_vec_pretty(&doc).unwrap(),
    );
    let mut v = value(&doc);
    v["schemaVersion"] = serde_json::json!(0);
    v["channels"][0]["layers"] = serde_json::json!(0);
    let bytes = serde_json::to_vec(&v).unwrap();
    seed(&fs, "settings.json", &bytes);
    let (h, fake) = migration_open(&fs).await;
    check(&h, &fake, &doc, h.snapshot().rev).await;
    assert_eq!(h.snapshot().status.loaded_from, LoadedFrom::LastGood);
    assert_eq!(fs.read(Path::new("profile/settings.json")).unwrap(), bytes);
    assert!(
        fs.files()
            .iter()
            .any(|(p, b)| p.parent() == Some(Path::new("profile/backups")) && *b == bytes)
    );
    h.close().await;
    let (fresh, resources) = migration_open(&fs).await;
    check(&fresh, &resources, &doc, fresh.snapshot().rev).await;
    fresh.close().await;
}
#[tokio::test]
async fn future_version_refused_never_overwritten_and_replace_newer_backs_up_first() {
    let fs = FaultFs::default();
    let doc = Settings::default();
    seed(
        &fs,
        "settings.last-good.json",
        &serde_json::to_vec_pretty(&doc).unwrap(),
    );
    let mut v = value(&doc);
    v["schemaVersion"] = serde_json::json!(999);
    v["future"] = serde_json::json!({"keep": true});
    let bytes = serde_json::to_vec(&v).unwrap();
    seed(&fs, "settings.json", &bytes);
    let (h, fake) = open(&fs).await;
    check(&h, &fake, &doc, h.snapshot().rev).await;
    assert!(h.snapshot().status.newer_version_held);
    let rev = h.snapshot().rev;
    assert_eq!(
        h.put(rev, value(&doc), false).await.unwrap_err().status,
        409
    );
    assert_eq!(fs.read(Path::new("profile/settings.json")).unwrap(), bytes);
    h.close().await;
    let (h, fake) = open(&fs).await;
    check(&h, &fake, &doc, h.snapshot().rev).await;
    assert!(h.snapshot().status.newer_version_held);
    let rev = h.snapshot().rev;
    assert_eq!(h.replace_newer(rev - 1).await.unwrap_err().status, 409);
    h.replace_newer(rev).await.unwrap();
    check(&h, &fake, &doc, rev + 1).await;
    assert!(!h.snapshot().status.newer_version_held);
    assert_eq!(stored(&fs, "settings.json"), doc);
    assert!(
        fs.files()
            .iter()
            .any(|(p, b)| p.parent() == Some(Path::new("profile/backups")) && *b == bytes)
    );
    h.close().await;
    let (fresh, resources) = open(&fs).await;
    check(&fresh, &resources, &doc, fresh.snapshot().rev).await;
    assert!(!fresh.snapshot().status.newer_version_held);
    fresh.close().await;
}

/// GAP-E9 (UI.md §4.1 row 8): `status.runningNow` lists every resource against the saved
/// document from the actual running set, and a failed step's 503 says `stepFailed` (row 1).
#[tokio::test]
async fn running_now_follows_the_running_set_and_a_failed_step_is_step_failed() {
    let fs = FaultFs::default();
    let (h, fake) = open(&fs).await;
    let rows = h.snapshot().status.running_now;
    assert_eq!(
        rows,
        vec![
            RunningNow {
                resource: "Main".into(),
                as_saved: true,
                note: None
            },
            RunningNow {
                resource: "Remote control".into(),
                as_saved: true,
                note: None
            },
            RunningNow {
                resource: "RossTalk".into(),
                as_saved: true,
                note: None
            },
        ]
    );
    let old = h.snapshot();
    let mut doc = old.document.clone();
    doc.server.port += 1;
    doc.channels.push(super::Channel {
        id: "2".into(),
        name: "Video Board".into(),
        ..doc.channels[0].clone()
    });
    {
        let mut s = fake.0.lock().unwrap();
        s.fail = Some("Video Board, starting the channel".into());
        // The failed channel start leaves the channel running (row 8 material).
        s.failed_internal_restore = true;
    }
    let error = h.put(old.rev, value(&doc), true).await.unwrap_err();
    assert_eq!(error.status, 503);
    assert_eq!(error.extra["outcome"], "degraded", "{error:?}");
    let rows = h.snapshot().status.running_now;
    assert_eq!(rows[0].resource, "Main");
    assert!(rows[0].as_saved);
    let board = rows.iter().find(|r| r.resource == "Video Board").unwrap();
    assert_eq!(
        (board.as_saved, board.note.as_deref()),
        (false, Some("not in the saved settings")),
        "{rows:?}"
    );
    let remote = rows
        .iter()
        .find(|r| r.resource == "Remote control")
        .unwrap();
    assert!(remote.as_saved, "the listener step was undone: {rows:?}");
    // A plain failed step (every undo fine) is row 1; a listener found running on another port
    // than the saved one reads "on port N".
    fake.0.lock().unwrap().failed_internal_restore = false;
    h.reapply().await.unwrap();
    let old = h.snapshot();
    {
        let mut s = fake.0.lock().unwrap();
        s.fail = Some("Video Board, starting the channel".into());
        s.running.listener = Some(doc.server.clone());
    }
    let error = h.put(old.rev, value(&doc), true).await.unwrap_err();
    assert_eq!(error.status, 503);
    assert_eq!(error.extra["outcome"], "stepFailed", "{error:?}");
    assert!(
        error.extra["step"]
            .as_str()
            .unwrap()
            .starts_with("Video Board")
    );
    let rows = h.snapshot().status.running_now;
    let remote = rows
        .iter()
        .find(|r| r.resource == "Remote control")
        .unwrap();
    assert_eq!(
        (remote.as_saved, remote.note.as_deref()),
        (false, Some(format!("on port {}", doc.server.port).as_str())),
        "{rows:?}"
    );
    assert!(
        !rows.iter().any(|r| r.resource == "Video Board"),
        "{rows:?}"
    );
    fake.0.lock().unwrap().running.listener = Some(old.document.server.clone());
    h.reapply().await.unwrap();
    assert!(
        h.snapshot().status.running_now.iter().all(|r| r.as_saved),
        "{:?}",
        h.snapshot().status.running_now
    );
    h.close().await;
}
