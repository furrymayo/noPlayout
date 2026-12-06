use super::api_tests::{get, request_at};
use super::fs::{FaultFs, SettingsFs, atomic_write};
use super::store_tests::Fake;
use super::*;
use crate::channelspec::ChannelSpec;
use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct ChannelsState {
    specs: BTreeMap<String, ChannelSpec>,
    fail: Option<String>,
    held: usize,
    operations: Vec<String>,
}
#[derive(Clone, Default)]
struct Channels(Arc<Mutex<ChannelsState>>);
impl Channels {
    fn change(&self, spec: ChannelSpec, action: &str) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        s.operations.push(format!("{action} {}", spec.id));
        if s.fail.as_ref() == Some(&spec.id) {
            s.fail = None;
            return Err("the name is in use on the network.".into());
        }
        s.specs.insert(spec.id.clone(), spec);
        Ok(())
    }
}
impl ChannelOps for Channels {
    fn snapshot(&self) -> BTreeMap<String, ChannelSpec> {
        self.0.lock().unwrap().specs.clone()
    }
    fn onair_count(&self, _: &str) -> usize {
        0
    }
    fn hold(&mut self, _: &str) {
        self.0.lock().unwrap().held += 1;
    }
    fn release(&mut self, _: &str) {
        self.0.lock().unwrap().held -= 1;
    }
    async fn add(&mut self, s: ChannelSpec) -> Result<(), String> {
        self.change(s, "add")
    }
    async fn remove(&mut self, id: &str) -> Result<(), String> {
        self.0.lock().unwrap().specs.remove(id);
        Ok(())
    }
    async fn reconfigure_output(&mut self, s: ChannelSpec) -> Result<(), String> {
        self.change(s, "reconfigure")
    }
    async fn restart(&mut self, s: ChannelSpec) -> Result<(), String> {
        self.change(s, "restart")
    }
}
/// The real listener's disabled path through the adapter: a disabled apply is real (the
/// snapshot follows it), undo restores the previous configuration; the enabled paths are
/// tested in `rosstalk::tests` (M4-R replaced the disabled-only placeholder).
#[tokio::test]
async fn real_rosstalk_listener_applies_and_undoes_disabled_configuration() {
    let mut ross = crate::rosstalk::RossTalkListener::new(
        crate::health::HealthState::new(),
        Arc::new(std::sync::OnceLock::new()),
    );
    assert_eq!(ross.snapshot(), None);
    let off = Settings::default().rosstalk;
    let first = ross.apply(off.clone(), Scope::Localhost).await.unwrap();
    ross.commit(first);
    assert_eq!(ross.snapshot(), Some(off.clone()));
    let mut other = off.clone();
    other.port += 1;
    let undo = ross.apply(other, Scope::Localhost).await.unwrap();
    ross.undo(undo).await.unwrap();
    assert_eq!(ross.snapshot(), Some(off));
    assert_eq!(ross.health().state, "off");
}

#[derive(Default)]
struct Ross(Option<RossTalk>);
impl RossTalkOps for Ross {
    type Lease = Option<RossTalk>;
    fn snapshot(&self) -> Option<RossTalk> {
        self.0.clone()
    }
    async fn apply(&mut self, c: RossTalk, _: Scope) -> Result<Self::Lease, String> {
        Ok(self.0.replace(c))
    }
    async fn undo(&mut self, c: Self::Lease) -> Result<(), String> {
        self.0 = c;
        Ok(())
    }
    fn commit(&mut self, _: Self::Lease) {}
}
async fn fixture() -> (FaultFs, SettingsHandle, Channels, Settings) {
    let fs = FaultFs::default();
    fs.mkdir(Path::new("profile")).unwrap();
    let port = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut doc = Settings::default();
    doc.server.port = port;
    doc.server.scope = Scope::Localhost;
    let mut second = doc.channels[0].clone();
    second.id = "2".into();
    second.name = "Video Board".into();
    doc.channels.push(second);
    atomic_write(
        &fs,
        Path::new("profile/settings.json"),
        &serde_json::to_vec_pretty(&doc).unwrap(),
    )
    .unwrap();
    let channels = Channels::default();
    let (http, publisher) = crate::http::RebindableServer::new();
    let resources = EngineResources::new(http, channels.clone(), Ross::default());
    let (h, _) = SettingsStore::open(PathBuf::from("profile"), Arc::new(fs.clone()), resources)
        .await
        .unwrap();
    publisher.set_router(routes(h.clone()));
    (fs, h, channels, doc)
}
async fn assert_next(fs: &FaultFs, doc: &Settings) {
    let resources = Fake::default();
    let (h, _) = SettingsStore::open(
        PathBuf::from("profile"),
        Arc::new(fs.clone()),
        resources.clone(),
    )
    .await
    .unwrap();
    assert_eq!(get(&h).await.document, *doc);
    assert_eq!(resources.running(), RunningResources::from_settings(doc));
    h.close().await;
}
#[tokio::test]
async fn channel_one_restarts_channel_two_sender_taken_rolls_back_fake_channel_ops() {
    let (fs, h, channels, doc) = fixture().await;
    let rev = get(&h).await.rev;
    let mut candidate = doc.clone();
    candidate.channels[0].format = crate::channelspec::FORMATS[1].1.into();
    candidate.channels[1].ndi.source_name = Some("Already Used".into());
    channels.0.lock().unwrap().fail = Some("2".into());
    let error = h
        .put(rev, serde_json::to_value(&candidate).unwrap(), true)
        .await
        .unwrap_err();
    assert_eq!(error.status, 503);
    assert!(
        error
            .detail
            .contains("Video Board, starting the NDI sender")
    );
    let snapshot = get(&h).await;
    assert_eq!(snapshot.document, doc);
    assert_eq!(snapshot.rev, rev);
    assert_eq!(
        channels.snapshot(),
        RunningResources::from_settings(&doc).channels
    );
    assert_eq!(channels.0.lock().unwrap().held, 0);
    assert_eq!(
        &channels.0.lock().unwrap().operations[2..],
        &["restart 1", "reconfigure 2", "restart 1"]
    );
    assert_eq!(
        serde_json::from_slice::<Settings>(&fs.read(Path::new("profile/settings.json")).unwrap())
            .unwrap(),
        doc
    );
    assert!(
        fs.files()
            .keys()
            .any(|p| p.parent() == Some(Path::new("profile/rejected")))
    );
    h.close().await;
    assert_next(&fs, &doc).await;
}
#[tokio::test]
async fn new_http_port_already_bound_rolls_back_old_listener_still_serves() {
    let (fs, h, channels, doc) = fixture().await;
    let rev = get(&h).await.rev;
    let taken = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = taken.local_addr().unwrap().port();
    let mut candidate = doc.clone();
    candidate.server.port = port;
    let error = h
        .put(rev, serde_json::to_value(candidate).unwrap(), true)
        .await
        .unwrap_err();
    assert_eq!(error.status, 503);
    assert!(
        error
            .detail
            .contains(&format!("Port {port} is already used by another program."))
    );
    let addr: SocketAddr = (Ipv4Addr::LOCALHOST, doc.server.port).into();
    let (status, _, body) = request_at(addr, "GET", "/api/v1/settings", "", "").await;
    assert_eq!(status, 200);
    assert_eq!(body["rev"], rev);
    assert_eq!(body["document"], serde_json::to_value(&doc).unwrap());
    assert_eq!(
        channels.snapshot(),
        RunningResources::from_settings(&doc).channels
    );
    assert_eq!(
        serde_json::from_slice::<Settings>(&fs.read(Path::new("profile/settings.json")).unwrap())
            .unwrap(),
        doc
    );
    assert!(
        fs.files()
            .keys()
            .any(|p| p.parent() == Some(Path::new("profile/rejected")))
    );
    h.close().await;
    assert_next(&fs, &doc).await;
}
