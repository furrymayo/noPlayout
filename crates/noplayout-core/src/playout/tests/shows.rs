//! Decision 2–4: show files and autosave (real files, `FaultFs` for faults), the refused show
//! file at start, the on-air refusal of a switch, and the per-show journal swap.

use super::rig::*;
use crate::hostbus::onair;
use crate::playout::*;
use crate::settings::fs::Op;
use crate::show::Edit;
use serde_json::json;
use std::sync::Arc;

fn show_file(rig: &Rig, id: uuid::Uuid) -> std::path::PathBuf {
    rig.dir.join("shows").join(format!("{id}{SHOW_SUFFIX}"))
}

#[tokio::test(start_paused = true)]
async fn autosave_writes_one_second_after_the_last_edit_and_once_for_a_burst() {
    let fs = Rig::fault_fs();
    let dir = temp_dir("autosave");
    let rig = Rig::start(RigOptions {
        fs: Arc::new(fs.clone()),
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    let id = rig.handle.snapshot().await.unwrap().show.id;
    let renames = |fs: &crate::settings::fs::FaultFs| {
        fs.trace()
            .iter()
            .filter(|(op, p)| *op == Op::Rename && p.ends_with(format!("{id}{SHOW_SUFFIX}")))
            .count()
    };
    rig.settle().await;
    let baseline = renames(&fs);
    rig.add("A", &hash('a'), "1", 1, json!({})).await;
    tokio::time::sleep(AUTOSAVE_DEBOUNCE / 2).await;
    rig.add("B", &hash('a'), "1", 2, json!({})).await;
    rig.settle().await;
    assert_eq!(renames(&fs), baseline, "nothing inside the debounce");
    assert_eq!(
        rig.handle.snapshot().await.unwrap().autosave.state,
        AutosaveState::Saving
    );
    tokio::time::sleep(AUTOSAVE_DEBOUNCE * 2).await;
    rig.settle().await;
    assert_eq!(renames(&fs), baseline + 1, "one write for the burst");
    let bytes = fs.files()[&rig.dir.join("shows").join(format!("{id}{SHOW_SUFFIX}"))].clone();
    let saved = crate::show::Show::from_json(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert_eq!(saved.items.len(), 2);
    assert_eq!(
        saved.on_air.as_ref().unwrap()["journal"],
        format!("{id}{JOURNAL_SUFFIX}")
    );
    assert_eq!(
        rig.handle.snapshot().await.unwrap().autosave.state,
        AutosaveState::Saved
    );
}

#[tokio::test(start_paused = true)]
async fn a_failing_save_keeps_the_edit_reports_failing_and_retries_every_five_seconds() {
    let fs = Rig::fault_fs();
    let dir = temp_dir("autosave-fail");
    let rig = Rig::start(RigOptions {
        fs: Arc::new(fs.clone()),
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    let id = rig.handle.snapshot().await.unwrap().show.id;
    // Startup deliberately returns before its first SaveDone. Do not let that write
    // consume the one-shot fault intended for the edit below.
    for _ in 0..200 {
        if rig.handle.snapshot().await.unwrap().autosave.state == AutosaveState::Saved {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(
        rig.handle.snapshot().await.unwrap().autosave.state,
        AutosaveState::Saved,
        "startup SaveDone before arming the fault"
    );
    let mut events = rig.handle.subscribe();
    let mut completion = rig.handle.subscribe();
    // The next write of the show file fails (temp create + write happen before rename).
    fs.fail_after(Op::Rename, &format!("{id}{SHOW_SUFFIX}"), 0);
    rig.add("A", &hash('a'), "1", 1, json!({})).await;
    // settle() is a bus/page barrier, not a SaveDone barrier. Stop at the actual
    // failure event, within the original 2 s debounce observation window and before
    // the actor can auto-advance through its 5 s retry delay.
    tokio::time::timeout(AUTOSAVE_DEBOUNCE * 2, async {
        while let Some(delivery) = completion.next().await {
            if let Delivery::Event(e) = delivery
                && e.kind == EventKind::Autosave
                && e.payload["state"] == "failing"
            {
                return;
            }
        }
        panic!("autosave subscription ended before failure");
    })
    .await
    .expect("failed SaveDone within the debounce observation window");
    rig.settle().await;
    let snap = rig.handle.snapshot().await.unwrap();
    assert_eq!(snap.autosave.state, AutosaveState::Failing);
    assert_eq!(
        snap.autosave.reason.as_deref(),
        Some("The show couldn't be saved. noPlayout keeps trying.")
    );
    let health = rig.health.snapshot().playout.unwrap();
    assert_eq!(health.autosave.state, "failing");
    assert!(
        !health
            .autosave
            .reason
            .as_deref()
            .unwrap()
            .contains("injected"),
        "no I/O text"
    );
    assert_eq!(
        rig.handle.document().await.unwrap().items.len(),
        1,
        "the edit is kept"
    );
    let mut saw_failing = false;
    while let Ok(Some(Delivery::Event(e))) =
        tokio::time::timeout(std::time::Duration::from_millis(50), events.next()).await
    {
        if e.kind == EventKind::Autosave && e.payload["state"] == "failing" {
            saw_failing = true;
        }
    }
    assert!(saw_failing);
    // Before the retry: still failing; after it: saved, with the edit in the file.
    tokio::time::sleep(AUTOSAVE_RETRY / 2).await;
    rig.settle().await;
    assert_eq!(
        rig.handle.snapshot().await.unwrap().autosave.state,
        AutosaveState::Failing
    );
    tokio::time::sleep(AUTOSAVE_RETRY).await;
    // The write's outcome lands as `SaveDone`; then the status is `saved` again.
    let mut state = AutosaveState::Saving;
    for _ in 0..200 {
        state = rig.handle.snapshot().await.unwrap().autosave.state;
        if state == AutosaveState::Saved {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(state, AutosaveState::Saved);
    let bytes = fs.files()[&rig.dir.join("shows").join(format!("{id}{SHOW_SUFFIX}"))].clone();
    assert!(
        std::str::from_utf8(&bytes)
            .unwrap()
            .contains("\"name\": \"A\"")
    );
    assert!(
        fs.files()
            .keys()
            .all(|p| !p.to_string_lossy().contains(".tmp-"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_flushes_the_show_and_the_next_start_opens_it_with_no_offer() {
    let dir = temp_dir("flush");
    let rig = Rig::start(RigOptions {
        dir: Some(dir.clone()),
        ..RigOptions::default()
    })
    .await;
    let id = rig.handle.snapshot().await.unwrap().show.id;
    rig.handle.rename_show("Home vs Away").await.unwrap();
    rig.add("A", &hash('a'), "1", 1, json!({})).await;
    rig.handle.shutdown().await;
    let saved =
        crate::show::Show::from_json(&std::fs::read_to_string(show_file(&rig, id)).unwrap())
            .unwrap();
    assert_eq!(
        (saved.name.as_str(), saved.items.len()),
        ("Home vs Away", 1)
    );
    std::mem::forget(rig);
    let rig = Rig::start(RigOptions {
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    let snap = rig.handle.snapshot().await.unwrap();
    assert_eq!(
        (snap.show.id, snap.show.name.as_str()),
        (id, "Home vs Away")
    );
    assert!(snap.restore_offer.is_none(), "nothing was on air");
    let list = rig.handle.list_shows().await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].id, list[0].name.as_str()), (id, "Home vs Away"));
    assert!(list[0].modified_utc_ms.is_some(), "GAP-E7: modifiedUtcMs");
}

/// Wall-clock limit: opening the oversized (`MAX_ITEMS` + 1) show must be refused within the
/// handle's 10 s `HANDLE_TIMEOUT` in a debug build. Load limit of the debug lib suite
/// (t_5bb39226, out of scope per Caleb 2026-12-14): validated clean up to 1-min load ~120 on
/// the 16-CPU Studio; known to fail intermittently at ≥140 (~10× oversubscribed) with `Failed`
/// "noPlayout didn't answer" instead of `Invalid`.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_last_show_opens_untitled_reports_it_and_leaves_the_file_alone() {
    let dir = temp_dir("refused");
    std::fs::create_dir_all(dir.join("shows")).unwrap();
    let bad = uuid::Uuid::now_v7();
    let path = dir.join("shows").join(format!("{bad}{SHOW_SUFFIX}"));
    std::fs::write(&path, b"{\"schemaVersion\": 1, \"id\": \"nope\"").unwrap();
    std::fs::write(
        dir.join(APP_STATE_FILE),
        serde_json::to_vec(&AppState {
            schema_version: 1,
            last_show_id: Some(bad),
        })
        .unwrap(),
    )
    .unwrap();
    let rig = Rig::start(RigOptions {
        dir: Some(dir.clone()),
        ..RigOptions::default()
    })
    .await;
    let snap = rig.handle.snapshot().await.unwrap();
    assert_eq!(snap.show.name, "Untitled show");
    assert_ne!(snap.show.id, bad);
    let health = rig.health.snapshot().playout.unwrap();
    let refused = health.refused_show_file.unwrap();
    assert_eq!(refused.file, format!("{bad}{SHOW_SUFFIX}"));
    assert_eq!(
        refused.reason,
        "This show file isn't a valid noPlayout show."
    );
    assert!(!refused.file.contains('/'), "a file name, never a path");
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"{\"schemaVersion\": 1, \"id\": \"nope\"",
        "untouched"
    );
    let state: AppState =
        serde_json::from_slice(&std::fs::read(dir.join(APP_STATE_FILE)).unwrap()).unwrap();
    assert_eq!(state.last_show_id, Some(snap.show.id));
    // An over-cap file is refused at open with the plain cap message.
    let mut big = crate::show::Show::new("Big");
    big.items = (1..=crate::show::limits::MAX_ITEMS as u16 + 1)
        .map(|n| {
            let mut i = Rig::draft("x", &hash('a'), "1", 1, json!({}));
            i.name = format!("I{n}");
            std::sync::Arc::new(crate::show::RundownItem {
                id: uuid::Uuid::now_v7(),
                take_id: n,
                name: i.name,
                group_id: None,
                graphic: i.graphic,
                data: i.data,
                target: i.target,
                live_update: true,
                mappings: vec![],
                pinned_actions: vec![],
                links: Default::default(),
                hidden_actions: vec![],
            })
        })
        .collect();
    std::fs::write(show_file(&rig, big.id), serde_json::to_vec(&big).unwrap()).unwrap();
    let e = rig.handle.open_show(big.id).await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::Invalid, crate::show::limits::TOO_MANY_ITEMS)
    );
    let e = rig
        .handle
        .open_show(uuid::Uuid::now_v7())
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::NotFound, "That show isn't in the shows folder.")
    );
    // The setting off: a new show every start.
    rig.handle.shutdown().await;
    std::mem::forget(rig);
    let rig = Rig::start(RigOptions {
        dir: Some(dir),
        options: PlayoutOptions {
            open_last_show: false,
            after_take_select_next: false,
        },
        ..RigOptions::default()
    })
    .await;
    let snap2 = rig.handle.snapshot().await.unwrap();
    assert_eq!(snap2.show.name, "Untitled show");
    assert_ne!(snap2.show.id, snap.show.id);
}

/// PR #12 Windows CI: `list_shows()` right after `save_as("C")` returned `["A","B"]`. `install`
/// with `write_now` only spawned the write (`save_now`) and answered at once, so the listing
/// could run before the rename landed: an operator could "Save as" and not see the show in the
/// Open list. The file's fsync is held at the gate, so an answer before the file is on disk
/// fails here on every platform, every run.
#[tokio::test(flavor = "multi_thread")]
async fn save_as_and_new_show_answer_only_once_the_show_file_is_on_disk() {
    let dir = temp_dir("saveas-landed");
    let (fs, key) = GatedFs::new(Arc::new(crate::settings::fs::RealFs), SHOW_SUFFIX);
    // A failed assertion must not leave the write at the gate: the runtime's drop would wait
    // for that blocking thread forever and the suite would hang instead of failing.
    struct ReleaseOnDrop(GateKey);
    impl Drop for ReleaseOnDrop {
        fn drop(&mut self) {
            self.0.release();
        }
    }
    let _release = ReleaseOnDrop(key.clone());
    key.release();
    let rig = Rig::start(RigOptions {
        fs: Arc::new(fs),
        dir: Some(dir.clone()),
        ..RigOptions::default()
    })
    .await;
    rig.handle.rename_show("A").await.unwrap();
    rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    // The open show's own autosave has landed: nothing else writes a show file from here on.
    for _ in 0..600 {
        let a = rig.handle.snapshot().await.unwrap().autosave;
        if a.state == AutosaveState::Saved {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let shows = dir.join("shows");
    let temp_file_present = |shows: &std::path::Path| {
        std::fs::read_dir(shows).is_ok_and(|rd| {
            rd.flatten()
                .any(|e| e.file_name().to_string_lossy().contains(".tmp-"))
        })
    };
    for (what, new_show) in [("save as", false), ("new show", true)] {
        key.close();
        let handle = rig.handle.clone();
        let name = if new_show { "D" } else { "C" };
        let task = tokio::spawn(async move {
            if new_show {
                handle.new_show(name).await
            } else {
                handle.save_as(name).await
            }
        });
        // The write reached the gate: its temp file exists, its fsync is held.
        for _ in 0..600 {
            if temp_file_present(&shows) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(temp_file_present(&shows), "{what}: the write never started");
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert!(
            !task.is_finished(),
            "{what} answered before the show file was on disk"
        );
        key.release();
        let info = task.await.unwrap().unwrap();
        assert_eq!(info.name, name);
        assert!(show_file(&rig, info.id).is_file(), "{what}: file on disk");
        let names: Vec<String> = rig
            .handle
            .list_shows()
            .await
            .unwrap()
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert!(
            names.contains(&name.to_owned()),
            "{what}: {name} missing from {names:?}"
        );
    }
    rig.handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_shows_is_refused_on_air_and_moves_the_journal_to_the_new_show() {
    let rig = Rig::start(RigOptions::default()).await;
    let a_id = rig.handle.snapshot().await.unwrap().show.id;
    rig.handle.rename_show("A").await.unwrap();
    let s = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle
        .take(Selector::Item { item_id: s })
        .await
        .unwrap();
    rig.handle.cue(s).await.unwrap();
    rig.settle().await;
    for e in [
        rig.handle.new_show("B").await.unwrap_err(),
        rig.handle.save_as("Copy").await.unwrap_err(),
        rig.handle
            .open_show(uuid::Uuid::now_v7())
            .await
            .unwrap_err(),
    ] {
        assert_eq!(
            (e.kind, e.message.as_str()),
            (
                ErrorKind::Conflict,
                "Clear the graphics on air before opening another show."
            )
        );
    }
    assert_eq!(rig.handle.snapshot().await.unwrap().show.id, a_id);
    // The test pattern does not count as "on air" for the switch.
    rig.handle.clear_all().await.unwrap();
    rig.test_pattern_on("1").await;
    rig.settle().await;
    let b = rig.handle.new_show("B").await.unwrap();
    assert_eq!(b.name, "B");
    rig.settle().await;
    assert!(
        rig.cued("1").await.is_none(),
        "the old show's preload is dropped"
    );
    let journal_a = onair::read(
        &rig.dir
            .join("shows")
            .join(format!("{a_id}{JOURNAL_SUFFIX}")),
    )
    .unwrap();
    assert!(
        journal_a.iter().all(|i| i.layer == 999),
        "A's journal: only the pattern is live"
    );
    let s2 = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle
        .take(Selector::Item { item_id: s2 })
        .await
        .unwrap();
    rig.settle().await;
    let journal_b = onair::read(
        &rig.dir
            .join("shows")
            .join(format!("{}{JOURNAL_SUFFIX}", b.id)),
    )
    .unwrap();
    assert_eq!(journal_b.len(), 1);
    assert_eq!(journal_b[0].origin.as_ref().unwrap().name, "Scorebug");
    let journal_a_after = onair::read(
        &rig.dir
            .join("shows")
            .join(format!("{a_id}{JOURNAL_SUFFIX}")),
    )
    .unwrap();
    assert_eq!(
        journal_a_after.len(),
        journal_a.len(),
        "A's journal did not grow"
    );
    // Save as copies the show under a new id; the list has all three, by name.
    rig.handle.clear_all().await.unwrap();
    rig.settle().await;
    let c = rig.handle.save_as("C").await.unwrap();
    assert_ne!(c.id, b.id);
    let doc = rig.handle.document().await.unwrap();
    assert_eq!(doc.items.len(), 1);
    assert_eq!(
        doc.on_air.as_ref().unwrap()["journal"],
        format!("{}{JOURNAL_SUFFIX}", c.id)
    );
    let names: Vec<String> = rig
        .handle
        .list_shows()
        .await
        .unwrap()
        .into_iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(names, vec!["A", "B", "C"]);
    rig.handle.open_show(b.id).await.unwrap();
    assert_eq!(rig.handle.snapshot().await.unwrap().show.name, "B");
    let e = rig.handle.new_show("   ").await.unwrap_err();
    assert_eq!(
        (e.kind, e.message.as_str()),
        (ErrorKind::Invalid, "Enter a show name.")
    );
    let e = rig
        .handle
        .edit(Edit::RenameShow { name: "B2".into() })
        .await
        .unwrap();
    assert_eq!(e.kind, crate::show::ChangeKind::Edit);
}

/// M4-E: `save_now` writes the show at once (no 1 s debounce) and reports `saving` until the
/// write lands, then `saved`.
#[tokio::test(flavor = "multi_thread")]
async fn save_now_writes_without_waiting_for_the_debounce() {
    let rig = Rig::start(RigOptions::default()).await;
    let info = rig.handle.new_show("Now").await.unwrap();
    rig.handle.rename_show("Now renamed").await.unwrap();
    let path = rig
        .dir
        .join("shows")
        .join(format!("{}{SHOW_SUFFIX}", info.id));
    let status = rig.handle.save_now().await.unwrap();
    assert_eq!(status.state, AutosaveState::Saving);
    for _ in 0..200 {
        if std::fs::read_to_string(&path).is_ok_and(|s| s.contains("Now renamed")) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("Now renamed")
    );
    // The write's outcome lands as `SaveDone`; then the status is `saved` again.
    let mut state = AutosaveState::Saving;
    for _ in 0..200 {
        state = rig.handle.snapshot().await.unwrap().autosave.state;
        if state == AutosaveState::Saved {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(state, AutosaveState::Saved);
}
