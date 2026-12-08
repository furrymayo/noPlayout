use super::{RossTalk, Scope, Server, Settings, to_channel_specs};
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
    /// The RossTalk block and the access scope it binds under (the HTTP port's, §2.12).
    RossTalk(RossTalk, Scope),
}
impl Step {
    /// Structural resource identity. Human step labels may contain names or be localized.
    pub fn channel_id(&self) -> Option<&str> {
        match self {
            Self::ChannelAdd(c) | Self::ChannelReconfigure(c) | Self::ChannelRestart(c) => {
                Some(&c.id)
            }
            Self::ChannelRemove(id) => Some(id),
            Self::Listener(_) | Self::RossTalk(..) => None,
        }
    }

    /// Resource + action, for UI.md §4.1. Never Debug-print this as a user message.
    pub fn label(&self) -> String {
        match self {
            Self::Listener(_) => "Remote control, starting the listener".into(),
            Self::ChannelAdd(c) => format!("{}, starting the channel", c.name),
            Self::ChannelRemove(c) => format!("Channel {c}, stopping the channel"),
            Self::ChannelReconfigure(c) => format!("{}, starting the NDI sender", c.name),
            Self::ChannelRestart(c) => format!("{}, restarting the renderer", c.name),
            Self::RossTalk(..) => "RossTalk, starting the listener".into(),
        }
    }
}
/// Pure, ordered diff of what is actually running (not the last saved document): listener,
/// channel removals, then channel add/reconfigure/restart in slot order, then RossTalk.
/// When the removals alone would leave no channel running, the channel steps go first and
/// the removals after them, so the manager's last-channel guard is never hit; slot ids are
/// "1"–"4", so the running set never exceeds four meanwhile (R1-7).
pub fn plan(running: &RunningResources, candidate: &Settings) -> Vec<Step> {
    let mut steps = Vec::new();
    if running.listener.as_ref() != Some(&candidate.server) {
        steps.push(Step::Listener(candidate.server.clone()));
    }
    let mut wanted = to_channel_specs(candidate);
    wanted.sort_by(|a, b| a.id.cmp(&b.id));
    let removes: Vec<Step> = running
        .channels
        .keys()
        .filter(|id| !wanted.iter().any(|c| &&c.id == id))
        .map(|id| Step::ChannelRemove(id.clone()))
        .collect();
    let mut changes = Vec::new();
    for c in wanted {
        match running.channels.get(&c.id).map(|old| old.change_to(&c)) {
            None => changes.push(Step::ChannelAdd(c)),
            Some(ChannelChange::ReconfigureOutput) => changes.push(Step::ChannelReconfigure(c)),
            Some(ChannelChange::Restart) => changes.push(Step::ChannelRestart(c)),
            Some(ChannelChange::None) => (),
        }
    }
    let empties_running_set =
        !running.channels.is_empty() && removes.len() == running.channels.len();
    if empties_running_set {
        steps.extend(changes);
        steps.extend(removes);
    } else {
        steps.extend(removes);
        steps.extend(changes);
    }
    // An enabled listener follows the HTTP port's scope (ADR 0127 §7): a scope-only change
    // re-applies it too (a policy change on the running sockets, no rebind).
    let scope_changed = candidate.rosstalk.enabled
        && running
            .listener
            .as_ref()
            .is_some_and(|l| l.scope != candidate.server.scope);
    if running.rosstalk.as_ref() != Some(&candidate.rosstalk) || scope_changed {
        steps.push(Step::RossTalk(
            candidate.rosstalk.clone(),
            candidate.server.scope,
        ));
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
    /// Infallible preferences, published only after a successful document commit/startup.
    fn document_committed(&mut self, _doc: &Settings) {}
}
/// Package C0's adapter. Each operation preserves its prior configuration on Err. It must
/// acquire new senders before releasing old where possible; `hold` pins old resources for
/// the surrounding transaction, `release` drops them after commit or a successful rollback.
/// Implemented by channels::ManagerChannelOps (ADR 0121).
pub trait ChannelOps: Send + 'static {
    fn set_preview_monitors(&mut self, _value: Option<bool>) {}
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
/// The RossTalk listener's adapter, with the same acquire/hold semantics as `ChannelOps`:
/// `apply` binds the new port before the old one is released and keeps the old listener on a
/// failure; `commit` releases the held old listener; `undo` restores it. `scope` is the HTTP
/// port's access scope (ADR 0127 §7). Implemented by `rosstalk::RossTalkListener`.
pub trait RossTalkOps: Send + 'static {
    type Lease: Send;
    fn snapshot(&self) -> Option<RossTalk>;
    fn apply(
        &mut self,
        config: RossTalk,
        scope: Scope,
    ) -> impl Future<Output = Result<Self::Lease, String>> + Send;
    fn undo(&mut self, lease: Self::Lease) -> impl Future<Output = Result<(), String>> + Send;
    fn commit(&mut self, lease: Self::Lease);
}
