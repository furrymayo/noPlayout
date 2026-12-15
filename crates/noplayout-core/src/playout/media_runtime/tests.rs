use super::*;
use crate::media::sniff::fixtures::png;
use crate::media::testing::MapLookup;
use crate::playout::tests::rig::{FakeGate, MapGraphics, hash};
use crate::settings::fs::FaultFs;
use std::sync::atomic::Ordering;
#[path = "tests/passes.rs"]
mod passes;

fn actor_with_items(count: usize) -> Actor {
    let time = crate::time::TimeSource::new();
    let bus = HostBus::start_with_library(&["1"], time.clone(), None, None, None);
    let graphics = Arc::new(MapGraphics::default());
    graphics.add(
        &hash('m'),
        json!({"id":"logo", "schema":{"properties":{
            "logo":{"type":"string","gddType":"file-path/image-path"}, "text":{"type":"string"}
        }}}),
    );
    let (tx, _) = mpsc::channel(32);
    let (events, _) = broadcast::channel(32);
    let mut actor = Actor::new(
        Config {
            time,
            data: std::path::PathBuf::from("test-data"),
            fs: Arc::new(FaultFs::default()),
            gate: Arc::new(FakeGate::for_bus(bus.clone())),
            bus,
            graphics,
            health: crate::health::HealthState::new(),
            options: PlayoutOptions::default(),
            fetcher: Arc::new(Fetcher::for_test(Arc::new(MapLookup::default()), None)),
            lan_image_hosts: vec![],
        },
        tx,
        events,
    );
    let mut show = Show::from_json(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/test-shows/basketball.show.json"
    )))
    .unwrap();
    let mut item = Arc::unwrap_or_clone(show.items.remove(0));
    item.graphic.version_hash = hash('m');
    item.links.clear();
    show.items = (0..count)
        .map(|i| {
            let mut item = item.clone();
            item.id = Uuid::now_v7();
            item.take_id = (i + 1) as u16;
            item.data = json!({"logo":format!("https://img.test/{}.png", i % 50), "text":"a"})
                .as_object()
                .unwrap()
                .clone();
            Arc::new(item)
        })
        .collect();
    actor.show = Rundown::new(show).unwrap();
    actor.warm_graphics();
    actor.media_rebuild_links();
    actor
}

#[tokio::test]
async fn literal_lan_approval_schedules_its_link() {
    let mut actor = actor_with_items(1);
    let url = "http://10.0.0.5/logo.png";
    let id = actor.show.document().items[0].id;
    actor
        .show
        .apply(Edit::SetData {
            item_id: id,
            data: json!({"logo":url}).as_object().unwrap().clone(),
        })
        .unwrap();
    assert_eq!(
        actor.media.attempt(url).unwrap().category,
        ErrorCategory::LanNotApproved
    );
    assert!(actor.media.failed.is_empty());
    actor.set_lan_hosts(vec!["10.0.0.5:80".into()]);
    let scheduled =
        actor.media.in_flight.contains_key(url) || actor.media.queue.iter().any(|(u, _)| u == url);
    actor.media.reset(); // current-thread test: abort before any synthetic literal is contacted
    assert!(
        scheduled,
        "approving a previously literal-refused link must schedule it"
    );
}

#[tokio::test]
async fn health_publish_does_not_scan_image_links() {
    let actor = actor_with_items(20);
    let before = actor.media.scans.load(Ordering::Relaxed);
    actor.publish_health();
    assert_eq!(
        actor.media.scans.load(Ordering::Relaxed),
        before,
        "health publication must use cached media counts"
    );
}

#[tokio::test]
async fn reset_clears_verified_hashes() {
    let mut actor = actor_with_items(1);
    actor.media.verified.insert("a".repeat(64));
    actor.media.reset();
    assert!(
        actor.media.verified.is_empty(),
        "verified hashes are scoped to the open show"
    );
}

#[tokio::test]
async fn pin_limit_is_not_retried_after_unrelated_edit() {
    let mut actor = actor_with_items(1);
    let mut pins = BTreeMap::new();
    let pin = MediaPin {
        sha256: crate::media::sha256_hex(&png(8, 8)),
        media_type: crate::media::MediaType::Png,
        bytes: png(8, 8).len() as u64,
        width: 8,
        height: 8,
        fetched_at: 1,
        etag: None,
        last_modified: None,
        previous: None,
    };
    for i in 0..crate::show::limits::MAX_MEDIA_PINS {
        pins.insert(format!("https://other.test/{i}.png"), pin.clone());
    }
    actor.show.store_media_pins(pins).unwrap();
    let url = "https://img.test/0.png";
    actor.media_enqueue(url.into(), FetchKind::Pin);
    complete_fetch(
        &mut actor,
        url.into(),
        FetchKind::Pin,
        FetchResult::Stored {
            sha256: pin.sha256,
            media_type: pin.media_type,
            bytes: pin.bytes,
            width: 8,
            height: 8,
            etag: None,
            last_modified: None,
        },
    );
    let id = actor.show.document().items[0].id;
    let change = actor
        .show
        .apply(Edit::SetData {
            item_id: id,
            data: json!({"logo":url,"text":"b"}).as_object().unwrap().clone(),
        })
        .unwrap();
    actor.media_after_change(&change);
    assert!(
        actor.media.pending.is_empty(),
        "over-cap address must wait for open or explicit refresh"
    );
    assert_eq!(
        serde_json::to_value(actor.media_list()).unwrap()["media"][0]["pinLimit"],
        true
    );
    actor.media_refresh(Some(url.into())).unwrap();
    assert_eq!(
        serde_json::to_value(actor.media_list()).unwrap()["media"][0]["pinLimit"],
        false,
        "explicit refresh retries the cap refusal"
    );
    actor.media.reset();
}

#[tokio::test]
async fn enqueue_invalidation_is_once_per_admission_after_cached_counts_update() {
    let mut actor = actor_with_items(6);
    let mut events = actor.events.subscribe();
    actor.media.total = 0;
    actor.media.not_saved = 0;
    for i in 0..6 {
        actor.media_enqueue(format!("https://img.test/{i}.png"), FetchKind::Pin);
    }
    assert_eq!(
        (
            actor.media.total,
            actor.media.not_saved,
            actor.media.blanked
        ),
        (6, 6, 0),
        "enqueue invalidation must expose current cached counts"
    );
    let mut urls = vec![];
    while let Ok(event) = events.try_recv() {
        if event.kind == EventKind::Media {
            let url = event.payload["url"].as_str().unwrap().to_owned();
            assert_eq!(event.payload, json!({"url":url}));
            urls.push(url);
        }
    }
    urls.sort();
    assert_eq!(
        urls,
        (0..6)
            .map(|i| format!("https://img.test/{i}.png"))
            .collect::<Vec<_>>(),
        "one invalidation per new queued URL, even when slots are full"
    );
    for i in 0..6 {
        actor.media_enqueue(format!("https://img.test/{i}.png"), FetchKind::Pin);
    }
    actor.media_start_fetches();
    actor.media_tick();
    assert!(
        events.try_recv().is_err(),
        "duplicate admissions and queue-drain/debounce ticks must not re-emit invalidations"
    );
    actor.media.reset();
}

#[tokio::test]
async fn clock_only_variable_change_does_no_media_work() {
    let mut actor = actor_with_items(1);
    let clock = actor.variables.create(serde_json::from_value(json!({"name":"Clock", "type":"clock", "direction":"down", "resetValuesMs":[30000], "tenthsUnderMinute":true})).unwrap(), Uuid::now_v7(), 0, 0).unwrap().id;
    let mut show = actor.show.document().clone();
    show.variables = actor.variables.to_persisted();
    Arc::make_mut(&mut show.items[0]).links.insert(
        "text".into(),
        crate::show::ItemLink {
            variable_id: clock,
            format: noplayout_datasource::LinkFormat::MssTenths,
        },
    );
    actor.show = Rundown::new(show).unwrap();
    let mut events = actor.events.subscribe();
    let before = actor.media.scans.load(Ordering::Relaxed);
    actor.linked_variable_changes(&[clock]);
    assert_eq!(
        actor.media.scans.load(Ordering::Relaxed),
        before,
        "clock-only variable changes must not scan media"
    );
    assert!(
        actor.media.pending.is_empty()
            && actor.media.queue.is_empty()
            && actor.media.in_flight.is_empty()
    );
    while let Ok(event) = events.try_recv() {
        assert_ne!(
            event.kind,
            EventKind::Media,
            "clock-only changes must not invalidate media"
        );
    }
}

#[tokio::test]
#[ignore = "local micro-benchmark; run explicitly with --nocapture"]
async fn media_health_publish_cost_5000_items() {
    let actor = actor_with_items(5000);
    // Replay the old full-show resolution/count scan before publication. This is a
    // lower bound for the old path: it omits building the old MediaEntry status vector.
    // Keep that qualification in the output rather than claim an archived-head result.
    let baseline = std::time::Instant::now();
    for _ in 0..1000 {
        let mut links: BTreeMap<String, Vec<Uuid>> = BTreeMap::new();
        for item in actor.show.document().items.clone() {
            let graphic = &actor.graphics_cache[&item.graphic.version_hash];
            let effective = effective_data(
                &item,
                &actor.variables,
                actor.time.now().utc_us,
                &graphic.fields,
                &NoMedia,
            );
            for url in effective.image_urls.into_values() {
                links.entry(url).or_default().push(item.id);
            }
        }
        for ids in links.values_mut() {
            ids.dedup();
        }
        let not_saved = links
            .keys()
            .filter(|url| {
                actor
                    .media
                    .saved_copy(&actor.show.document().media_pins, url)
                    .is_none()
            })
            .count();
        assert_eq!(not_saved, 50);
        actor.publish_health();
    }
    println!(
        "legacy scan lower-bound + publication: {:.2} us/call",
        baseline.elapsed().as_secs_f64() * 1_000_000.0 / 1000.0
    );
    let start = std::time::Instant::now();
    for _ in 0..1000 {
        actor.publish_health();
    }
    println!(
        "media_health_publish_cost_5000_items: {:.2} us/call",
        start.elapsed().as_secs_f64() * 1_000_000.0 / 1000.0
    );
}

// Complete an already admitted fetch synchronously; never hide missing scheduling in a test.
fn complete_fetch(actor: &mut Actor, url: String, kind: FetchKind, result: FetchResult) {
    let ticket = actor.media.in_flight[&url].ticket;
    actor.media_done(url, kind, ticket, result);
}

fn saved_pin() -> MediaPin {
    MediaPin {
        sha256: crate::media::sha256_hex(&png(8, 8)),
        media_type: crate::media::MediaType::Png,
        bytes: png(8, 8).len() as u64,
        width: 8,
        height: 8,
        fetched_at: 1,
        etag: None,
        last_modified: None,
        previous: None,
    }
}

/// A queued verification from the previous show must not verify the new show's pin.
#[tokio::test]
async fn stale_verified_completion_after_show_switch_is_ignored() {
    let mut actor = actor_with_items(1);
    let url = "https://img.test/0.png".to_string();
    let pin = saved_pin();
    let mut pins = BTreeMap::new();
    pins.insert(url.clone(), pin.clone());
    actor.show.store_media_pins(pins).unwrap();
    actor.media_enqueue(url.clone(), FetchKind::VerifyThenFetch);
    let stale_ticket = actor.media.in_flight[&url].ticket;
    actor.media.reset();
    assert!(actor.media.in_flight.is_empty() && actor.media.verified.is_empty());
    actor.media_done(
        url.clone(),
        FetchKind::VerifyThenFetch,
        stale_ticket,
        FetchResult::Verified,
    );
    assert!(
        !actor.media.verified.contains(&pin.sha256),
        "a completion this show never started marked its pin verified (copy served without verification)"
    );
    assert!(actor.media.checked_at.is_empty());
    assert!(actor.media.in_flight.is_empty());
    actor.media.reset();
}

#[tokio::test]
async fn stale_completion_keeps_current_fetch_tracked() {
    let mut actor = actor_with_items(1);
    let url = "https://img.test/0.png".to_string();
    actor.media_enqueue(url.clone(), FetchKind::Pin);
    let stale_ticket = actor.media.in_flight[&url].ticket;
    actor.media.reset();
    actor.media_enqueue(url.clone(), FetchKind::Pin);
    let current_ticket = actor.media.in_flight[&url].ticket;
    assert!(current_ticket > stale_ticket, "tickets must survive reset");
    actor.media_done(
        url.clone(),
        FetchKind::Pin,
        stale_ticket,
        FetchResult::StoreFailed,
    );
    let tracked = actor.media.in_flight.get(&url).map(|f| f.ticket) == Some(current_ticket);
    let failed = actor.media.failed.contains_key(&url);
    actor.media.reset();
    assert!(
        tracked && !failed,
        "T1's stale result untracked T2 (tracked={tracked}) and marked the URL failed (failed={failed}) while T2 still runs"
    );
}

#[tokio::test]
async fn stale_completion_does_not_finish_open_pass() {
    let mut actor = actor_with_items(1);
    let url = "https://img.test/0.png".to_string();
    actor.media_enqueue(url.clone(), FetchKind::Pin);
    let stale_ticket = actor.media.in_flight[&url].ticket;
    actor.media.reset();
    actor.media_open_pass();
    let current_ticket = actor.media.in_flight[&url].ticket;
    let mut events = actor.events.subscribe();
    let before_health = actor.health.snapshot();
    let before_rev = actor.rev;
    let before_counts = (
        actor.media.total,
        actor.media.not_saved,
        actor.media.blanked,
    );
    let before_pins = actor.show.document().media_pins.clone();
    // Every result variant is guarded before it can mutate actor or show state.
    for result in [
        FetchResult::Verified,
        FetchResult::NotModified,
        passes::stored(8),
        passes::failed(),
        FetchResult::StoreFailed,
    ] {
        actor.media_done(url.clone(), FetchKind::Pin, stale_ticket, result);
        assert!(
            events.try_recv().is_err(),
            "stale completion emitted an event or early summary"
        );
        assert!(
            actor
                .media
                .pass
                .as_ref()
                .is_some_and(|p| p.pending.contains(&url))
        );
        assert_eq!(actor.media.in_flight[&url].ticket, current_ticket);
        assert!(actor.media.verified.is_empty());
        assert!(actor.media.failed.is_empty());
        assert!(actor.media.checked_at.is_empty());
        assert!(actor.media.changed_at_open.is_empty());
        assert!(actor.media.pin_limit.is_empty());
        assert_eq!(actor.show.document().media_pins, before_pins);
        assert_eq!(actor.rev, before_rev);
        assert_eq!(
            (
                actor.media.total,
                actor.media.not_saved,
                actor.media.blanked
            ),
            before_counts
        );
        let after_health = actor.health.snapshot();
        assert_eq!(after_health.playout, before_health.playout);
        assert_eq!(after_health.events, before_health.events);
    }
    actor.media_done(url, FetchKind::Pin, current_ticket, passes::stored(8));
    assert_eq!(
        passes::summaries(&mut events),
        vec![
            json!({"trigger":"showOpen","total":1,"saved":1,"notSaved":0,"blanked":0,"changed":0,"failedKeptCopy":0})
        ]
    );
    assert!(actor.media.pass.is_none());
    actor.media.reset();
}

#[tokio::test]
async fn current_ticket_completion_verifies_pin_and_revalidation_uses_a_fresh_ticket() {
    let mut actor = actor_with_items(1);
    let url = "https://img.test/0.png".to_string();
    let pin = saved_pin();
    actor
        .show
        .store_media_pins(BTreeMap::from([(url.clone(), pin.clone())]))
        .unwrap();
    actor.media_open_pass();
    let ticket = actor.media.in_flight[&url].ticket;
    actor.media_done(
        url.clone(),
        FetchKind::VerifyThenFetch,
        ticket,
        FetchResult::Verified,
    );
    assert!(actor.media.verified.contains(&pin.sha256));
    assert!(actor.media.checked_at.contains_key(&url));
    let revalidation_ticket = actor.media.in_flight[&url].ticket;
    assert!(revalidation_ticket > ticket);
    let mut events = actor.events.subscribe();
    actor.media_done(
        url.clone(),
        FetchKind::VerifyThenFetch,
        ticket,
        FetchResult::Verified,
    );
    assert!(
        events.try_recv().is_err(),
        "duplicate completion must also be stale"
    );
    assert_eq!(actor.media.in_flight[&url].ticket, revalidation_ticket);
    actor.media_done(
        url,
        FetchKind::Revalidate,
        revalidation_ticket,
        FetchResult::NotModified,
    );
    assert!(actor.media.in_flight.is_empty());
    assert_eq!(passes::summaries(&mut events).len(), 1);
    actor.media.reset();
}
