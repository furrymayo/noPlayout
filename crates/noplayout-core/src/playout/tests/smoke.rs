//! An engine-level smoke of ~10 steps across two channels, driven through `PlayoutHandle` with
//! the repo fixture `fixtures/basketball-ograf-package/` resolved by the real library and a fake
//! page answering. The 30-step acceptance show document and script are package F's.

use super::rig::*;
use crate::hostbus::wire::Method;
use crate::library::Library;
use crate::playout::*;
use serde_json::json;
use std::sync::Arc;

#[tokio::test(flavor = "multi_thread")]
async fn basketball_package_runs_cue_take_step_action_out_clear_across_two_channels() {
    let dir = temp_dir("smoke");
    let library = Library::open(dir.join("library")).unwrap();
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/basketball-ograf-package");
    let mut hashes = std::collections::BTreeMap::new();
    for g in [
        "bball-scorebug",
        "bball-lower-third",
        "bball-matchup",
        "bball-ticker",
    ] {
        hashes.insert(
            g,
            library
                .import_folder(&fixtures.join(g))
                .unwrap()
                .content_hash,
        );
    }
    // The real library resolves the fixture graphics.
    let rig = {
        let time = crate::time::TimeSource::new();
        let bus = crate::hostbus::HostBus::start_with_library(
            &["1", "2"],
            time.clone(),
            None,
            None,
            Some(library.clone()),
        );
        let mut pages = std::collections::BTreeMap::new();
        for ch in ["1", "2"] {
            pages.insert(ch.to_owned(), Rig::program_page(&bus, ch).await);
        }
        let gate = Arc::new(FakeGate::for_bus(bus.clone()));
        let health = crate::health::HealthState::new();
        let handle = Playout::start(Config {
            time,
            data: dir.clone(),
            fs: Arc::new(crate::settings::fs::RealFs),
            bus: bus.clone(),
            gate: gate.clone(),
            graphics: Arc::new(LibraryGraphics::new(library)),
            health: health.clone(),
            options: PlayoutOptions::default(),
            fetcher: crate::playout::tests::rig::offline_fetcher(),
            lan_image_hosts: vec![],
        })
        .await;
        Rig {
            dir,
            bus,
            gate,
            health,
            handle,
            pages,
        }
    };
    // The show: scorebug (10) and lower third (11) on Main, matchup (20) and ticker (21) on Board.
    let scorebug = rig
        .add(
            "Scorebug",
            &hashes["bball-scorebug"],
            "1",
            1,
            json!({"homeScore": 0, "awayScore": 0, "period": "1ST"}),
        )
        .await;
    let l3 = rig
        .add(
            "L3 · #23 Player",
            &hashes["bball-lower-third"],
            "1",
            3,
            json!({"name": "Jordan Rivers", "line2": "#23 · G"}),
        )
        .await;
    let matchup = rig
        .add(
            "Matchup",
            &hashes["bball-matchup"],
            "2",
            1,
            json!({"homeTeam": "Central State", "awayTeam": "Riverton"}),
        )
        .await;
    let ticker = rig
        .add("Ticker", &hashes["bball-ticker"], "2", 5, json!({}))
        .await;
    let n = |id| rig.take_id(id);
    assert_eq!(
        (
            n(scorebug).await,
            n(l3).await,
            n(matchup).await,
            n(ticker).await
        ),
        (1, 2, 3, 4)
    );

    // 1. Cue the scorebug by Take ID, 2. TAKE.
    rig.handle.takeid_cue(1, None).await.unwrap();
    rig.handle.take(Selector::Selected).await.unwrap();
    rig.settle().await;
    assert_eq!(rig.on_layer("1", 1).await.unwrap().current_step, Some(0));
    // 3. +2 home from a Stream Deck button (D-032 b).
    rig.handle
        .takeid_action(1, "addPoints", Some(json!({"team": "home", "points": 2})))
        .await
        .unwrap();
    // 4. Start the clock.
    rig.handle
        .takeid_action(1, "startClock", None)
        .await
        .unwrap();
    // 5. TAKE & ADVANCE the matchup on the Board: cues the ticker next.
    let out = rig
        .handle
        .take_and_advance(Selector::TakeId { take_id: 3 })
        .await
        .unwrap();
    let doc = rig.handle.document().await.unwrap();
    let names: Vec<(u16, String)> = doc
        .items
        .iter()
        .map(|i| (i.take_id, i.name.clone()))
        .collect();
    let adv = out.advanced.as_ref().unwrap();
    let adv_name = doc
        .items
        .iter()
        .find(|i| i.id == *adv)
        .map(|i| i.name.clone());
    assert_eq!(
        out.advanced.unwrap(),
        ticker,
        "took {} advanced to {adv_name:?}; order {names:?}",
        out.take.take_id
    );
    rig.settle().await;
    assert_eq!(rig.on_layer("2", 1).await.unwrap().current_step, Some(0));
    assert_eq!(rig.cued("2").await.unwrap().layer, 5);
    // 6. NEXT STEP on the selected ticker? Not on air: falls back to the last taken (matchup).
    rig.handle.next_step(None).await.unwrap();
    rig.settle().await;
    assert_eq!(rig.on_layer("2", 1).await.unwrap().current_step, Some(1));
    assert_eq!(
        rig.handle.next_step(None).await.unwrap_err().message,
        "This is the last step."
    );
    // 7. Lower third on Main by Take ID key style: cue + take, live edit while on air.
    rig.handle.takeid_take(2).await.unwrap();
    rig.handle
        .edit_data(l3, "name", Some(json!("J. Rivers")))
        .await
        .unwrap();
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 3).await;
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(3).unwrap().data["name"],
        "J. Rivers"
    );
    // 8. OUT the lower third (animated), 9. TAKE the ticker (cued since step 5), 10. CLEAR ALL.
    rig.handle.takeid_out(2).await.unwrap();
    // The ticker was cued by the advance (Board's slot); taking it by number uses that preload.
    let take = rig
        .handle
        .take(Selector::TakeId { take_id: 4 })
        .await
        .unwrap();
    assert!(take.from_preload);
    rig.settle().await;
    assert!(rig.wait_gone("1", 3).await);
    assert!(rig.on_layer("2", 5).await.is_some());
    let snap = rig.handle.snapshot().await.unwrap();
    let strip: Vec<(String, u32, String)> = snap
        .channels
        .iter()
        .flat_map(|(ch, c)| {
            c.on_air
                .iter()
                .map(move |e| (ch.clone(), e.layer, e.label.clone()))
        })
        .collect();
    assert_eq!(
        strip,
        vec![
            ("1".into(), 1, "1 Scorebug".into()),
            ("2".into(), 1, "3 Matchup".into()),
            ("2".into(), 5, "4 Ticker".into()),
        ]
    );
    assert_eq!(
        snap.channels["1"].on_air[0].graphic_name,
        "Basketball – Scorebug"
    );
    assert_eq!(rig.page("1").instance_on(1).unwrap().data["homeScore"], 2);
    assert!(
        rig.handle
            .graphic_in_use(&hashes["bball-scorebug"])
            .await
            .unwrap()
    );
    rig.handle.clear_all().await.unwrap();
    rig.settle().await;
    assert!(
        snap.channels
            .values()
            .all(|c| c.renderer == RendererState::Active)
    );
    assert!(rig.layers("1").await.iter().all(|i| i.cued));
    assert!(rig.layers("2").await.iter().all(|i| i.cued));
    assert!(rig.page("1").methods().contains(&Method::CustomAction));
    let health = rig.health.snapshot().playout.unwrap();
    assert!(health.instances.is_empty() && health.unknown_take_ids.is_empty());
    let saved = rig.handle.list_shows().await.unwrap();
    assert_eq!(saved.len(), 1);
}
