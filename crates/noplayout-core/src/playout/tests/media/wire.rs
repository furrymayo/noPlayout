use super::*;

async fn instance_health_with_media_warnings(blank_hold: bool) -> Value {
    let graphics = Arc::new(MapGraphics::default());
    graphics.add(
        &hash('m'),
        json!({"id":"logos", "name":"Logos", "stepCount":1, "schema":{"properties":{
            "amber":{"type":"string", "label":"Amber logo", "gddType":"file-path/image-path"},
            "blank":{"type":"string", "label":"Blank logo", "gddType":"file-path/image-path"}
        }}}),
    );
    let rig = Rig::start(RigOptions {
        graphics: Some(graphics),
        ..RigOptions::default()
    })
    .await;
    let id = rig
        .add(
            "Logos",
            &hash('m'),
            "1",
            1,
            json!({
                "amber":"https://missing.test/amber.png", "blank":"http://localhost/blocked.png"
            }),
        )
        .await;
    rig.handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    rig.settle().await;
    if blank_hold {
        rig.handle
            .edit(Edit::SetLiveUpdate {
                item_id: id,
                live_update: false,
            })
            .await
            .unwrap();
        rig.handle
            .edit_data(id, "blank", Some(json!("https://missing.test/next.png")))
            .await
            .unwrap();
    }
    rig.handle.save_now().await.unwrap();
    for _ in 0..500 {
        if rig.handle.snapshot().await.unwrap().autosave.state == AutosaveState::Saved {
            return serde_json::to_value(
                rig.health.snapshot().playout.unwrap().instances.remove(0),
            )
            .unwrap();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("Health publication did not finish");
}

#[tokio::test(flavor = "multi_thread")]
async fn health_warning_tone_is_warn_with_only_amber_media_warnings() {
    let instance = instance_health_with_media_warnings(false).await;
    assert!(
        instance["warning"]
            .as_str()
            .unwrap()
            .contains("Amber logo isn't saved")
    );
    assert_eq!(instance["warningTone"], "warn");
}

#[tokio::test(flavor = "multi_thread")]
async fn health_warning_tone_is_error_when_blank_hold_joins_amber_warnings() {
    let instance = instance_health_with_media_warnings(true).await;
    let warning = instance["warning"].as_str().unwrap();
    assert!(warning.contains("Amber logo isn't saved"), "{warning}");
    assert!(
        warning.contains("Blank logo: On air it shows no image."),
        "{warning}"
    );
    assert_eq!(instance["warningTone"], "error");
}

#[tokio::test(flavor = "multi_thread")]
async fn health_warning_tone_is_omitted_without_a_warning() {
    let m = MediaRig::start(None).await;
    let id = m.add_logo().await;
    m.wait_state(MediaState::Saved).await;
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    let instance =
        serde_json::to_value(m.rig.health.snapshot().playout.unwrap().instances.remove(0)).unwrap();
    assert!(instance.get("warning").is_none());
    assert!(instance.get("warningTone").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn on_air_wire_reports_held_delivery_and_known_copy_time() {
    let m = MediaRig::start(None).await;
    let release = m.server.held_image("/logo.png", png(32, 32));
    let id = m.add_logo().await;
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    release.release();
    let copy = m.wait_state(MediaState::Saved).await;
    let wire = serde_json::to_value(&copy).unwrap();
    assert_eq!(
        wire["fields"],
        json!([{"item":id,"key":"logo","onAir":{"held":"web","heldFetchedAt":null,"next":"copy"}}])
    );
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    m.server.image("/logo.png", png(64, 64), "image/png");
    m.rig
        .handle
        .media_refresh(Some(m.url.clone()))
        .await
        .unwrap();
    for _ in 0..500 {
        if m.entry()
            .await
            .unwrap()
            .copy
            .as_ref()
            .is_some_and(|c| c.width == 64)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let wire = serde_json::to_value(m.entry().await.unwrap()).unwrap();
    assert_eq!(
        wire["fields"][0]["onAir"],
        json!({"held":"copy","heldFetchedAt":copy.copy.unwrap().fetched_at,"next":"copy"})
    );
    m.server.image("/logo.png", png(96, 96), "image/png");
    m.rig
        .handle
        .media_refresh(Some(m.url.clone()))
        .await
        .unwrap();
    for _ in 0..500 {
        if m.entry()
            .await
            .unwrap()
            .copy
            .as_ref()
            .is_some_and(|c| c.width == 96)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let wire = serde_json::to_value(m.entry().await.unwrap()).unwrap();
    assert_eq!(
        wire["fields"][0]["onAir"],
        json!({"held":"copy","heldFetchedAt":null,"next":"copy"})
    );
    // Frozen typed changes expose all different held/next delivery forms, without touching air.
    m.rig
        .handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        })
        .await
        .unwrap();
    m.rig
        .handle
        .edit_data(id, "logo", Some(json!("http://localhost/blocked.png")))
        .await
        .unwrap();
    let list = m.rig.handle.media_list().await.unwrap();
    let wire = serde_json::to_value(&list.media[0]).unwrap();
    assert_eq!(wire["fields"][0]["onAir"]["held"], "copy");
    assert_eq!(wire["fields"][0]["onAir"]["next"], "none");
    m.rig
        .handle
        .edit_data(id, "logo", Some(json!("https://missing.test/new.png")))
        .await
        .unwrap();
    let wire = serde_json::to_value(m.rig.handle.media_list().await.unwrap()).unwrap();
    assert_eq!(wire["media"][0]["fields"][0]["onAir"]["held"], "copy");
    assert_eq!(wire["media"][0]["fields"][0]["onAir"]["next"], "web");
}

#[tokio::test(flavor = "multi_thread")]
async fn none_and_web_on_air_holds_are_reported_without_inventing_a_time() {
    let m = MediaRig::start(None).await;
    let id = m
        .rig
        .add(
            "Logo",
            &hash('m'),
            "1",
            1,
            json!({"logo":"http://localhost/blocked.png"}),
        )
        .await;
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    m.rig
        .handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        })
        .await
        .unwrap();
    m.add_logo().await;
    m.wait_state(MediaState::Saved).await;
    m.rig
        .handle
        .edit_data(id, "logo", Some(json!(m.url)))
        .await
        .unwrap();
    let wire = serde_json::to_value(m.entry().await.unwrap()).unwrap();
    assert!(
        wire["fields"].is_array(),
        "media entry must expose image field uses"
    );
    assert!(
        wire["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["item"] == json!(id)
                && f["onAir"] == json!({"held":"none","heldFetchedAt":null,"next":"copy"}))
    );
    let expected = "Team logo: On air it shows no image. The next TAKE shows the saved copy.";
    // Explicit save publishes Health after the definition edit; the edit reply is not a
    // Health publication barrier (the usual autosave publishes asynchronously).
    m.rig.handle.save_now().await.unwrap();
    for _ in 0..500 {
        if m.rig.handle.snapshot().await.unwrap().autosave.state == AutosaveState::Saved {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let health = m.rig.health.snapshot().playout.unwrap();
    assert!(
        health
            .instances
            .iter()
            .any(|i| i.warning.as_deref().is_some_and(|w| w.contains(expected))),
        "{health:?}"
    );
    m.rig
        .handle
        .edit_data(id, "logo", Some(json!("https://missing.test/new.png")))
        .await
        .unwrap();
    let expected =
        "Team logo: On air it shows no image. The next TAKE loads the image from the web.";
    // Explicit save publishes Health after the definition edit; the edit reply is not a
    // Health publication barrier (the usual autosave publishes asynchronously).
    m.rig.handle.save_now().await.unwrap();
    for _ in 0..500 {
        if m.rig.handle.snapshot().await.unwrap().autosave.state == AutosaveState::Saved {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let health = m.rig.health.snapshot().playout.unwrap();
    assert!(
        health
            .instances
            .iter()
            .any(|i| i.warning.as_deref().is_some_and(|w| w.contains(expected))),
        "{health:?}"
    );
    let wire = serde_json::to_value(m.rig.handle.media_list().await.unwrap()).unwrap();
    let entry = wire["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["url"] == "https://missing.test/new.png")
        .unwrap();
    assert_eq!(
        entry["fields"][0]["onAir"],
        json!({"held":"none","heldFetchedAt":null,"next":"web"})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn held_web_addresses_report_web_and_none_next_values() {
    let m = MediaRig::start(None).await;
    let id = m
        .rig
        .add(
            "Logo",
            &hash('m'),
            "1",
            1,
            json!({"logo":"https://missing.test/first.png"}),
        )
        .await;
    m.rig
        .handle
        .take(Selector::Item { item_id: id })
        .await
        .unwrap();
    m.rig.settle().await;
    m.rig
        .handle
        .edit(Edit::SetLiveUpdate {
            item_id: id,
            live_update: false,
        })
        .await
        .unwrap();
    for (next_url, next) in [
        ("https://missing.test/second.png", "web"),
        ("http://localhost/blocked.png", "none"),
    ] {
        m.rig
            .handle
            .edit_data(id, "logo", Some(json!(next_url)))
            .await
            .unwrap();
        let wire = serde_json::to_value(m.rig.handle.media_list().await.unwrap()).unwrap();
        assert_eq!(
            wire["media"][0]["fields"][0]["onAir"],
            json!({"held":"web","heldFetchedAt":null,"next":next})
        );
    }
}

#[test]
fn engine_warning_templates_match_approved_copy() {
    assert_eq!(
        wording::media::NOT_SAVED,
        "{field} isn't saved for offline: if the renderer restarts, it loads the image from the web again."
    );
    assert_eq!(
        wording::media::REFUSED,
        "{field} won't show on air: {reason}"
    );
    assert_eq!(wording::media::REJECTED, wording::media::REFUSED);
    assert_eq!(
        wording::media::LARGE_IMAGE,
        "Large image ({w} × {h}). Images up to 2048 × 2048 use less memory on air."
    );
    assert_eq!(
        wording::media::CHANGED_SINCE_SAVED,
        "This image changed on the website since the show was saved."
    );
    assert_eq!(
        wording::media::APPROVE_ON_PLAYOUT_COMPUTER,
        "Images from devices on your local network can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image."
    );
    for (actual, approved) in [
        (
            wording::media::ADDRESS_NOT_IN_SHOW,
            "No item in this show uses this web address now. Check the field: its address may have just changed.",
        ),
        (
            wording::media::NO_PREVIOUS_IMAGE,
            "There's no other saved image of this web address to switch to. The current one stays in use.",
        ),
        (
            wording::media::PREVIOUS_COPY_MISSING,
            "The other saved image of this web address is no longer on this computer, so noPlayout can't switch to it. The current one stays in use.",
        ),
        (
            wording::media::LAN_HOST_INVALID,
            "noPlayout can't read this device. Write it as name:port or IP address:port, such as stats-pc.local:8080.",
        ),
        (
            wording::media::LAN_HOST_DUPLICATE,
            "This device is already in the list.",
        ),
        (
            wording::media::LAN_HOSTS_TOO_MANY,
            "noPlayout already allows images from 64 devices on your network, the most it keeps. Remove one in ⚙ Settings → General → Images from your network, then try again.",
        ),
        (
            crate::show::limits::TOO_MANY_PINS,
            "This show keeps more than 512 web images, the most a show can.",
        ),
    ] {
        assert_eq!(actual, approved);
    }
}
