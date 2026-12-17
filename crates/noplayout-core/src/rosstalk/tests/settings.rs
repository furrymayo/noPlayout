//! ADR 0127 §8: the real listener inside the settings transaction (`EngineResources`, real
//! `SettingsStore` over `FaultFs`): enable, port change (new port bound before the old one
//! closes), port in use (plain message, old listener keeps running), undo when the commit
//! write fails, scope-only change, and Health through it all.

use crate::health::HealthState;
use crate::rosstalk::RossTalkListener;
use crate::settings::fs::{FaultFs, Op, SettingsFs, atomic_write};
use crate::settings::*;
use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

/// Channel operations that always succeed (the listener is what is under test).
#[derive(Default)]
struct NoChannels(BTreeMap<String, crate::channelspec::ChannelSpec>);
impl ChannelOps for NoChannels {
    fn snapshot(&self) -> BTreeMap<String, crate::channelspec::ChannelSpec> {
        self.0.clone()
    }
    fn onair_count(&self, _: &str) -> usize {
        0
    }
    fn hold(&mut self, _: &str) {}
    fn release(&mut self, _: &str) {}
    async fn add(&mut self, s: crate::channelspec::ChannelSpec) -> Result<(), String> {
        self.0.insert(s.id.clone(), s);
        Ok(())
    }
    async fn remove(&mut self, id: &str) -> Result<(), String> {
        self.0.remove(id);
        Ok(())
    }
    async fn reconfigure_output(
        &mut self,
        s: crate::channelspec::ChannelSpec,
    ) -> Result<(), String> {
        self.0.insert(s.id.clone(), s);
        Ok(())
    }
    async fn restart(&mut self, s: crate::channelspec::ChannelSpec) -> Result<(), String> {
        self.0.insert(s.id.clone(), s);
        Ok(())
    }
}

fn reserved() -> u16 {
    crate::test_ports::reserve_rosstalk(Scope::Localhost)
}

/// TCP connects and UDP is bound if either probe fails: Windows lets a loopback UDP bind
/// coexist with a wildcard listener, so probe both loopback and wildcard addresses.
async fn listening(port: u16) -> bool {
    let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .is_ok();
    let udp_loopback = UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).await.is_err();
    let udp_wildcard = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))
        .await
        .is_err();
    tcp && (udp_loopback || udp_wildcard)
}

async fn open(fs: &FaultFs, doc: &Settings) -> (SettingsHandle, HealthState) {
    let health = HealthState::new();
    let (http, publisher) = crate::http::RebindableServer::new();
    let listener = RossTalkListener::new(health.clone(), Arc::new(OnceLock::new()));
    let resources = EngineResources::new(http, NoChannels::default(), listener);
    let (h, _) = SettingsStore::open(PathBuf::from("profile"), Arc::new(fs.clone()), resources)
        .await
        .unwrap();
    publisher.set_router(routes(h.clone()));
    let _ = doc;
    (h, health)
}

async fn fixture() -> (FaultFs, Settings) {
    fixture_for(Scope::Localhost).await
}

/// `rosstalk_scope`: the scope the RossTalk port is first bound under; both ports are held
/// from port 0 until the store's listeners take them over (`crate::test_ports`).
async fn fixture_for(rosstalk_scope: Scope) -> (FaultFs, Settings) {
    let fs = FaultFs::default();
    fs.mkdir(Path::new("profile")).unwrap();
    let mut doc = Settings::default();
    doc.server.port = crate::test_ports::reserve_http(Scope::Localhost);
    doc.server.scope = Scope::Localhost;
    doc.rosstalk.port = crate::test_ports::reserve_rosstalk(rosstalk_scope);
    atomic_write(
        &fs,
        Path::new("profile/settings.json"),
        &serde_json::to_vec_pretty(&doc).unwrap(),
    )
    .unwrap();
    (fs, doc)
}

fn rosstalk_health(health: &HealthState) -> crate::health::RossTalkHealth {
    health.snapshot().rosstalk.expect("rosstalk block present")
}

#[tokio::test]
async fn enable_port_change_and_disable_through_the_transaction_with_health() {
    let (fs, doc) = fixture().await;
    let (h, health) = open(&fs, &doc).await;
    // Off by default (D-010): the block is present and off.
    let hb = rosstalk_health(&health);
    assert_eq!(
        (hb.enabled, hb.port, hb.state.as_str()),
        (false, doc.rosstalk.port, "off")
    );
    assert!(!listening(doc.rosstalk.port).await);
    // Enable.
    let rev = h.snapshot().rev;
    let mut on = doc.clone();
    on.rosstalk.enabled = true;
    h.put(rev, serde_json::to_value(&on).unwrap(), false)
        .await
        .unwrap();
    assert!(listening(on.rosstalk.port).await);
    let hb = rosstalk_health(&health);
    assert_eq!(
        (hb.enabled, hb.port, hb.state.as_str()),
        (true, on.rosstalk.port, "listening")
    );
    // Port change: the new port listens, the old one closes after the commit.
    let rev = h.snapshot().rev;
    let mut moved = on.clone();
    moved.rosstalk.port = reserved();
    h.put(rev, serde_json::to_value(&moved).unwrap(), false)
        .await
        .unwrap();
    assert!(listening(moved.rosstalk.port).await);
    for _ in 0..100 {
        if !listening(on.rosstalk.port).await {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(!listening(on.rosstalk.port).await, "old port released");
    assert_eq!(rosstalk_health(&health).port, moved.rosstalk.port);
    // An unrelated edit plans no RossTalk step and leaves the sockets alone.
    let rev = h.snapshot().rev;
    let mut unrelated = moved.clone();
    unrelated.ui.clock24h = !unrelated.ui.clock24h;
    h.put(rev, serde_json::to_value(&unrelated).unwrap(), false)
        .await
        .unwrap();
    assert!(listening(moved.rosstalk.port).await);
    // Disable.
    let rev = h.snapshot().rev;
    let mut off = unrelated.clone();
    off.rosstalk.enabled = false;
    h.put(rev, serde_json::to_value(&off).unwrap(), false)
        .await
        .unwrap();
    for _ in 0..100 {
        if !listening(moved.rosstalk.port).await {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(!listening(moved.rosstalk.port).await);
    assert_eq!(rosstalk_health(&health).state, "off");
    h.close().await;
}

#[tokio::test]
async fn a_port_in_use_fails_the_apply_with_plain_words_and_the_old_listener_keeps_running() {
    let (fs, doc) = fixture().await;
    let (h, health) = open(&fs, &doc).await;
    let rev = h.snapshot().rev;
    let mut on = doc.clone();
    on.rosstalk.enabled = true;
    h.put(rev, serde_json::to_value(&on).unwrap(), false)
        .await
        .unwrap();
    let rev = h.snapshot().rev;
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let taken_port = taken.local_addr().unwrap().port();
    let mut clash = on.clone();
    clash.rosstalk.port = taken_port;
    let error = h
        .put(rev, serde_json::to_value(&clash).unwrap(), false)
        .await
        .unwrap_err();
    assert_eq!(error.status, 503);
    assert!(
        error
            .detail
            .contains("Failed at: RossTalk, starting the listener.")
            && error
                .detail
                .contains(&format!("Port {taken_port} is in use by another program.")),
        "{}",
        error.detail
    );
    assert!(
        listening(on.rosstalk.port).await,
        "old listener still serving"
    );
    let snapshot = h.snapshot();
    assert_eq!((snapshot.document, snapshot.rev), (on.clone(), rev));
    let hb = rosstalk_health(&health);
    assert_eq!(
        (hb.port, hb.state.as_str()),
        (on.rosstalk.port, "listening")
    );
    assert!(h.degraded().is_empty());
    // The UDP half taken alone also refuses, and leaves no TCP listener behind.
    let udp_port = reserved();
    let udp = crate::test_ports::lend_udp((Ipv4Addr::LOCALHOST, udp_port).into());
    clash.rosstalk.port = udp_port;
    let error = h
        .put(rev, serde_json::to_value(&clash).unwrap(), false)
        .await
        .unwrap_err();
    assert_eq!(error.status, 503);
    assert!(
        TcpStream::connect((Ipv4Addr::LOCALHOST, udp_port))
            .await
            .is_err()
    );
    drop(udp);
    assert!(listening(on.rosstalk.port).await);
    h.close().await;
}

/// Review R-R finding 4: a failed enable while the running configuration is "off" leaves
/// Health "off" (settings still say off; nothing would re-plan a `failed`). `failed` is kept
/// for the startup fallback only (the test below).
#[tokio::test]
async fn a_failed_enable_from_off_leaves_health_off_not_failed() {
    let (fs, doc) = fixture().await;
    let (h, health) = open(&fs, &doc).await;
    let taken = crate::test_ports::lend_tcp((Ipv4Addr::LOCALHOST, doc.rosstalk.port).into());
    let rev = h.snapshot().rev;
    let mut on = doc.clone();
    on.rosstalk.enabled = true;
    let error = h
        .put(rev, serde_json::to_value(&on).unwrap(), false)
        .await
        .unwrap_err();
    assert_eq!(error.status, 503);
    let hb = rosstalk_health(&health);
    assert_eq!(
        (hb.enabled, hb.state.as_str(), hb.reason),
        (false, "off", None)
    );
    assert!(!h.snapshot().document.rosstalk.enabled);
    // The same document applies once the port is free: the step is planned again. The port
    // goes back to the reservation, which the listener takes over (no free-port gap).
    crate::test_ports::restore_tcp(taken);
    h.put(rev, serde_json::to_value(&on).unwrap(), false)
        .await
        .unwrap();
    assert!(listening(on.rosstalk.port).await);
    assert_eq!(rosstalk_health(&health).state, "listening");
    h.close().await;
}

#[tokio::test]
async fn startup_with_the_port_taken_reports_failed_and_a_later_free_port_recovers() {
    let (fs, mut doc) = fixture().await;
    // Last-good (RossTalk off) is where startup falls back to; the saved file wants the
    // taken port.
    atomic_write(
        &fs,
        Path::new("profile/settings.last-good.json"),
        &serde_json::to_vec_pretty(&doc).unwrap(),
    )
    .unwrap();
    doc.rosstalk.enabled = true;
    let taken = crate::test_ports::lend_tcp((Ipv4Addr::LOCALHOST, doc.rosstalk.port).into());
    atomic_write(
        &fs,
        Path::new("profile/settings.json"),
        &serde_json::to_vec_pretty(&doc).unwrap(),
    )
    .unwrap();
    let (h, health) = open(&fs, &doc).await;
    // The store kept the operator's file and ran last-good (RossTalk off); the block says
    // why nothing listens, with the saved document's intent visible in the settings status.
    assert_eq!(h.snapshot().status.loaded_from, LoadedFrom::LastGood);
    assert!(!h.snapshot().document.rosstalk.enabled);
    let hb = rosstalk_health(&health);
    assert_eq!((hb.enabled, hb.state.as_str()), (false, "failed"));
    assert_eq!(
        hb.reason.as_deref(),
        Some(format!("Port {} is in use by another program.", doc.rosstalk.port).as_str())
    );
    let reason = hb.reason.as_deref().unwrap();
    let events = health.snapshot().events;
    assert!(
        events
            .iter()
            .any(|e| e.text == reason && e.tone == crate::health::EventTone::Error),
        "startup conflict must be in the engine ring, not only the UI's fallback ring: {events:?}"
    );
    drop(taken);
    let rev = h.snapshot().rev;
    let mut moved = h.snapshot().document;
    moved.rosstalk.enabled = true;
    moved.rosstalk.port = reserved();
    h.put(rev, serde_json::to_value(&moved).unwrap(), false)
        .await
        .unwrap();
    assert!(listening(moved.rosstalk.port).await);
    let hb = rosstalk_health(&health);
    assert_eq!((hb.state.as_str(), hb.reason), ("listening", None));
    h.close().await;
}

#[tokio::test]
async fn a_failed_commit_write_undoes_the_new_listener_and_keeps_the_old_one() {
    let (fs, doc) = fixture().await;
    let (h, health) = open(&fs, &doc).await;
    let rev = h.snapshot().rev;
    let mut on = doc.clone();
    on.rosstalk.enabled = true;
    h.put(rev, serde_json::to_value(&on).unwrap(), false)
        .await
        .unwrap();
    let rev = h.snapshot().rev;
    // The settings.json rename (the commit point) fails: every applied resource is undone.
    fs.fail(Op::Rename, "settings.json");
    let mut moved = on.clone();
    moved.rosstalk.port = reserved();
    let error = h
        .put(rev, serde_json::to_value(&moved).unwrap(), false)
        .await
        .unwrap_err();
    assert_eq!(error.status, 503);
    assert!(
        !listening(moved.rosstalk.port).await,
        "new listener closed by the undo"
    );
    assert!(listening(on.rosstalk.port).await, "old listener restored");
    assert_eq!(h.snapshot().rev, rev);
    assert_eq!(rosstalk_health(&health).port, on.rosstalk.port);
    assert!(h.degraded().is_empty());
    // Disabling, then a failed commit: the undo brings the listener back.
    fs.fail(Op::Rename, "settings.json");
    let mut off = on.clone();
    off.rosstalk.enabled = false;
    let error = h
        .put(rev, serde_json::to_value(&off).unwrap(), false)
        .await
        .unwrap_err();
    assert_eq!(error.status, 503);
    assert!(listening(on.rosstalk.port).await, "disable undone");
    assert_eq!(rosstalk_health(&health).state, "listening");
    h.close().await;
}

#[tokio::test]
async fn a_scope_change_re_applies_the_listener_without_rebinding_the_same_family() {
    let (fs, doc) = fixture_for(Scope::Anyone).await;
    let (h, health) = open(&fs, &doc).await;
    let rev = h.snapshot().rev;
    let mut on = doc.clone();
    on.rosstalk.enabled = true;
    on.server.scope = Scope::Anyone;
    h.put(rev, serde_json::to_value(&on).unwrap(), false)
        .await
        .unwrap();
    assert!(listening(on.rosstalk.port).await);
    // Anyone → LAN: the same wildcard sockets, a policy change only.
    let rev = h.snapshot().rev;
    let mut lan = on.clone();
    lan.server.scope = Scope::Lan;
    let steps = plan(&RunningResources::from_settings(&on), &lan);
    assert!(
        steps
            .iter()
            .any(|s| matches!(s, Step::RossTalk(c, Scope::Lan) if c.enabled)),
        "{steps:?}"
    );
    h.put(rev, serde_json::to_value(&lan).unwrap(), false)
        .await
        .unwrap();
    assert!(listening(lan.rosstalk.port).await);
    // LAN → localhost: the sockets move to loopback on the same port.
    let rev = h.snapshot().rev;
    let mut local = lan.clone();
    local.server.scope = Scope::Localhost;
    h.put(rev, serde_json::to_value(&local).unwrap(), false)
        .await
        .unwrap();
    assert!(listening(local.rosstalk.port).await);
    assert_eq!(rosstalk_health(&health).state, "listening");
    // A disabled listener does not follow scope changes (no step planned).
    let mut off = local.clone();
    off.rosstalk.enabled = false;
    let mut off_lan = off.clone();
    off_lan.server.scope = Scope::Lan;
    assert!(
        !plan(&RunningResources::from_settings(&off), &off_lan)
            .iter()
            .any(|s| matches!(s, Step::RossTalk(..)))
    );
    h.close().await;
}
