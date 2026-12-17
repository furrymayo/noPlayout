//! ADR 0146 §4 / ADR 0159: an editor Save publishes a new library version of a graphic the
//! open show uses. Rundown items re-pin outside history, the on-air instance keeps its pinned
//! version, a stale hidden preload is refreshed and the next TAKE plays the new version.

use super::rig::*;
use crate::playout::*;
use crate::show::ChangeKind;
use serde_json::json;
use std::sync::Arc;

fn two_versions() -> Arc<MapGraphics> {
    let graphics = MapGraphics::default();
    graphics.add(&hash('a'), scorebug_manifest());
    // The editor's newer publication of the same graphic: another immutable version.
    graphics.add(&hash('d'), scorebug_manifest());
    Arc::new(graphics)
}

#[tokio::test(flavor = "multi_thread")]
async fn save_while_on_air_and_cued_keeps_program_and_the_next_take_plays_the_new_version() {
    let rig = Rig::start(RigOptions {
        graphics: Some(two_versions()),
        ..Default::default()
    })
    .await;
    let a = rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    let graphic_id = rig
        .handle
        .document()
        .await
        .unwrap()
        .items
        .iter()
        .find(|i| i.id == a)
        .unwrap()
        .graphic
        .id;
    // Old version on air, then cued again: a hidden preload of the old version.
    rig.handle
        .take(Selector::Item { item_id: a })
        .await
        .unwrap();
    rig.settle().await;
    rig.handle.cue(a).await.unwrap();
    rig.settle().await;
    let on_before = rig.on_layer("1", 1).await.unwrap();
    assert!(on_before.graphic_url.contains(&hash('a')));
    assert!(
        rig.cued("1")
            .await
            .unwrap()
            .graphic_url
            .contains(&hash('a'))
    );

    // Save: the editor announces the new version.
    let repinned = rig
        .handle
        .graphic_published(graphic_id, hash('d'))
        .await
        .unwrap();
    assert_eq!(repinned, vec![a]);
    rig.settle().await;

    // The on-air instance is untouched: same instance, same pinned version.
    let on_after = rig.on_layer("1", 1).await.unwrap();
    assert_eq!(on_after.instance_id, on_before.instance_id);
    assert_eq!(on_after.generation, on_before.generation);
    assert!(on_after.graphic_url.contains(&hash('a')));
    // The stale preload was replaced by the new version.
    assert!(
        rig.cued("1")
            .await
            .unwrap()
            .graphic_url
            .contains(&hash('d'))
    );
    // The rundown item points at the new version; the change is outside history.
    let doc = rig.handle.document().await.unwrap();
    let item = doc.items.iter().find(|i| i.id == a).unwrap();
    assert_eq!(item.graphic.version_hash, hash('d'));
    assert_eq!(
        item.graphic.id, graphic_id,
        "the stable graphic id is unchanged"
    );
    assert!(
        rig.handle.undo().await.is_err(),
        "a re-pin is not an undoable edit"
    );

    // The next TAKE plays the new version from the refreshed preload.
    let take = rig
        .handle
        .take(Selector::Item { item_id: a })
        .await
        .unwrap();
    assert!(take.from_preload);
    rig.settle().await;
    let on = rig.on_layer("1", 1).await.unwrap();
    assert!(on.graphic_url.contains(&hash('d')));
    assert_ne!(on.instance_id, on_before.instance_id);

    // Announcing the same version again changes nothing.
    assert!(
        rig.handle
            .graphic_published(graphic_id, hash('d'))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_take_without_a_preload_resolves_the_publication_and_a_missing_version_is_kept() {
    let rig = Rig::start(RigOptions {
        graphics: Some(two_versions()),
        ..Default::default()
    })
    .await;
    let a = rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    let b = rig.add("Other", &hash('a'), "2", 1, json!({})).await;
    let doc = rig.handle.document().await.unwrap();
    let graphic_of = |id| doc.items.iter().find(|i| i.id == id).unwrap().graphic.id;
    // A version the library does not have: the item keeps its version, nothing breaks.
    assert!(
        rig.handle
            .graphic_published(graphic_of(b), hash('z'))
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        rig.handle
            .document()
            .await
            .unwrap()
            .items
            .iter()
            .find(|i| i.id == b)
            .unwrap()
            .graphic
            .version_hash,
        hash('a')
    );
    // Nothing cued: the publication re-pins the item, and TAKE loads the new version.
    let repinned = rig
        .handle
        .graphic_published(graphic_of(a), hash('d'))
        .await
        .unwrap();
    assert_eq!(repinned, vec![a]);
    let take = rig
        .handle
        .take(Selector::Item { item_id: a })
        .await
        .unwrap();
    assert!(!take.from_preload);
    rig.settle().await;
    assert!(
        rig.on_layer("1", 1)
            .await
            .unwrap()
            .graphic_url
            .contains(&hash('d'))
    );
}

/// franky's review of 84ec90c: the publication map is process memory. A show saved before the
/// Save and opened only after an engine restart must still re-pin, so "newest publication"
/// is derived from the persisted library (what Save writes), the map being only a cache.
#[tokio::test(flavor = "multi_thread")]
async fn a_show_opened_after_a_restart_repins_to_a_publication_made_before_it() {
    let dir = temp_dir("publication-restart");
    let graphics = two_versions();
    // Before: a show pinned to the old version, written, and closed with the engine.
    let (show_id, item, graphic_id) = {
        let rig = Rig::start(RigOptions {
            dir: Some(dir.clone()),
            graphics: Some(graphics.clone()),
            ..Default::default()
        })
        .await;
        let a = rig
            .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
            .await;
        let doc = rig.handle.document().await.unwrap();
        let graphic_id = doc.items.iter().find(|i| i.id == a).unwrap().graphic.id;
        rig.handle.save_now().await.unwrap();
        let id = rig.handle.snapshot().await.unwrap().show.id;
        rig.handle.shutdown().await;
        std::mem::forget(rig);
        (id, a, graphic_id)
    };
    // The Save happens while no engine runs the show: only the store knows about it.
    graphics.publish(graphic_id, &hash('d'));
    // After the restart nothing was announced to this process; opening the show re-pins.
    let rig = Rig::start(RigOptions {
        dir: Some(dir),
        graphics: Some(graphics),
        options: PlayoutOptions {
            open_last_show: false,
            ..Default::default()
        },
        ..Default::default()
    })
    .await;
    rig.handle.open_show(show_id).await.unwrap();
    let doc = rig.handle.document().await.unwrap();
    let pinned = &doc.items.iter().find(|i| i.id == item).unwrap().graphic;
    assert_eq!(pinned.id, graphic_id);
    assert_eq!(pinned.version_hash, hash('d'), "re-pinned from the store");
    // And the next TAKE plays the publication.
    rig.handle
        .take(Selector::Item { item_id: item })
        .await
        .unwrap();
    rig.settle().await;
    assert!(
        rig.on_layer("1", 1)
            .await
            .unwrap()
            .graphic_url
            .contains(&hash('d'))
    );
}

#[test]
fn store_graphic_version_is_a_non_journalled_change() {
    let mut show = crate::show::Rundown::new(crate::show::Show::new("t")).unwrap();
    let id = show
        .apply(crate::show::Edit::Add {
            items: vec![Rig::draft("Scorebug", &hash('a'), "1", 1, json!({}))],
            position: crate::show::Position::end(None),
            rule: crate::show::AssignmentRule::HighestPlusOne,
        })
        .unwrap()
        .inserted_items[0];
    // The Add is undoable; take it off the journal so only the re-pin could remain.
    assert!(show.undo().is_some());
    assert!(show.redo().is_some());
    let change = show.store_graphic_version(id, &hash('d'));
    assert_eq!(change.kind, ChangeKind::VersionResolved);
    assert_eq!(change.affected_items, vec![id]);
    assert_eq!(
        show.store_graphic_version(id, &hash('d')).kind,
        ChangeKind::Noop
    );
    assert_eq!(
        show.store_graphic_version(uuid::Uuid::now_v7(), &hash('d'))
            .kind,
        ChangeKind::Noop
    );
    // Undo reverts the Add (the only journal entry), never a stale version: the item is gone.
    let undone = show.undo().unwrap();
    assert_eq!(undone.kind, ChangeKind::Undo);
    assert!(show.document().items.is_empty());
    assert!(show.undo().is_none(), "the re-pin left no history entry");
}
