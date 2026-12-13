//! ADR 0124 (M4-D2): the preview browser's life as the engine drives it, against real
//! supervisors, the real host bus and monitor relay, fake renderer children that run fake pages
//! (`fake-pages` marker) and a fake preview monitor source. No CEF.
use super::*;
use crate::health::{PageKind, StandbyState};
use crate::monitor::PreviewState;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio_tungstenite::tungstenite::Message;

/// Poll `ok` every 50 ms for up to `secs` seconds.
async fn until(secs: u64, mut ok: impl FnMut() -> bool) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    while tokio::time::Instant::now() < deadline {
        if ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    ok()
}

#[tokio::test(flavor = "multi_thread")]
async fn preview_switch_closes_and_reopens_only_the_standby_without_restarting_children() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    fs::write(r.root.join("fake-pages"), "").unwrap();
    r.manager.set_preview_monitors(Some(false));
    r.manager.add(r.spec("1")).await.unwrap();
    // D-056 option A: preview frames flow only while a preview monitor client is connected.
    let _viewer = preview_client(r.port).await;
    assert!(
        until(15, || recovery(&r)
            .is_some_and(|h| h.standby.state == StandbyState::Ready))
        .await
    );
    assert_eq!(
        r.monitor.preview_state("1"),
        Some(PreviewState::UnavailableOff)
    );
    assert!(!r.log().iter().any(|v| v["openPreview"] == true));
    let pids = r
        .log()
        .iter()
        .filter(|v| v.get("role").is_some())
        .filter_map(|v| v["pid"].as_u64())
        .collect::<std::collections::BTreeSet<_>>();
    r.manager.set_preview_monitors(Some(true));
    assert!(until(10, || r.log().iter().any(|v| v["openPreview"] == true)).await);
    assert!(
        until(10, || r.monitor.preview_state("1")
            == Some(PreviewState::Ok))
        .await
    );
    // D-058: automatic is off on every computer, so explicit-on -> automatic closes the preview.
    r.manager.set_preview_monitors(None);
    assert!(until(10, || r.log().iter().any(|v| v["closePreview"] == true)).await);
    assert!(
        until(10, || r.monitor.preview_state("1")
            == Some(PreviewState::UnavailableOff))
        .await
    );
    r.manager.set_preview_monitors(Some(true));
    assert!(
        until(10, || r.monitor.preview_state("1")
            == Some(PreviewState::Ok))
        .await
    );
    r.manager.set_preview_monitors(Some(false));
    assert!(
        until(10, || r
            .log()
            .iter()
            .filter(|v| v["closePreview"] == true)
            .count()
            >= 2)
        .await
    );
    assert_eq!(
        r.monitor.preview_state("1"),
        Some(PreviewState::UnavailableOff)
    );
    assert_eq!(
        PreviewState::UnavailableOff.frame(),
        r#"{"state":"unavailable","reason":"off"}"#
    );
    let log = r.log();
    assert!(
        !renderer_records(&log, "a")
            .iter()
            .any(|v| v["openPreview"] == true || v["closePreview"] == true)
    );
    assert_eq!(
        log.iter()
            .filter(|v| v.get("role").is_some())
            .filter_map(|v| v["pid"].as_u64())
            .collect::<std::collections::BTreeSet<_>>(),
        pids
    );
    r.manager.set_preview_monitors(Some(true));
    assert!(
        until(10, || r.monitor.preview_state("1")
            == Some(PreviewState::Ok))
        .await
    );
    r.stop().await;
}

/// A policy with the Settings switch turned on (the automatic default is off, D-058).
fn previews_on() -> tokio::sync::watch::Receiver<crate::preview_policy::PreviewPolicy> {
    let policy = crate::preview_policy::Policy::default();
    policy.set(Some(true));
    policy.subscribe()
}

/// The `PreviewVisible` records of one renderer slot, in order: `(visible, order)`.
fn visible_records(log: &[Value], slot: &str) -> Vec<(bool, u64)> {
    renderer_records(log, slot)
        .iter()
        .filter_map(|v| Some((v["previewVisible"].as_bool()?, v["order"].as_u64()?)))
        .collect()
}

/// Poll every 10 ms until `ok(log)` holds (or `within`); the time it took.
async fn time_until(within: Duration, r: &Rig, ok: impl Fn(&[Value]) -> bool) -> Option<Duration> {
    let t0 = tokio::time::Instant::now();
    while t0.elapsed() < within {
        if ok(&r.log()) {
            return Some(t0.elapsed());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    ok(&r.log()).then(|| t0.elapsed())
}

/// D-056 option A (ADR 0124 amendment 2026-12-13): the standby's preview follows the relay's
/// viewer count. With no `/ws/monitor/1/preview` client the standby gets `OpenPreview` then
/// `PreviewVisible{false}` (and the relay's preview cell stays empty); a client connecting gives
/// `PreviewVisible{true}` within 300 ms; a client leaving gives `PreviewVisible{false}` no sooner
/// than 2 s and within 2.5 s (the hysteresis covers tab switches and the UI's 1 s reconnect); a
/// reconnect inside those 2 s sends nothing. The active renderer never gets `PreviewVisible`.
#[tokio::test(flavor = "multi_thread")]
async fn preview_visible_follows_the_viewer_count_with_a_two_second_pause() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    fs::write(r.root.join("fake-pages"), "").unwrap();
    r.manager.set_preview_monitors(Some(true));
    r.manager.add(r.spec("1")).await.unwrap();
    // No viewer: OpenPreview, then PreviewVisible{false}, to the standby only.
    assert!(
        time_until(Duration::from_secs(15), &r, |log| {
            visible_records(log, "b").last().is_some_and(|(v, _)| !v)
        })
        .await
        .is_some(),
        "no PreviewVisible{{false}} to the standby within 15 s: {:?}",
        r.log()
    );
    let log = r.log();
    let open = renderer_records(&log, "b")
        .iter()
        .find(|v| v["openPreview"] == true)
        .and_then(|v| v["order"].as_u64())
        .expect("OpenPreview to the standby");
    let (first_visible, first_order) = visible_records(&log, "b")[0];
    assert!(
        first_order > open,
        "PreviewVisible ({first_order}) follows OpenPreview ({open})"
    );
    assert!(
        !first_visible,
        "nobody has watched since the channel started: the first answer is paused"
    );
    assert!(visible_records(&log, "a").is_empty(), "never to the active");
    // Paused: the fake source sends nothing, and the relay has no cached picture. The state is
    // whatever the frames made it: no frame has flowed yet (paused from the start), so it is
    // still `restarting`; the first viewer's first frame turns it `ok` (asserted below).
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        r.monitor
            .subscribe("1", proto::MonitorSource::Preview)
            .unwrap()
            .borrow()
            .is_none(),
        "the relay's preview cell is empty while paused"
    );
    assert_eq!(
        r.monitor.preview_state("1"),
        Some(PreviewState::Restarting),
        "no frame has flowed yet"
    );
    let sent_before = visible_records(&r.log(), "b").len();
    // A viewer connects: resumed at once.
    let mut client = preview_client(r.port).await;
    let resumed = time_until(Duration::from_secs(2), &r, |log| {
        visible_records(log, "b").last().is_some_and(|(v, _)| *v)
    })
    .await
    .expect("PreviewVisible{true} after a viewer connected");
    assert!(
        resumed <= Duration::from_millis(300),
        "resume took {resumed:?} (> 300 ms)"
    );
    assert_eq!(visible_records(&r.log(), "b").len(), sent_before + 1);
    // Frames flow again: the relay says ok and the viewer gets a picture.
    assert!(
        until(5, || r.monitor.preview_state("1") == Some(PreviewState::Ok)).await,
        "{:?}",
        r.monitor.preview_state("1")
    );
    let mut got_frame = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline && !got_frame {
        match tokio::time::timeout(Duration::from_secs(1), client.next()).await {
            Ok(Some(Ok(Message::Binary(_)))) => got_frame = true,
            Ok(Some(Ok(Message::Text(_)))) => {}
            _ => break,
        }
    }
    assert!(got_frame, "no preview frame after the resume");
    // The viewer leaves: paused after 2 s, not before, and within 2.5 s.
    let n = visible_records(&r.log(), "b").len();
    client.close(None).await.unwrap();
    drop(client);
    let paused = time_until(Duration::from_secs(4), &r, |log| {
        let v = visible_records(log, "b");
        v.len() > n && !v.last().unwrap().0
    })
    .await
    .expect("PreviewVisible{false} after the viewer left");
    assert!(
        paused >= Duration::from_secs(2) && paused <= Duration::from_millis(2500),
        "pause after {paused:?} (want 2 s ≤ t ≤ 2.5 s)"
    );
    assert_eq!(
        visible_records(&r.log(), "b").len(),
        n + 1,
        "exactly one pause"
    );
    // A pause is not a restart: the state stays `ok`, and the cached frame is gone, so a viewer
    // arriving now would get the state frame and no picture from before the pause.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(r.monitor.preview_state("1"), Some(PreviewState::Ok));
    assert!(
        r.monitor
            .subscribe("1", proto::MonitorSource::Preview)
            .unwrap()
            .borrow()
            .is_none(),
        "the relay dropped its cached preview frame at the pause"
    );
    // A viewer comes back, leaves, and is back inside 2 s: resume once, then nothing.
    let client = preview_client(r.port).await;
    time_until(Duration::from_secs(2), &r, |log| {
        visible_records(log, "b").last().is_some_and(|(v, _)| *v)
    })
    .await
    .expect("resumed again");
    let n = visible_records(&r.log(), "b").len();
    drop(client);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let client = preview_client(r.port).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(
        visible_records(&r.log(), "b").len(),
        n,
        "a reconnect inside the 2 s hysteresis sends nothing: {:?}",
        visible_records(&r.log(), "b")
    );
    drop(client);
    assert!(
        visible_records(&r.log(), "a").is_empty(),
        "never to the active"
    );
    r.stop().await;
}

/// D-056 option A at a promotion: the replacement standby gets `OpenPreview` then
/// `PreviewVisible` with the current answer (a viewer is connected: `true`), and the promoted
/// renderer gets no `PreviewVisible` once it is active.
#[tokio::test(flavor = "multi_thread")]
async fn promotion_gives_the_replacement_standby_open_preview_and_preview_visible() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    fs::write(r.root.join("fake-pages"), "").unwrap();
    r.manager.set_preview_monitors(Some(true));
    r.manager.add(r.spec("1")).await.unwrap();
    assert!(
        until(15, || recovery(&r)
            .is_some_and(|h| h.standby.state == StandbyState::Ready))
        .await
    );
    let mut client = preview_client(r.port).await;
    assert!(
        time_until(Duration::from_secs(5), &r, |log| {
            visible_records(log, "b").last().is_some_and(|(v, _)| *v)
        })
        .await
        .is_some(),
        "{:?}",
        r.log()
    );
    let standby_pid = r.health.snapshot().channels[0]
        .standby
        .as_ref()
        .and_then(|s| s.pid)
        .unwrap();
    r.manager
        .fault(crate::ctl::Fault::KillRenderer {
            channel: "1".into(),
        })
        .await
        .unwrap();
    // Keep the viewer alive (answer frames) while the replacement standby comes up.
    let watcher = tokio::spawn(async move {
        while let Ok(Some(Ok(m))) =
            tokio::time::timeout(Duration::from_secs(20), client.next()).await
        {
            if matches!(m, Message::Binary(_))
                && client
                    .send(Message::Text(crate::monitor::NEXT.into()))
                    .await
                    .is_err()
            {
                break;
            }
        }
    });
    // The replacement standby (slot a, a new process) gets OpenPreview then PreviewVisible{true}.
    let log = r
        .wait_log(
            "OpenPreview + PreviewVisible to the replacement standby",
            |log| {
                log.iter().any(|v| {
                    v["openPreview"] == true
                        && v["pid"]
                            .as_u64()
                            .is_some_and(|p| p != u64::from(standby_pid))
                }) && log.iter().any(|v| {
                    v["previewVisible"] == true
                        && v["pid"]
                            .as_u64()
                            .is_some_and(|p| p != u64::from(standby_pid))
                })
            },
        )
        .await;
    let replacement: Vec<&Value> = log
        .iter()
        .filter(|v| {
            v["pid"]
                .as_u64()
                .is_some_and(|p| p != u64::from(standby_pid))
                && (v["openPreview"] == true || v["previewVisible"].is_boolean())
        })
        .collect();
    let order = |key: &str| {
        replacement
            .iter()
            .find(|v| v[key].is_boolean())
            .and_then(|v| v["order"].as_u64())
            .unwrap()
    };
    assert!(
        order("openPreview") < order("previewVisible"),
        "OpenPreview before PreviewVisible: {replacement:?}"
    );
    assert_eq!(
        replacement
            .iter()
            .find(|v| v["previewVisible"].is_boolean())
            .map(|v| v["previewVisible"].clone()),
        Some(Value::Bool(true)),
        "the current answer (a viewer is connected)"
    );
    // The promoted renderer: nothing after Role{active}.
    let promoted: Vec<&Value> = log
        .iter()
        .filter(|v| v["pid"].as_u64() == Some(u64::from(standby_pid)))
        .collect();
    let role = promoted
        .iter()
        .find(|v| v["roleActive"] == true)
        .and_then(|v| v["order"].as_u64())
        .expect("Role{active} to the promoted standby");
    assert!(
        promoted
            .iter()
            .filter(|v| v["previewVisible"].is_boolean())
            .all(|v| v["order"].as_u64().unwrap() < role),
        "PreviewVisible to the active: {promoted:?}"
    );
    // The original active never got one either.
    assert!(
        !renderer_records(&log, "a")
            .iter()
            .filter(|v| v["previewVisible"].is_boolean())
            .any(|v| v["pid"].as_u64() != Some(u64::from(standby_pid))
                && renderer_records(&log, "a")
                    .iter()
                    .any(|c| c["pid"] == v["pid"] && c["active"] == true)),
        "{log:?}"
    );
    watcher.abort();
    r.stop().await;
}

/// D-056 option A with previews off (D-058 default): no `OpenPreview`, no `PreviewVisible`,
/// however many preview clients connect.
#[tokio::test(flavor = "multi_thread")]
async fn previews_off_sends_no_preview_visible() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    fs::write(r.root.join("fake-pages"), "").unwrap();
    r.manager.set_preview_monitors(Some(false));
    r.manager.add(r.spec("1")).await.unwrap();
    assert!(
        until(15, || recovery(&r)
            .is_some_and(|h| h.standby.state == StandbyState::Ready))
        .await
    );
    let _client = preview_client(r.port).await;
    assert!(
        until(2, || r.monitor.preview_viewers("1") == Some(1)).await,
        "the relay counts the viewer even with previews off: {:?}",
        r.monitor.preview_viewers("1")
    );
    tokio::time::sleep(Duration::from_secs(3)).await;
    let log = r.log();
    assert!(
        !log.iter()
            .any(|v| v["openPreview"] == true || v["previewVisible"].is_boolean()),
        "previews off: nothing is sent: {log:?}"
    );
    assert_eq!(
        r.monitor.preview_state("1"),
        Some(PreviewState::UnavailableOff)
    );
    r.stop().await;
}

fn renderer_records<'a>(log: &'a [Value], slot: &str) -> Vec<&'a Value> {
    let pids: Vec<u64> = log
        .iter()
        .filter(|v| {
            v["role"] == "renderer"
                && v["args"]
                    .as_str()
                    .is_some_and(|a| a.contains(&format!("--slot {slot}")))
        })
        .filter_map(|v| v["pid"].as_u64())
        .collect();
    log.iter()
        .filter(|v| v["pid"].as_u64().is_some_and(|p| pids.contains(&p)))
        .collect()
}

fn recovery(r: &Rig) -> Option<crate::health::RecoveryHealth> {
    r.health
        .snapshot()
        .channels
        .into_iter()
        .find(|c| c.id == "1")
        .and_then(|c| c.recovery)
}

/// The preview monitor's text frames as a `/ws/monitor/1/preview` client sees them.
async fn preview_client(
    port: u16,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let (ws, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws/monitor/1/preview?token=rig"
    ))
    .await
    .unwrap();
    ws
}

/// Decision 1–3: `Configure` carries `preview_url` to the standby only; `OpenPreview` follows
/// the standby page's `Synced`; preview frames turn the monitor state to `ok`; Health's Recovery
/// block reports the standby `ready`, every CEF page's lag and each instance's journal length.
#[tokio::test(flavor = "multi_thread")]
async fn preview_url_reaches_the_standby_only_and_opens_once_its_page_is_synced() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    fs::write(r.root.join("fake-pages"), "").unwrap();
    // The Settings switch turned on: the automatic default is off everywhere (D-058).
    r.manager.set_preview_monitors(Some(true));
    r.manager.add(r.spec("1")).await.unwrap();
    // D-056 option A: preview frames flow only while a preview monitor client is connected.
    let _viewer = preview_client(r.port).await;
    assert!(
        until(15, || r.log().iter().any(|v| v["openPreview"] == true)).await,
        "no OpenPreview within 15 s: {:?}",
        r.log()
    );
    let log = r
        .wait_log("Configure for both renderer slots", |log| {
            ["a", "b"].iter().all(|slot| {
                renderer_records(log, slot)
                    .iter()
                    .any(|v| v.get("inc").is_some())
            })
        })
        .await;
    let active: Vec<_> = renderer_records(&log, "a");
    let standby: Vec<_> = renderer_records(&log, "b");
    let configure = |recs: &[&Value]| {
        recs.iter()
            .find(|v| v.get("inc").is_some())
            .cloned()
            .cloned()
    };
    let a_cfg = configure(&active).expect("active Configure");
    let b_cfg = configure(&standby).expect("standby Configure");
    assert_eq!(
        (a_cfg["active"].clone(), a_cfg["previewUrl"].clone()),
        (Value::Bool(true), Value::Null)
    );
    assert_eq!(b_cfg["active"], false);
    assert_eq!(
        b_cfg["previewUrl"],
        format!("http://127.0.0.1:{}/out/1/preview", r.port),
        "the standby's Configure names the private renderer origin's preview page"
    );
    assert!(
        standby.iter().any(|v| v["openPreview"] == true),
        "OpenPreview went to the standby"
    );
    assert!(
        !active.iter().any(|v| v["openPreview"] == true),
        "the active renderer is never asked for a preview"
    );
    // The fake preview source sends frames under credits: the relay says `ok`.
    assert!(
        until(10, || r.monitor.preview_state("1")
            == Some(PreviewState::Ok))
        .await,
        "preview state {:?}",
        r.monitor.preview_state("1")
    );
    // Health Recovery block (decision 5).
    assert!(
        until(10, || recovery(&r)
            .is_some_and(|h| h.standby.state == StandbyState::Ready))
        .await,
        "standby never ready: {:?}",
        recovery(&r)
    );
    let ch = r.bus.channel("1").unwrap();
    use crate::hostbus::state::{Command, Target};
    ch.command(Command::Load {
        layer: 1,
        graphic_url: "/g".into(),
        data: None,
        cued: false,
    })
    .await
    .unwrap();
    ch.command(Command::Update {
        target: Target::Layer(1),
        data: serde_json::json!({"score": 1}),
        skip_animation: true,
    })
    .await
    .unwrap();
    let before = ch.inspect().await.unwrap().instances[0].journal_len;
    ch.command(Command::Update {
        target: Target::Layer(1),
        data: serde_json::json!({"score": 2}),
        skip_animation: true,
    })
    .await
    .unwrap();
    assert!(
        until(5, || recovery(&r).is_some_and(|h| h.instances.iter().any(
            |i| i.layer == 1 && !i.cued && i.journal_len == before + 1
        )))
        .await,
        "journal length not in Health: {:?}",
        recovery(&r)
    );
    let h = recovery(&r).unwrap();
    let kinds: Vec<PageKind> = h.pages.iter().map(|p| p.page).collect();
    for kind in [
        PageKind::ProgramActive,
        PageKind::ProgramStandby,
        PageKind::Preview,
    ] {
        assert!(kinds.contains(&kind), "{kinds:?} lacks {kind:?}");
    }
    assert!(
        until(5, || recovery(&r).is_some_and(|h| h.pages.iter().all(
            |p| p.behind_seq == 0 && p.since_last_ms < 1000 && p.lag_ms.is_some()
        )))
        .await,
        "pages lag: {:?}",
        recovery(&r).map(|h| h.pages)
    );
    let json = serde_json::to_value(&h).unwrap();
    assert!(json["standby"]["state"].is_string());
    assert_eq!(json["standby"]["eligibility"], "exact");
    assert!(
        json["instances"][0]["journalLen"].is_u64(),
        "camelCase names: {json}"
    );
    assert!(
        json["pages"][0]["sinceLastMs"].is_u64(),
        "camelCase names: {json}"
    );
    r.stop().await;
}

/// Decision 3: at a warm promotion the engine sends `ClosePreview` before `Role{active}`; the
/// preview monitor client sees `ok` → `restarting` → `ok` as the replacement standby's preview
/// comes up; Health's standby goes `rebuilding` and back to `ready`.
#[tokio::test(flavor = "multi_thread")]
async fn promotion_closes_the_preview_before_role_active_and_the_replacement_reopens_it() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    fs::write(r.root.join("fake-pages"), "").unwrap();
    // The Settings switch turned on: the automatic default is off everywhere (D-058).
    r.manager.set_preview_monitors(Some(true));
    r.manager.add(r.spec("1")).await.unwrap();
    // D-056 option A: preview frames flow only while a preview monitor client is connected
    // (this one stays for the whole test; `client` below is the one whose frames are checked).
    let _viewer = preview_client(r.port).await;
    assert!(
        until(15, || r.monitor.preview_state("1")
            == Some(PreviewState::Ok))
        .await
    );
    assert!(
        until(10, || recovery(&r)
            .is_some_and(|h| h.standby.state == StandbyState::Ready))
        .await
    );
    let mut client = preview_client(r.port).await;
    let mut states: Vec<String> = Vec::new();
    // The current state first (`ok`), then the first frame in flight.
    let first = tokio::time::timeout(Duration::from_secs(5), client.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(first, Message::Text(PreviewState::Ok.frame().into()));
    let standby_pid = r.health.snapshot().channels[0]
        .standby
        .as_ref()
        .and_then(|s| s.pid)
        .unwrap();
    r.manager
        .fault(crate::ctl::Fault::KillRenderer {
            channel: "1".into(),
        })
        .await
        .unwrap();
    let promoted = |r: &Rig| {
        r.health.snapshot().channels[0]
            .supervisor
            .as_ref()
            .is_some_and(|s| s["promotions"] == 1 && s["records"][0]["path"] == "warm")
    };
    assert!(
        until(15, || promoted(&r)).await,
        "no warm promotion: {:?}",
        r.health.snapshot().channels[0].supervisor
    );
    // Collect the client's text frames while the replacement standby comes up.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    let back = ["restarting".to_owned(), "ok".to_owned()];
    // Which replacement standby had been asked for a preview when each `ok` arrived: the
    // promoted renderer's in-flight frame (the fake sends one after ClosePreview) must not be
    // what turned the state back to `ok` (R-D2 #2).
    let mut ok_after_replacement_open = Vec::new();
    while tokio::time::Instant::now() < deadline && !states.ends_with(&back) {
        match tokio::time::timeout(Duration::from_millis(500), client.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                let state = v["state"].as_str().unwrap().to_owned();
                if state == "ok" {
                    ok_after_replacement_open.push(r.log().iter().any(|v| {
                        v["openPreview"] == true
                            && v["pid"]
                                .as_u64()
                                .is_some_and(|p| p != u64::from(standby_pid))
                    }));
                }
                states.push(state);
            }
            Ok(Some(Ok(Message::Binary(_)))) => {
                client
                    .send(Message::Text(crate::monitor::NEXT.into()))
                    .await
                    .unwrap();
            }
            Ok(_) => break,
            Err(_) => {}
        }
    }
    assert_eq!(
        states,
        vec!["restarting", "ok"],
        "the client sees the preview restart and come back"
    );
    assert_eq!(
        ok_after_replacement_open,
        vec![true],
        "`ok` came from the replacement standby's preview, not the promoted renderer's last frame"
    );
    let log = r
        .wait_log(
            "ClosePreview and Role{active} for the promoted renderer",
            |log| {
                ["closePreview", "roleActive"].iter().all(|key| {
                    log.iter().any(|v| {
                        v["pid"].as_u64() == Some(u64::from(standby_pid)) && v[*key] == true
                    })
                })
            },
        )
        .await;
    let promoted_recs: Vec<&Value> = log
        .iter()
        .filter(|v| v["pid"].as_u64() == Some(u64::from(standby_pid)))
        .collect();
    let order = |key: &str, want: Value| {
        promoted_recs
            .iter()
            .find(|v| v[key] == want)
            .and_then(|v| v["order"].as_u64())
    };
    let close =
        order("closePreview", Value::Bool(true)).expect("ClosePreview to the promoted standby");
    let role =
        order("roleActive", Value::Bool(true)).expect("Role{active} to the promoted standby");
    assert!(
        close < role,
        "ClosePreview ({close}) must precede Role{{active}} ({role})"
    );
    // The replacement standby (a new process) is asked for its own preview.
    let opened_pids: Vec<u64> = log
        .iter()
        .filter(|v| v["openPreview"] == true)
        .filter_map(|v| v["pid"].as_u64())
        .collect();
    assert!(
        opened_pids.iter().any(|p| *p != u64::from(standby_pid)),
        "replacement standby never opened a preview: {opened_pids:?}"
    );
    assert!(
        until(10, || recovery(&r)
            .is_some_and(|h| h.standby.state == StandbyState::Ready))
        .await
    );
    let h = recovery(&r).unwrap();
    let active_inc =
        r.health.snapshot().channels[0].supervisor.as_ref().unwrap()["activeInc"].as_u64();
    assert!(
        h.pages
            .iter()
            .any(|p| p.page == PageKind::ProgramActive && p.inc == active_inc),
        "{:?}",
        h.pages
    );
    r.stop().await;
}

/// R-D2 #7: a failed standby launch reads `failed` with its attempt count until a launch
/// succeeds, however many heartbeats retry it in between; then the count resets.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_standby_launch_is_reported_failed_until_one_succeeds() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    r.bus.add_channel("1");
    r.monitor.add_channel("1");
    r.health.add_channel(crate::outputs::ChannelOutputs::new(
        "1",
        proto::Format::HD1080P5994,
        r.spec("1").output,
    ));
    let health = r.health.channel_scope("1");
    fs::write(r.root.join("fail-standby"), "").unwrap();
    let mut sup = Supervisor::new(
        supervisor::Env {
            channel: "1".into(),
            run: crate::new_token(),
            port: r.port,
            data: r.root.clone(),
            format: proto::Format::HD1080P5994,
            mode: proto::DriveMode::A,
            epoch_mono_ns: noplayout_frames::clock::mono_ns(),
            bus: r.bus.clone(),
            rings: noplayout_frames::shm::Registry::new(r.root.join("rings.txt")),
            output: None,
            output_config: r.spec("1").output,
            renderer_exe: r.root.join("renderer"),
            monitor: None,
            hub: Some(r.monitor.clone()),
            preview: previews_on(),
        },
        health,
        None,
    );
    sup.start().await.unwrap();
    // Drive the supervisor until the standby launch has failed at least twice.
    let until = tokio::time::Instant::now() + Duration::from_secs(10);
    let failures = |r: &Rig| recovery(r).map(|h| (h.standby.state, h.standby.launch_failures));
    while tokio::time::Instant::now() < until
        && !matches!(failures(&r), Some((StandbyState::Failed, n)) if n >= 2)
    {
        let wake = sup.wait().await;
        sup.handle(wake).await;
    }
    let (state, n) = failures(&r).unwrap();
    assert_eq!(state, StandbyState::Failed);
    assert!(n >= 2, "attempt count: {n}");
    // Let the launch succeed: the state leaves `failed` and the count resets.
    fs::remove_file(r.root.join("fail-standby")).unwrap();
    let until = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < until
        && !matches!(failures(&r), Some((s, 0)) if s != StandbyState::Failed)
    {
        let wake = sup.wait().await;
        sup.handle(wake).await;
    }
    let (state, n) = failures(&r).unwrap();
    assert_ne!(state, StandbyState::Failed);
    assert_eq!(n, 0);
    sup.shutdown().await;
    r.stop().await;
}

/// Decision 3, "no standby": `NOPLAYOUT_STANDBY=0` leaves the preview `unavailable` and Health's
/// standby `off`; a renderer configured active never carries a preview URL.
#[tokio::test(flavor = "multi_thread")]
async fn no_standby_means_the_preview_is_unavailable_and_health_says_off() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    r.bus.add_channel("1");
    r.monitor.add_channel("1");
    r.health.add_channel(crate::outputs::ChannelOutputs::new(
        "1",
        proto::Format::HD1080P5994,
        r.spec("1").output,
    ));
    let health = r.health.channel_scope("1");
    let mut sup = Supervisor::with_standby(
        supervisor::Env {
            channel: "1".into(),
            run: crate::new_token(),
            port: r.port,
            data: r.root.clone(),
            format: proto::Format::HD1080P5994,
            mode: proto::DriveMode::A,
            epoch_mono_ns: noplayout_frames::clock::mono_ns(),
            bus: r.bus.clone(),
            rings: noplayout_frames::shm::Registry::new(r.root.join("rings.txt")),
            output: None,
            output_config: r.spec("1").output,
            renderer_exe: r.root.join("renderer"),
            monitor: None,
            hub: Some(r.monitor.clone()),
            preview: previews_on(),
        },
        health,
        None,
        false,
    );
    sup.start().await.unwrap();
    assert_eq!(
        r.monitor.preview_state("1"),
        Some(PreviewState::Unavailable)
    );
    let h = recovery(&r).expect("recovery published at start");
    assert_eq!(h.standby.state, StandbyState::Off);
    assert_eq!(
        h.standby.eligibility,
        crate::recovery::StandbyEligibility::NotReady
    );
    let cfg = r
        .wait_log(
            "Configure for the active renderer without a standby",
            |log| log.iter().any(|v| v.get("inc").is_some()),
        )
        .await
        .into_iter()
        .find(|v| v.get("inc").is_some())
        .unwrap();
    assert_eq!(
        (cfg["active"].clone(), cfg["previewUrl"].clone()),
        (Value::Bool(true), Value::Null)
    );
    sup.shutdown().await;
    r.stop().await;
}

/// GAP-H1…H7 (ADR 0137 §6) from the fake-renderer rig: the Recovery block's structured copies,
/// counters and last failover / recovery (warm, then cold through the loop guard with
/// `restoring` while the fresh renderer launches), per-child `memoryMb`, the output's
/// `lastRestart` after a K6 recycle, and the engine's Events ring.
#[tokio::test(flavor = "multi_thread")]
async fn health_recovery_counters_copies_memory_restart_and_events_from_the_rig() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    fs::write(r.root.join("fake-pages"), "").unwrap();
    r.manager.add(r.spec("1")).await.unwrap();
    assert!(
        until(15, || recovery(&r)
            .is_some_and(|h| h.standby.state == StandbyState::Ready))
        .await,
        "{:?}",
        recovery(&r)
    );
    let channel = |r: &Rig| r.health.snapshot().channels[0].clone();
    let h = recovery(&r).unwrap();
    assert!(!h.restoring && !h.cant_draw);
    assert_eq!((h.restarts, h.failovers, h.tries), (0, 0, 0));
    assert!(h.last_failover.is_none() && h.last_recovered.is_none());
    assert!(h.standby.inexact.is_empty());
    // GAP-H3: a live instance has a live copy in both renderers' pages.
    let ch = r.bus.channel("1").unwrap();
    ch.command(crate::hostbus::state::Command::Load {
        layer: 1,
        graphic_url: "/g".into(),
        data: None,
        cued: false,
    })
    .await
    .unwrap();
    assert!(
        until(10, || recovery(&r).is_some_and(|h| h.instances.iter().any(
            |i| {
                i.layer == 1
                    && i.copy_on_air
                        .as_ref()
                        .is_some_and(|c| c.fidelity == crate::health::CopyFidelity::Live)
                    && i.copy_in_standby
                        .as_ref()
                        .is_some_and(|c| c.fidelity == crate::health::CopyFidelity::Live)
                    && i.quarantined.is_none()
            }
        )))
        .await,
        "{:?}",
        recovery(&r).map(|h| h.instances)
    );
    // GAP-H6: resident memory of all three children, within a second or two.
    assert!(
        until(5, || {
            let c = channel(&r);
            c.renderer
                .as_ref()
                .is_some_and(|h| h.memory_mb.is_some_and(|mb| mb > 0))
                && c.standby
                    .as_ref()
                    .is_some_and(|h| h.memory_mb.is_some_and(|mb| mb > 0))
                && c.output
                    .as_ref()
                    .is_some_and(|h| h.memory_mb.is_some_and(|mb| mb > 0))
        })
        .await,
        "{:?}",
        channel(&r)
    );
    let json = serde_json::to_value(channel(&r)).unwrap();
    assert!(json["renderer"]["memoryMb"].is_u64(), "{json}");
    assert_eq!(
        json["recovery"]["instances"][0]["copyOnAir"]["fidelity"],
        "live"
    );
    assert_eq!(json["recovery"]["restoring"], false);
    assert_eq!(json["recovery"]["cantDraw"], false);

    // GAP-H1 warm: kill the active; the standby is promoted.
    let before = crate::outputs::utc_ms();
    r.manager
        .fault(crate::ctl::Fault::KillRenderer {
            channel: "1".into(),
        })
        .await
        .unwrap();
    assert!(
        until(15, || recovery(&r).is_some_and(|h| h.failovers == 1)).await,
        "{:?}",
        recovery(&r)
    );
    let h = recovery(&r).unwrap();
    assert_eq!((h.restarts, h.failovers), (1, 1));
    let f = h.last_failover.clone().expect("last failover");
    assert_eq!(f.kind, crate::health::FailoverKind::Warm);
    assert!(
        f.at_utc_ms >= before && f.at_utc_ms <= crate::outputs::utc_ms(),
        "{f:?}"
    );
    assert!(!f.reason.is_empty());
    assert!(f.duration_ms.is_some());
    let recovered = h.last_recovered.clone().expect("recovered at");
    assert!(recovered.at_utc_ms >= f.at_utc_ms);
    assert!(!h.restoring);
    let events = r.health.snapshot().events;
    assert!(
        events
            .iter()
            .any(|e| e.tone == crate::health::EventTone::Warn
                && e.text.starts_with("Channel 1 renderer restarted (")
                && e.text.ends_with("); graphics restored")),
        "{events:?}"
    );

    // GAP-H1 cold (the loop guard: a repeat inside 10 s goes cold with a back-off): the fresh
    // renderer launches while Health says `restoring`; then recovered, with `tries` 1.
    r.manager
        .fault(crate::ctl::Fault::KillRenderer {
            channel: "1".into(),
        })
        .await
        .unwrap();
    assert!(
        until(15, || recovery(&r).is_some_and(|h| h.restoring
            && h.last_failover.as_ref().is_some_and(
                |f| f.kind == crate::health::FailoverKind::Cold
            )))
        .await,
        "{:?}",
        recovery(&r)
    );
    let h = recovery(&r).unwrap();
    // The cold restart counts once the fresh renderer launches; the failover count is warm only.
    assert_eq!((h.restarts, h.failovers, h.tries), (1, 1, 1));
    assert!(!h.cant_draw);
    let cold_at = h.last_failover.clone().unwrap().at_utc_ms;
    assert!(
        until(20, || recovery(&r).is_some_and(|h| !h.restoring
            && h.last_recovered
                .as_ref()
                .is_some_and(|x| x.at_utc_ms >= cold_at)))
        .await,
        "{:?}",
        recovery(&r)
    );
    let h = recovery(&r).unwrap();
    assert_eq!((h.restarts, h.failovers), (2, 1), "{h:?}");
    let events = r.health.snapshot().events;
    assert!(
        events.iter().any(|e| e.text.contains("restoring graphics")),
        "{events:?}"
    );
    assert!(
        events.iter().any(|e| e.tone == crate::health::EventTone::Ok
            && e.text == "Channel 1 recovered. Graphics are back on their last step."),
        "{events:?}"
    );

    // GAP-H4: a K6 recycle stamps the output's lastRestart and an Events line.
    r.manager
        .fault(crate::ctl::Fault::KillOutput {
            channel: "1".into(),
        })
        .await
        .unwrap();
    assert!(
        until(15, || channel(&r)
            .output
            .as_ref()
            .is_some_and(|o| o.last_restart.is_some()))
        .await,
        "{:?}",
        channel(&r).output
    );
    let restart = channel(&r).output.unwrap().last_restart.unwrap();
    assert_eq!(restart.reason, "the output process exited");
    assert!(restart.at_utc_ms >= cold_at);
    let json = serde_json::to_value(channel(&r)).unwrap();
    assert!(json["output"]["lastRestart"]["atUtcMs"].is_u64(), "{json}");
    let events = r.health.snapshot().events;
    assert!(
        events
            .iter()
            .any(|e| e.text == "Channel 1: NDI output restarted (the output process exited)"),
        "{events:?}"
    );
    // The ring is in the health document, oldest first, camelCase.
    let json = serde_json::to_value(r.health.snapshot()).unwrap();
    assert!(
        json["events"].as_array().is_some_and(|a| a.len() >= 4),
        "{json}"
    );
    assert!(json["events"][0]["atUtcMs"].is_u64());
    assert_eq!(json["remote"]["eventClients"], 0);
    r.stop().await;
}
