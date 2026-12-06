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
    r.manager.add(r.spec("1")).await.unwrap();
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
    r.manager.add(r.spec("1")).await.unwrap();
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
