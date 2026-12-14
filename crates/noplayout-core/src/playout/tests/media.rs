//! Pinned-link images in the actor (ADR 0177 §10, delivery and show lists): real bus actors
//! with a fake page, a loopback image server behind the injected resolver, real show files.
use super::rig::*;
use crate::hostbus::wire::{Method, Register, Role};
use crate::media::address::AddressClass;
use crate::media::fetch::{Fetcher, TestAddress};
use crate::media::sniff::fixtures::png;
use crate::media::testing::{MapLookup, Server};
use crate::media::{MediaType, sha256_hex};
use crate::playout::*;
use crate::show::Edit;
use serde_json::{Value, json};
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn media_graphics() -> Arc<MapGraphics> {
    let graphics = Arc::new(MapGraphics::default());
    graphics.add(
        &hash('m'),
        json!({"id": "logo", "name": "Logo", "stepCount": 1, "schema": {"properties": {
            "logo": {"type": "string", "label": "Team logo", "gddType": "file-path/image-path"},
            "text": {"type": "string"}
        }}}),
    );
    graphics.add(&hash('a'), scorebug_manifest());
    graphics
}

struct MediaRig {
    rig: Rig,
    server: Server,
    lookup: Arc<MapLookup>,
    url: String,
}

impl MediaRig {
    async fn start(dir: Option<PathBuf>) -> Self {
        let server = Server::start().await;
        server.image("/logo.png", png(32, 32), "image/png");
        let lookup = MapLookup::with("img.test", vec![vec![LO]]);
        let fetcher = Arc::new(Fetcher::for_test(
            lookup.clone(),
            Some(TestAddress {
                addr: server.addr,
                class: AddressClass::Public,
            }),
        ));
        let rig = Rig::start(RigOptions {
            graphics: Some(media_graphics()),
            fetcher: Some(fetcher),
            dir,
            ..RigOptions::default()
        })
        .await;
        let url = format!("http://img.test:{}/logo.png", server.addr.port());
        Self {
            rig,
            server,
            lookup,
            url,
        }
    }
    async fn add_logo(&self) -> Uuid {
        self.rig
            .add(
                "Logo",
                &hash('m'),
                "1",
                1,
                json!({"logo": self.url, "text": "a"}),
            )
            .await
    }
    async fn entry(&self) -> Option<MediaEntry> {
        self.rig
            .handle
            .media_list()
            .await
            .unwrap()
            .media
            .into_iter()
            .find(|e| e.url == self.url)
    }
    /// Wait up to 10 s for the link to reach `state` (the 1 s debounce plus a local fetch).
    async fn wait_state(&self, state: MediaState) -> MediaEntry {
        for _ in 0..1000 {
            if let Some(entry) = self.entry().await
                && entry.state == state
            {
                return entry;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the link never reached {state:?}: {:?}", self.entry().await);
    }
    fn media_path(bytes: &[u8]) -> String {
        format!("/media/{}.png", sha256_hex(bytes))
    }
    fn page_logo(&self, layer: u32) -> Value {
        self.rig.page("1").instance_on(layer).unwrap().data["logo"].clone()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cue_uses_the_url_before_the_pin_and_take_uses_the_copy_after_it() {
    let m = MediaRig::start(None).await;
    let id = m.add_logo().await;
    // CUE at once: no pin yet, the URL passes through (§3.1), and no fetch has started: the
    // §6.1 debounce has not elapsed.
    m.rig.handle.cue(id).await.unwrap();
    m.rig.settle().await;
    let cued = m
        .rig
        .page("1")
        .state()
        .instances
        .values()
        .find(|i| i.cued)
        .unwrap()
        .clone();
    assert_eq!(cued.data["logo"], m.url);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(
        m.server.total_hits(),
        0,
        "nothing fetched inside the debounce"
    );
    assert_eq!(m.entry().await.unwrap().state, MediaState::Fetching);
    let saved = m.wait_state(MediaState::Saved).await;
    let pin = saved.pin.clone().expect("a pin");
    assert_eq!(pin.sha256, sha256_hex(&png(32, 32)));
    assert_eq!(
        (pin.media_type, pin.width, pin.height, pin.bytes),
        (MediaType::Png, 32, 32, png(32, 32).len() as u64)
    );
    assert_eq!(pin.etag.as_deref(), Some("\"v1\""));
    assert_eq!(saved.items, vec![id]);
    assert_eq!(m.server.hits("/logo.png").len(), 1);
    // The copy is in the store and the pin in the document, marked dirty for autosave.
    let doc = m.rig.handle.document().await.unwrap();
    assert_eq!(doc.media_pins[&m.url].sha256, pin.sha256);
    assert!(
        m.rig
            .dir
            .join("media")
            .join(format!("{}.png", pin.sha256))
            .is_file()
    );
    // TAKE: the stale preload is refreshed from the current pin before Play (§3.4).
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    assert_eq!(m.page_logo(1), MediaRig::media_path(&png(32, 32)));
    let methods = m.rig.page("1").methods();
    assert!(methods.contains(&Method::UpdateAction) && methods.last() == Some(&Method::PlayAction));
    // The typed document still holds the URL.
    let item = m
        .rig
        .handle
        .document()
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|i| i.id == id)
        .unwrap();
    assert_eq!(item.data["logo"], m.url);
    // Health: nothing not saved any more.
    assert_eq!(m.rig.health.snapshot().playout.unwrap().media_not_saved, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_on_air_instance_never_swaps_and_the_next_take_uses_the_new_copy() {
    let m = MediaRig::start(None).await;
    // The logo is a linked field too, so the recovery re-push reaches it (ADR 0174).
    let variable = m
        .rig
        .handle
        .variable_create(
            serde_json::from_value(json!({"name": "Logo link", "type": "text", "start": m.url}))
                .unwrap(),
        )
        .await
        .unwrap();
    let id = m
        .rig
        .add(
            "Logo",
            &hash('m'),
            "1",
            1,
            json!({"logo": "typed", "text": "a"}),
        )
        .await;
    m.rig
        .handle
        .item_link_put(id, "logo", variable.id, None)
        .await
        .unwrap();
    m.wait_state(MediaState::Saved).await;
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    let first = MediaRig::media_path(&png(32, 32));
    assert_eq!(m.page_logo(1), first);
    // The image behind the link changes; an explicit refresh pins the new bytes.
    m.server.image("/logo.png", png(64, 64), "image/png");
    let refreshed = m
        .rig
        .handle
        .media_refresh(Some(m.url.clone()))
        .await
        .unwrap();
    assert_eq!(refreshed.queued, vec![m.url.clone()]);
    for _ in 0..500 {
        if m.entry()
            .await
            .unwrap()
            .pin
            .as_ref()
            .is_some_and(|p| p.width == 64)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let pin = m.entry().await.unwrap().pin.unwrap();
    assert_eq!(
        (pin.width, pin.previous.as_ref().map(|p| p.width)),
        (64, Some(32))
    );
    let second = MediaRig::media_path(&png(64, 64));
    // (a) A live typed edit to another field: only that key is sent.
    let before = m.rig.page("1").methods().len();
    m.rig
        .handle
        .edit_data(id, "text", Some(json!("b")))
        .await
        .unwrap();
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 3).await;
    m.rig.settle().await;
    let updates: Vec<Value> = m.rig.page("1").state().actions[before..]
        .iter()
        .filter(|a| a.method == Method::UpdateAction)
        .map(|a| a.params["data"].clone())
        .collect();
    assert_eq!(updates, vec![json!({"text": "b"})], "the image key is held");
    assert_eq!(m.page_logo(1), first);
    // (b) The recovery re-push after a K-path promotion sends the linked keys; the image key
    // whose typed URL is unchanged keeps the held copy.
    let promote = |label: &'static str| {
        let bus = m.rig.bus.clone();
        async move {
            let channel = bus.channel("1").unwrap();
            let inc = channel.new_incarnation(label.into()).await.unwrap();
            channel.promote(inc).await;
            tokio::time::sleep(Duration::from_millis(80)).await;
            let link = bus
                .attach_page(
                    "1",
                    true,
                    Register {
                        channel: "1".into(),
                        role: Role::Program,
                        host_version: "0.0.1".into(),
                        last_seq: None,
                        inc: Some(inc),
                        token: Some(label.into()),
                    },
                )
                .await
                .unwrap();
            FakePage::spawn(link)
        }
    };
    let page = promote("media-recovery").await;
    assert!(
        m.rig
            .wait_until(|| async { page.instance_on(1).is_some_and(|i| i.data["text"] == "b") })
            .await
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        page.instance_on(1).unwrap().data["logo"],
        first,
        "the re-push kept the copy"
    );
    assert!(
        page.state()
            .actions
            .iter()
            .all(|a| a.method != Method::UpdateAction || a.params["data"].get("logo").is_none()),
        "no update carried the image key: {:?}",
        page.state().actions
    );
    // (c) Frozen: the re-push makes nothing pending for a held image key, and Update now after
    // a typed edit sends that edit alone.
    m.rig
        .handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        })
        .await
        .unwrap();
    let page = promote("media-recovery-frozen").await;
    assert!(
        m.rig
            .wait_until(|| async { page.instance_on(1).is_some_and(|i| i.data["text"] == "b") })
            .await
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !m.rig
            .handle
            .snapshot()
            .await
            .unwrap()
            .pending
            .contains_key(&id),
        "a held image key is never pending"
    );
    m.rig
        .handle
        .edit_data(id, "text", Some(json!("c")))
        .await
        .unwrap();
    assert_eq!(
        m.rig.handle.snapshot().await.unwrap().pending[&id],
        vec!["text".to_string()]
    );
    m.rig.handle.update_now(id).await.unwrap();
    assert!(
        m.rig
            .wait_until(|| async { page.instance_on(1).is_some_and(|i| i.data["text"] == "c") })
            .await
    );
    assert_eq!(page.instance_on(1).unwrap().data["logo"], first);
    m.rig
        .handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: true,
        })
        .await
        .unwrap();
    // The next TAKE uses the new copy.
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    assert!(
        m.rig
            .wait_until(|| async {
                page.instance_on(1)
                    .is_some_and(|i| i.data["logo"] == second)
            })
            .await
    );
    // "Use previous image" swaps; the next TAKE goes back to the first copy (§2.3).
    let entry = m.rig.handle.media_use_previous(&m.url).await.unwrap();
    assert_eq!(entry.pin.as_ref().unwrap().width, 32);
    assert_eq!(
        entry.pin.as_ref().unwrap().previous.as_ref().unwrap().width,
        64
    );
    assert_eq!(
        page.instance_on(1).unwrap().data["logo"],
        second,
        "the swap never touches air"
    );
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    assert!(
        m.rig
            .wait_until(|| async { page.instance_on(1).is_some_and(|i| i.data["logo"] == first) })
            .await
    );
    // Swapping again is the inverse; a pin without a previous refuses.
    assert_eq!(
        m.rig
            .handle
            .media_use_previous(&m.url)
            .await
            .unwrap()
            .pin
            .unwrap()
            .width,
        64
    );
    let other = format!("http://img.test:{}/other.png", m.server.addr.port());
    let e = m.rig.handle.media_use_previous(&other).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);
}

#[tokio::test(flavor = "multi_thread")]
async fn changing_the_url_on_air_sends_the_new_links_state_as_a_typed_edit() {
    let m = MediaRig::start(None).await;
    m.server.image("/other.png", png(8, 8), "image/png");
    let id = m.add_logo().await;
    m.wait_state(MediaState::Saved).await;
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    let other = format!("http://img.test:{}/other.png", m.server.addr.port());
    m.rig
        .handle
        .edit_data(id, "logo", Some(json!(other)))
        .await
        .unwrap();
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 3).await;
    m.rig.settle().await;
    // The new link has no pin yet: its URL goes to air (today's behaviour) with the amber state.
    assert_eq!(m.page_logo(1), other);
    let health = m.rig.health.snapshot().playout.unwrap();
    assert_eq!(health.media_not_saved, 1);
    let warning = health.instances[0].warning.clone().unwrap();
    assert!(warning.contains("Team logo"), "{warning}");
    assert!(!warning.contains("img.test"), "never an address: {warning}");
    // Once pinned, the on-air instance still keeps the URL it went on with.
    for _ in 0..1000 {
        let list = m.rig.handle.media_list().await.unwrap();
        if list
            .media
            .iter()
            .any(|e| e.url == other && e.state == MediaState::Saved)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 2).await;
    m.rig.settle().await;
    assert_eq!(
        m.page_logo(1),
        other,
        "a pin arriving after TAKE waits for the next TAKE"
    );
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    assert_eq!(m.page_logo(1), MediaRig::media_path(&png(8, 8)));
}

#[tokio::test(flavor = "multi_thread")]
async fn recovery_replay_uses_the_copy_with_the_network_off() {
    let dir = temp_dir("media-recovery");
    let (url, port, show_id) = {
        let m = MediaRig::start(Some(dir.clone())).await;
        let id = m.add_logo().await;
        m.wait_state(MediaState::Saved).await;
        m.rig
            .handle
            .take(Selector::Item { item_id: id })
            .await
            .unwrap();
        m.rig.settle().await;
        assert_eq!(m.page_logo(1), MediaRig::media_path(&png(32, 32)));
        m.rig.handle.save_now().await.unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
        let show_id = m.rig.handle.snapshot().await.unwrap().show.id;
        m.rig.handle.shutdown().await;
        let MediaRig {
            rig, server, url, ..
        } = m;
        std::mem::forget(rig);
        (url, server.addr.port(), show_id)
    };
    // The network is off: the resolver answers nothing and the server is unreachable.
    let offline = Arc::new(Fetcher::for_test(Arc::new(MapLookup::default()), None));
    let rig = Rig::start(RigOptions {
        graphics: Some(media_graphics()),
        fetcher: Some(offline),
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    assert_eq!(rig.handle.snapshot().await.unwrap().show.id, show_id);
    let outcome = rig.handle.restore(true).await.unwrap();
    assert_eq!(outcome.restored, vec![("1".to_string(), 1)]);
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["logo"],
        MediaRig::media_path(&png(32, 32)),
        "the journal carries the copy, no network needed"
    );
    // The pin verified against the store; the quiet revalidation failed and kept the copy.
    for _ in 0..500 {
        let entry = rig
            .handle
            .media_list()
            .await
            .unwrap()
            .media
            .into_iter()
            .find(|e| e.url == url);
        if entry
            .as_ref()
            .is_some_and(|e| e.state == MediaState::UnreachableUsingCopy)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let entry = rig
        .handle
        .media_list()
        .await
        .unwrap()
        .media
        .into_iter()
        .find(|e| e.url == url)
        .unwrap();
    assert_eq!(entry.state, MediaState::UnreachableUsingCopy);
    assert_eq!(
        entry.last_error,
        Some(crate::media::ErrorCategory::Unreachable)
    );
    assert_eq!(entry.pin.unwrap().sha256, sha256_hex(&png(32, 32)));
    // A fresh TAKE still delivers the copy.
    let id = rig.handle.document().await.unwrap().items[0].id;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["logo"],
        MediaRig::media_path(&png(32, 32))
    );
    let _ = port;
}

#[tokio::test(flavor = "multi_thread")]
async fn refused_links_are_blanked_with_a_red_warning_and_never_fetched() {
    let m = MediaRig::start(None).await;
    let refused = format!("http://127.0.0.1:{}/logo.png", m.server.addr.port());
    let id = m
        .rig
        .add(
            "Logo",
            &hash('m'),
            "1",
            1,
            json!({"logo": refused, "text": "a"}),
        )
        .await;
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    assert_eq!(m.page_logo(1), "");
    tokio::time::sleep(MEDIA_FETCH_DEBOUNCE + Duration::from_millis(300)).await;
    assert_eq!(
        m.server.total_hits(),
        0,
        "a refused address is never fetched"
    );
    let list = m.rig.handle.media_list().await.unwrap();
    let entry = list.media.iter().find(|e| e.url == refused).unwrap();
    assert_eq!(entry.state, MediaState::Refused);
    assert_eq!(list.not_saved, 1);
    let health = m.rig.health.snapshot().playout.unwrap();
    let warning = health.instances[0].warning.clone().unwrap();
    assert_eq!(
        warning,
        wording::fill(wording::media::REFUSED, &[("label", "Team logo")])
    );
    assert!(!warning.contains("127.0.0.1"));
    // A localhost name and a link-local literal are refused the same way; `data:` and
    // relative values are not links at all.
    for value in ["http://localhost/x.png", "http://169.254.169.254/x.png"] {
        m.rig
            .handle
            .edit_data(id, "logo", Some(json!(value)))
            .await
            .unwrap();
        tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 3).await;
        m.rig.settle().await;
        assert_eq!(m.page_logo(1), "", "{value}");
    }
    m.rig
        .handle
        .edit_data(id, "logo", Some(json!("logos/home.png")))
        .await
        .unwrap();
    tokio::time::sleep(LIVE_UPDATE_DEBOUNCE * 3).await;
    m.rig.settle().await;
    assert_eq!(m.page_logo(1), "logos/home.png");
    assert!(m.rig.handle.media_list().await.unwrap().media.is_empty());
    assert_eq!(m.server.total_hits(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_of_a_typed_edit_keeps_the_pins_and_save_drops_unreferenced_ones() {
    let m = MediaRig::start(None).await;
    let id = m.add_logo().await;
    m.wait_state(MediaState::Saved).await;
    m.rig
        .handle
        .edit_data(id, "text", Some(json!("b")))
        .await
        .unwrap();
    m.rig.handle.undo().await.unwrap();
    let doc = m.rig.handle.document().await.unwrap();
    assert_eq!(doc.items[0].data["text"], "a");
    assert!(doc.media_pins.contains_key(&m.url), "undo keeps the pin");
    m.rig.handle.redo().await.unwrap();
    assert!(
        m.rig
            .handle
            .document()
            .await
            .unwrap()
            .media_pins
            .contains_key(&m.url)
    );
    // Undo the edit that added the item: the link is gone, the pin stays until a save drops it.
    m.rig.handle.undo().await.unwrap();
    m.rig.handle.undo().await.unwrap();
    let doc = m.rig.handle.document().await.unwrap();
    assert!(doc.items.is_empty());
    assert!(doc.media_pins.contains_key(&m.url));
    assert!(
        m.rig.handle.media_list().await.unwrap().media.is_empty(),
        "no item uses it"
    );
    m.rig.handle.save_now().await.unwrap();
    for _ in 0..500 {
        if m.rig.handle.snapshot().await.unwrap().autosave.state == AutosaveState::Saved {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let doc = m.rig.handle.document().await.unwrap();
    assert!(
        doc.media_pins.is_empty(),
        "unreferenced pins are dropped at save"
    );
    let saved: Value = serde_json::from_slice(
        &std::fs::read(
            m.rig
                .dir
                .join("shows")
                .join(format!("{}{SHOW_SUFFIX}", doc.id)),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(saved["mediaPins"], json!({}));
    assert_eq!(saved["schemaVersion"], 3);
    // The store keeps the bytes (no garbage collection in this slice, §2.6).
    assert!(
        m.rig
            .dir
            .join("media")
            .join(format!("{}.png", sha256_hex(&png(32, 32))))
            .is_file()
    );
    // Redo brings the link back; the pin is fetched again (the §6.1 rule, through the API path).
    m.rig.handle.redo().await.unwrap();
    m.rig.handle.redo().await.unwrap();
    m.wait_state(MediaState::Saved).await;
    assert_eq!(m.server.hits("/logo.png").len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_moved_show_refetches_missing_files_at_open_and_changed_bytes_warn() {
    let m = MediaRig::start(None).await;
    let id = m.add_logo().await;
    m.wait_state(MediaState::Saved).await;
    m.rig.handle.save_now().await.unwrap();
    for _ in 0..500 {
        if m.rig.handle.snapshot().await.unwrap().autosave.state == AutosaveState::Saved {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let show_id = m.rig.handle.snapshot().await.unwrap().show.id;
    let show_file = m
        .rig
        .dir
        .join("shows")
        .join(format!("{show_id}{SHOW_SUFFIX}"));
    // "Move" the show: the file alone, into a data directory without the media store.
    let moved = temp_dir("media-moved");
    std::fs::create_dir_all(moved.join("shows")).unwrap();
    std::fs::copy(
        &show_file,
        moved.join("shows").join(format!("{show_id}{SHOW_SUFFIX}")),
    )
    .unwrap();
    std::fs::write(
        moved.join(APP_STATE_FILE),
        serde_json::to_vec(&AppState {
            schema_version: 1,
            last_show_id: Some(show_id),
        })
        .unwrap(),
    )
    .unwrap();
    // The image behind the link changed meanwhile.
    m.server.image("/logo.png", png(48, 48), "image/png");
    let fetcher = Arc::new(Fetcher::for_test(
        m.lookup.clone(),
        Some(TestAddress {
            addr: m.server.addr,
            class: AddressClass::Public,
        }),
    ));
    let mut events = None;
    let rig = Rig::start(RigOptions {
        graphics: Some(media_graphics()),
        fetcher: Some(fetcher),
        dir: Some(moved.clone()),
        ..RigOptions::default()
    })
    .await;
    assert_eq!(rig.handle.snapshot().await.unwrap().show.id, show_id);
    for _ in 0..1000 {
        let list = rig.handle.media_list().await.unwrap();
        if let Some(entry) = list.media.iter().find(|e| e.url == m.url)
            && entry.pin.as_ref().is_some_and(|p| p.width == 48)
        {
            events = Some(entry.clone());
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let entry = events.expect("the missing file was fetched again");
    assert_eq!(entry.state, MediaState::Saved);
    let pin = entry.pin.unwrap();
    assert_eq!(pin.sha256, sha256_hex(&png(48, 48)));
    assert_eq!(
        pin.previous.as_ref().map(|p| p.sha256.as_str()),
        Some(sha256_hex(&png(32, 32)).as_str())
    );
    assert!(
        entry.notes.iter().any(|n| n == "changedSinceSaved"),
        "{:?}",
        entry.notes
    );
    assert!(
        moved
            .join("media")
            .join(format!("{}.png", pin.sha256))
            .is_file()
    );
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    assert_eq!(
        rig.page("1").instance_on(1).unwrap().data["logo"],
        MediaRig::media_path(&png(48, 48))
    );
    // The original data directory: the file is present, verified by hash, revalidated quietly
    // (a 200 with different bytes replaces the pin there too, under the no-swap rule).
    drop(rig);
    let _ = std::fs::remove_dir_all(moved);
}

#[tokio::test(flavor = "multi_thread")]
async fn show_open_verifies_pins_revalidates_quietly_and_reports_the_preflight() {
    let dir = temp_dir("media-open");
    let m = MediaRig::start(Some(dir.clone())).await;
    let id = m.add_logo().await;
    m.wait_state(MediaState::Saved).await;
    // A second link that will not be saved (unknown host).
    let unpinned = "http://nowhere.test/missing.png";
    m.rig
        .add("Other", &hash('m'), "1", 2, json!({"logo": unpinned}))
        .await;
    tokio::time::sleep(MEDIA_FETCH_DEBOUNCE + Duration::from_millis(500)).await;
    m.rig.handle.save_now().await.unwrap();
    for _ in 0..500 {
        if m.rig.handle.snapshot().await.unwrap().autosave.state == AutosaveState::Saved {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let hits_before = m.server.hits("/logo.png").len();
    m.rig.handle.shutdown().await;
    let MediaRig {
        rig,
        server,
        lookup,
        url,
    } = m;
    std::mem::forget(rig);
    // Reopen: a 304 for the pinned link, nothing for the unpinned one, one preflight line.
    server.route("/logo.png", |headers| {
        if headers.get("if-none-match").is_some() {
            axum::response::Response::builder()
                .status(304)
                .body(axum::body::Body::empty())
                .unwrap()
        } else {
            axum::response::Response::builder()
                .header("etag", "\"v1\"")
                .body(axum::body::Body::from(png(32, 32)))
                .unwrap()
        }
    });
    let fetcher = Arc::new(Fetcher::for_test(
        lookup,
        Some(TestAddress {
            addr: server.addr,
            class: AddressClass::Public,
        }),
    ));
    let rig = Rig::start(RigOptions {
        graphics: Some(media_graphics()),
        fetcher: Some(fetcher),
        dir: Some(dir),
        ..RigOptions::default()
    })
    .await;
    let mut stream = rig.handle.subscribe();
    let preflight = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match stream.next().await {
                Some(Delivery::Event(e))
                    if e.kind == EventKind::Media && e.payload.get("preflight").is_some() =>
                {
                    break e.payload["preflight"].clone();
                }
                Some(_) => {}
                None => panic!("stream closed"),
            }
        }
    })
    .await;
    // The preflight may have been emitted before the subscription; the health event ring has it.
    let line = wording::fill(wording::media::PREFLIGHT, &[("saved", "1"), ("total", "2")]);
    if let Ok(preflight) = preflight {
        assert_eq!(preflight, json!({"saved": 1, "total": 2}));
    }
    assert!(
        rig.health.snapshot().events.iter().any(|e| e.text == line),
        "{:?}",
        rig.health.snapshot().events
    );
    for _ in 0..500 {
        if server.hits("/logo.png").len() > hits_before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let revalidation = server.hits("/logo.png");
    assert_eq!(
        revalidation.len(),
        hits_before + 1,
        "one quiet revalidation"
    );
    assert_eq!(
        revalidation.last().unwrap().get("if-none-match").unwrap(),
        "\"v1\""
    );
    let list = rig.handle.media_list().await.unwrap();
    let pinned = list.media.iter().find(|e| e.url == url).unwrap();
    assert_eq!(pinned.state, MediaState::Saved);
    assert!(
        pinned.checked_at.is_some(),
        "a 304 updates the in-memory check time"
    );
    assert_eq!(
        rig.handle.snapshot().await.unwrap().autosave.state,
        AutosaveState::Saved,
        "a 304 never dirties the show"
    );
    let other = list.media.iter().find(|e| e.url == unpinned).unwrap();
    assert!(matches!(
        other.state,
        MediaState::NotSaved | MediaState::Fetching
    ));
    assert_eq!(list.not_saved, 1);
    assert_eq!(rig.health.snapshot().playout.unwrap().media_not_saved, 1);
    let _ = id;
}
