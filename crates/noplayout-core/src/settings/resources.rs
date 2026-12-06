use super::{RossTalk, Server, Settings, to_channel_specs};
use crate::channelspec::{ChannelChange, ChannelSpec};
use std::collections::BTreeMap;
use std::future::Future;

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct RunningResources {
    pub listener: Option<Server>,
    pub channels: BTreeMap<String, ChannelSpec>,
    pub rosstalk: Option<RossTalk>,
}
impl RunningResources {
    pub fn from_settings(doc: &Settings) -> Self {
        Self {
            listener: Some(doc.server.clone()),
            channels: to_channel_specs(doc)
                .into_iter()
                .map(|s| (s.id.clone(), s))
                .collect(),
            rosstalk: Some(doc.rosstalk.clone()),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Listener(Server),
    ChannelAdd(ChannelSpec),
    ChannelRemove(String),
    ChannelReconfigure(ChannelSpec),
    ChannelRestart(ChannelSpec),
    RossTalk(RossTalk),
}
impl Step {
    /// Resource + action, for UI.md §4.1. Never Debug-print this as a user message.
    pub fn label(&self) -> String {
        match self {
            Self::Listener(_) => "Remote control, starting the listener".into(),
            Self::ChannelAdd(c) => format!("{}, starting the channel", c.name),
            Self::ChannelRemove(c) => format!("Channel {c}, stopping the channel"),
            Self::ChannelReconfigure(c) => format!("{}, starting the NDI sender", c.name),
            Self::ChannelRestart(c) => format!("{}, restarting the renderer", c.name),
            Self::RossTalk(_) => "RossTalk, starting the listener".into(),
        }
    }
}
/// Pure, ordered diff of what is actually running (not the last saved document).
pub fn plan(running: &RunningResources, candidate: &Settings) -> Vec<Step> {
    let mut steps = Vec::new();
    if running.listener.as_ref() != Some(&candidate.server) {
        steps.push(Step::Listener(candidate.server.clone()));
    }
    let wanted = to_channel_specs(candidate);
    for id in running.channels.keys() {
        if !wanted.iter().any(|c| &c.id == id) {
            steps.push(Step::ChannelRemove(id.clone()));
        }
    }
    let mut wanted = wanted;
    wanted.sort_by(|a, b| a.id.cmp(&b.id));
    for c in wanted {
        match running.channels.get(&c.id).map(|old| old.change_to(&c)) {
            None => steps.push(Step::ChannelAdd(c)),
            Some(ChannelChange::ReconfigureOutput) => steps.push(Step::ChannelReconfigure(c)),
            Some(ChannelChange::Restart) => steps.push(Step::ChannelRestart(c)),
            Some(ChannelChange::None) => (),
        }
    }
    if running.rosstalk.as_ref() != Some(&candidate.rosstalk) {
        steps.push(Step::RossTalk(candidate.rosstalk.clone()));
    }
    steps
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepError {
    pub message: String,
}
impl From<String> for StepError {
    fn from(message: String) -> Self {
        Self { message }
    }
}
impl From<&str> for StepError {
    fn from(message: &str) -> Self {
        Self {
            message: message.into(),
        }
    }
}
/// A failed `apply` restores the previous resource before returning wherever possible. If
/// that restoration also fails, `running()` MUST report the remaining configuration so the
/// actor detects degraded state. Successful steps return an owned undo lease; `commit` cannot
/// fail. A failed undo MUST likewise report its actual remaining configuration.
pub trait SettingsResources: Send + 'static {
    type Applied: Send;
    fn running(&self) -> RunningResources;
    fn plan(&self, candidate: &Settings) -> Vec<Step> {
        plan(&self.running(), candidate)
    }
    fn onair_count(&self, channel: &str) -> usize;
    fn apply(
        &mut self,
        step: Step,
    ) -> impl Future<Output = Result<Self::Applied, StepError>> + Send;
    fn undo(
        &mut self,
        applied: Self::Applied,
    ) -> impl Future<Output = Result<(), StepError>> + Send;
    fn commit(&mut self, applied: Self::Applied);
}
/// Package C0's adapter. Each operation preserves its prior configuration on Err. It must
/// acquire new senders before releasing old where possible; `hold` pins old resources for
/// the surrounding transaction, `release` drops them after commit or a successful rollback.
/// TODO(M4-C0): wire the channel manager into EngineResources at integration (STATUS.md).
pub trait ChannelOps: Send + 'static {
    fn snapshot(&self) -> BTreeMap<String, ChannelSpec>;
    fn onair_count(&self, channel: &str) -> usize;
    fn hold(&mut self, channel: &str);
    fn release(&mut self, channel: &str);
    fn add(&mut self, spec: ChannelSpec) -> impl Future<Output = Result<(), String>> + Send;
    fn remove(&mut self, id: &str) -> impl Future<Output = Result<(), String>> + Send;
    fn reconfigure_output(
        &mut self,
        spec: ChannelSpec,
    ) -> impl Future<Output = Result<(), String>> + Send;
    fn restart(&mut self, spec: ChannelSpec) -> impl Future<Output = Result<(), String>> + Send;
}
/// TODO(M4-D): RossTalk's listener adapter, with identical acquire/hold semantics (STATUS.md).
pub trait RossTalkOps: Send + 'static {
    type Lease: Send;
    fn snapshot(&self) -> Option<RossTalk>;
    fn apply(
        &mut self,
        config: RossTalk,
    ) -> impl Future<Output = Result<Self::Lease, String>> + Send;
    fn undo(&mut self, lease: Self::Lease) -> impl Future<Output = Result<(), String>> + Send;
    fn commit(&mut self, lease: Self::Lease);
}
