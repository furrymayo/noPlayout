//! End-to-end socket → real settings resources → private HTTP Health/diagnostics → PUT repair
//! → public HTTP. Fake channels avoid CEF/NDI; no public default port or bind/release race.
use super::rig::request;
use crate::channelspec::ChannelSpec;
use crate::health::HealthState;
use crate::http::{ApiState, RebindableServer};
use crate::settings::{
    fs::{FaultFs, SettingsFs, atomic_write},
    *,
};
use std::{
    collections::BTreeMap,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

#[derive(Default)]
struct Channels(BTreeMap<String, ChannelSpec>);
impl ChannelOps for Channels {
    fn snapshot(&self) -> BTreeMap<String, ChannelSpec> {
        self.0.clone()
    }
    fn onair_count(&self, _: &str) -> usize {
        0
    }
    fn hold(&mut self, _: &str) {}
    fn release(&mut self, _: &str) {}
    async fn add(&mut self, spec: ChannelSpec) -> Result<(), String> {
        self.0.insert(spec.id.clone(), spec);
        Ok(())
    }
    async fn remove(&mut self, id: &str) -> Result<(), String> {
        self.0.remove(id);
        Ok(())
    }
    async fn reconfigure_output(&mut self, spec: ChannelSpec) -> Result<(), String> {
        self.add(spec).await
    }
    async fn restart(&mut self, spec: ChannelSpec) -> Result<(), String> {
        self.add(spec).await
    }
}

#[tokio::test]
async fn held_api_socket_reports_the_conflict_over_private_http_and_put_repairs_public_http() {
    let health = HealthState::new();
    let port = crate::test_ports::reserve_http(Scope::Localhost);
    let holder = crate::test_ports::lend_tcp((Ipv4Addr::LOCALHOST, port).into());
    let mut doc = Settings::default();
    doc.server.scope = Scope::Localhost;
    doc.server.port = port;
    let fs = Arc::new(FaultFs::default());
    fs.mkdir(Path::new("profile")).unwrap();
    atomic_write(
        fs.as_ref(),
        Path::new("profile/settings.json"),
        &serde_json::to_vec(&doc).unwrap(),
    )
    .unwrap();
    let (server, publisher) = RebindableServer::new();
    let listener = server.status();
    let ross = crate::rosstalk::RossTalkListener::new(health.clone(), Arc::new(OnceLock::new()));
    let resources = EngineResources::new(server, Channels::default(), ross);
    let (settings, _) = SettingsStore::open(PathBuf::from("profile"), fs, resources)
        .await
        .unwrap();
    let state = Arc::new(ApiState {
        health: health.clone(),
        listener: Some(listener.clone()),
        ..ApiState::default()
    });
    state
        .settings
        .set(settings.clone())
        .unwrap_or_else(|_| panic!("settings slot"));
    let router = crate::http::router_with_settings(state);
    publisher.set_router(router.clone());
    let private = crate::http::bind(0).await.unwrap();
    let addr = private.local_addr().unwrap();
    let stop = Arc::new(tokio::sync::Notify::new());
    let task = tokio::spawn(crate::http::serve_router(private, router, stop.clone()));
    let r = request(addr, "GET", "/api/v1/health", &[], None).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["listener"]["state"], "failed");
    let reason = format!("Port {port} is already used by another program.");
    assert_eq!(r.body["listener"]["reason"], reason);
    let diag = request(addr, "GET", "/api/v1/diagnostics", &[], None).await;
    assert_eq!(diag.status, 200);
    assert_eq!(diag.body["health"]["listener"]["reason"], reason);
    // The suggestion is advisory (can race); use a fresh, fully held test reservation for
    // deterministic repair. The UI unit/mount test separately asserts literal Use 8687.
    let fixed = crate::test_ports::reserve_http(Scope::Localhost);
    doc.server.port = fixed;
    let rev = settings.snapshot().rev;
    let etag = format!("\"{rev}\"");
    let r = request(
        addr,
        "PUT",
        "/api/v1/settings",
        &[("if-match", &etag)],
        Some(serde_json::to_value(&doc).unwrap()),
    )
    .await;
    assert_eq!(r.status, 200, "{r:?}");
    let r = request(
        (Ipv4Addr::LOCALHOST, fixed).into(),
        "GET",
        "/api/v1/health",
        &[],
        None,
    )
    .await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["listener"]["state"], "listening");
    assert_eq!(r.body["listener"]["port"], fixed);
    assert_eq!(settings.snapshot().document.server.port, fixed);
    // Forget the lent slot while its socket is still owned; otherwise a later port-0
    // reservation could pick this released number and meet stale registry metadata.
    crate::test_ports::release(port);
    drop(holder);
    settings.close().await;
    stop.notify_one();
    task.await.unwrap().unwrap();
}
