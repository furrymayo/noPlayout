//! Permanent regressions for ADR 0177 actor bookkeeping.
use super::*;

async fn saved(m: &MediaRig, url: &str) -> MediaEntry {
    for _ in 0..1000 {
        if let Some(e) = m
            .rig
            .handle
            .media_list()
            .await
            .unwrap()
            .media
            .into_iter()
            .find(|e| e.url == url)
            && e.copy.is_some()
        {
            return e;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no saved copy");
}

async fn six_links(m: &MediaRig) -> Vec<String> {
    let mut urls = vec![];
    for i in 0..6 {
        let path = format!("/q{i}.png");
        m.server.image(&path, png(16, 16), "image/png");
        let url = format!("http://img.test:{}{path}", m.server.addr.port());
        m.rig
            .add("Logo", &hash('m'), "1", i + 1, json!({"logo": url}))
            .await;
        urls.push(url);
    }
    for u in &urls {
        saved(m, u).await;
    }
    urls
}

async fn wait_hits(server: &Server, n: usize) {
    for _ in 0..300 {
        if server.total_hits() >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn refresh_identical_bytes_drains_queue() {
    let m = MediaRig::start(None).await;
    six_links(&m).await;
    let before = m.server.total_hits();
    let releases: Vec<_> = (0..6)
        .map(|i| m.server.held_image(&format!("/q{i}.png"), png(16, 16)))
        .collect();
    m.rig.handle.media_refresh(None).await.unwrap();
    wait_hits(&m.server, before + 2).await;
    assert_eq!(
        m.server.total_hits(),
        before + 2,
        "hold the first two requests"
    );
    for r in &releases {
        r.release();
    }
    wait_hits(&m.server, before + 6).await;
    assert_eq!(
        m.server.total_hits() - before,
        6,
        "identical-image completion must drain queued refreshes"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn revalidation_identical_bytes_drains_queue() {
    let m = MediaRig::start(None).await;
    six_links(&m).await;
    m.rig.handle.save_now().await.unwrap();
    wait_saved(&m).await;
    let show = m.rig.handle.snapshot().await.unwrap().show.id;
    m.rig.handle.new_show("Other").await.unwrap();
    let before = m.server.total_hits();
    let releases: Vec<_> = (0..6)
        .map(|i| m.server.held_image(&format!("/q{i}.png"), png(16, 16)))
        .collect();
    m.rig.handle.open_show(show).await.unwrap();
    wait_hits(&m.server, before + 2).await;
    for r in &releases {
        r.release();
    }
    wait_hits(&m.server, before + 6).await;
    assert_eq!(
        m.server.total_hits() - before,
        6,
        "200 same-bytes revalidation must drain the queue"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn typed_address_edit_invalidates_media_before_fetch_result() {
    let m = MediaRig::start(None).await;
    let id = m.add_logo().await;
    m.wait_state(MediaState::Saved).await;
    let release = m.server.held_image("/typed.png", png(24, 24));
    let url = format!("http://img.test:{}/typed.png", m.server.addr.port());
    let mut events = m.rig.handle.subscribe();
    m.rig
        .handle
        .edit(Edit::SetData {
            item_id: id,
            data: json!({"logo":url, "text":"a"}).as_object().unwrap().clone(),
        })
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let Some(Delivery::Event(event)) = events.next().await else {
                panic!("expected an enqueue invalidation, not a closed/lagged stream");
            };
            if event.kind == EventKind::Media && event.payload["url"] == url {
                assert_eq!(event.payload, json!({"url":url}));
                return;
            }
        }
    })
    .await
    .expect("typed address must invalidate media before the held fetch completes");
    let entry = m
        .rig
        .handle
        .media_list()
        .await
        .unwrap()
        .media
        .into_iter()
        .find(|entry| entry.url == url)
        .unwrap();
    assert_eq!(entry.state, MediaState::Fetching);
    assert!(entry.copy.is_none());
    assert!(
        !m.rig
            .handle
            .document()
            .await
            .unwrap()
            .media_pins
            .contains_key(&url)
    );
    release.release();
    assert_eq!(saved(&m, &url).await.copy.unwrap().width, 24);
}

#[tokio::test(flavor = "multi_thread")]
async fn variable_url_change_is_fetched_and_pinned() {
    let m = MediaRig::start(None).await;
    let id = m.add_logo().await;
    m.wait_state(MediaState::Saved).await;
    let v = m
        .rig
        .handle
        .variable_create(
            serde_json::from_value(json!({"name":"Image", "type":"text", "start":m.url})).unwrap(),
        )
        .await
        .unwrap();
    m.rig
        .handle
        .item_link_put(id, "logo", v.id, None)
        .await
        .unwrap();
    let other = format!("http://img.test:{}/variable.png", m.server.addr.port());
    m.server.image("/variable.png", png(24, 24), "image/png");
    m.rig
        .handle
        .variable_set(&v.remote_name, json!(other))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(
        m.server.hits("/variable.png").len(),
        1,
        "new linked image URL must be fetched off-air too"
    );
    assert_eq!(saved(&m, &other).await.copy.unwrap().width, 24);
}

async fn promote(m: &MediaRig) -> FakePage {
    let channel = m.rig.bus.channel("1").unwrap();
    let inc = channel
        .new_incarnation("media-identity".into())
        .await
        .unwrap();
    channel.promote(inc).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    let link = m
        .rig
        .bus
        .attach_page(
            "1",
            true,
            Register {
                channel: "1".into(),
                role: Role::Program,
                host_version: "0.0.1".into(),
                last_seq: None,
                inc: Some(inc),
                token: Some("media-identity".into()),
            },
        )
        .await
        .unwrap();
    let page = FakePage::spawn(link);
    assert!(
        m.rig
            .wait_until(|| async { page.instance_on(1).is_some() })
            .await
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    page
}

async fn identical_copy_url_change(mode: &str) {
    let m = MediaRig::start(None).await;
    let id = m.add_logo().await;
    m.wait_state(MediaState::Saved).await;
    let other = format!("http://img.test:{}/same.png", m.server.addr.port());
    m.server.image("/same.png", png(32, 32), "image/png");
    m.rig
        .add("Second", &hash('m'), "1", 2, json!({"logo":other}))
        .await;
    saved(&m, &other).await;
    let v = m
        .rig
        .handle
        .variable_create(
            serde_json::from_value(json!({"name":"Image", "type":"text", "start":m.url})).unwrap(),
        )
        .await
        .unwrap();
    if mode != "typed" {
        m.rig
            .handle
            .item_link_put(id, "logo", v.id, None)
            .await
            .unwrap();
    }
    if mode == "frozen" {
        m.rig
            .handle
            .edit(Edit::SetLiveUpdate {
                item_id: id,
                live_update: false,
            })
            .await
            .unwrap();
    }
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    let held = m.page_logo(1);
    if mode == "typed" {
        m.rig
            .handle
            .edit_data(id, "logo", Some(json!(other)))
            .await
            .unwrap();
    } else {
        m.rig
            .handle
            .variable_set(&v.remote_name, json!(other))
            .await
            .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    if mode == "frozen" {
        m.rig.handle.update_now(id).await.unwrap();
    }
    assert_eq!(m.page_logo(1), held);
    if mode == "typed" {
        // Link the already-edited field so the recovery re-push exercises its held identity.
        m.rig
            .handle
            .variable_set(&v.remote_name, json!(other))
            .await
            .unwrap();
        m.rig
            .handle
            .item_link_put(id, "logo", v.id, None)
            .await
            .unwrap();
    }
    m.server.image("/same.png", png(64, 64), "image/png");
    m.rig
        .handle
        .media_refresh(Some(other.clone()))
        .await
        .unwrap();
    for _ in 0..500 {
        if saved(&m, &other).await.copy.unwrap().width == 64 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(saved(&m, &other).await.copy.unwrap().width, 64);
    let page = promote(&m).await;
    assert_eq!(
        page.instance_on(1).unwrap().data["logo"],
        held,
        "unchanged new URL must keep the held copy on recovery"
    );
    if mode == "frozen" {
        assert!(
            !m.rig
                .handle
                .snapshot()
                .await
                .unwrap()
                .pending
                .contains_key(&id),
            "advanced identity is not pending after recovery"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn identical_copy_variable_url_change_holds_new_identity() {
    identical_copy_url_change("variable").await;
}
#[tokio::test(flavor = "multi_thread")]
async fn identical_copy_typed_url_change_holds_new_identity() {
    identical_copy_url_change("typed").await;
}
#[tokio::test(flavor = "multi_thread")]
async fn identical_copy_frozen_update_holds_new_identity() {
    identical_copy_url_change("frozen").await;
}

async fn wait_saved(m: &MediaRig) {
    for _ in 0..500 {
        if m.rig.handle.snapshot().await.unwrap().autosave.state == AutosaveState::Saved {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("show never saved");
}

#[tokio::test(flavor = "multi_thread")]
async fn reopen_invalidates_previous_verification() {
    let m = MediaRig::start(None).await;
    m.add_logo().await;
    m.wait_state(MediaState::Saved).await;
    m.rig.handle.save_now().await.unwrap();
    wait_saved(&m).await;
    let show_id = m.rig.handle.snapshot().await.unwrap().show.id;
    m.rig.handle.new_show("Other").await.unwrap();
    let path = m
        .rig
        .dir
        .join("media")
        .join(format!("{}.png", sha256_hex(&png(32, 32))));
    std::fs::write(path, b"damaged").unwrap();
    m.lookup.set("img.test", vec![vec![]]);
    m.rig.handle.open_show(show_id).await.unwrap();
    let entry = wait_category(&m, &m.url).await;
    assert!(
        entry.copy.is_none(),
        "failed verification may not inherit an earlier show's verified bit"
    );
}

#[test]
fn link_warning_redacts_url_credentials_and_query() {
    use crate::playout::effective::{LinkWarning, LinkWarningKind};
    let warning = LinkWarning {
        field_key: "logo".into(),
        kind: LinkWarningKind::MissingVariable,
        label: "Team logo".into(),
        label_is_key: false,
        variable_name: None,
        refused_value: None,
        typed_value: Some(json!(
            "https://operator:private@img.test/logo.png?token=private#private"
        )),
    };
    let message = warning.message(None, &Default::default());
    assert!(
        !message.contains("private") && !message.contains("operator"),
        "URL credentials, query and fragment must be redacted"
    );
    assert!(message.contains("img.test/logo.png"));
}
