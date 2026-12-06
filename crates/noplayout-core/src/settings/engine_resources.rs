//! Transaction adapter. Runtime-specific channels and RossTalk are supplied at integration;
//! no successful no-op implementations are shipped for unavailable resources.
use super::*;
use crate::{
    channelspec::ChannelSpec,
    http::{ListenerApplied, RebindableServer},
};

/// TODO(M4-D): replace with the real RossTalk listener. Disabled configuration is real;
/// enabled configuration always fails, never a successful no-op.
#[derive(Default)]
pub struct DisabledRossTalk(Option<RossTalk>);
impl RossTalkOps for DisabledRossTalk {
    type Lease = Option<RossTalk>;
    fn snapshot(&self) -> Option<RossTalk> {
        self.0.clone()
    }
    async fn apply(&mut self, config: RossTalk) -> Result<Self::Lease, String> {
        if config.enabled {
            return Err("RossTalk is not available in this build".into());
        }
        Ok(self.0.replace(config))
    }
    async fn undo(&mut self, lease: Self::Lease) -> Result<(), String> {
        self.0 = lease;
        Ok(())
    }
    fn commit(&mut self, _: Self::Lease) {}
}

pub struct EngineResources<C: ChannelOps, T: RossTalkOps> {
    http: RebindableServer,
    channels: C,
    rosstalk: T,
}
impl<C: ChannelOps, T: RossTalkOps> EngineResources<C, T> {
    pub fn new(http: RebindableServer, channels: C, rosstalk: T) -> Self {
        Self {
            http,
            channels,
            rosstalk,
        }
    }
}
pub enum EngineApplied<L> {
    Listener(ListenerApplied),
    Channel {
        id: String,
        old: Option<ChannelSpec>,
        kind: ChannelOperation,
    },
    RossTalk(L),
}
#[derive(Clone, Copy)]
pub enum ChannelOperation {
    Add,
    Remove,
    Reconfigure,
    Restart,
}
impl<C: ChannelOps, T: RossTalkOps> SettingsResources for EngineResources<C, T> {
    type Applied = EngineApplied<T::Lease>;
    fn running(&self) -> RunningResources {
        RunningResources {
            listener: self.http.config(),
            channels: self.channels.snapshot(),
            rosstalk: self.rosstalk.snapshot(),
        }
    }
    fn onair_count(&self, id: &str) -> usize {
        self.channels.onair_count(id)
    }
    async fn apply(&mut self, step: Step) -> Result<Self::Applied, StepError> {
        let (id, kind) = match &step {
            Step::Listener(config) => {
                return self
                    .http
                    .apply(config.clone())
                    .await
                    .map(EngineApplied::Listener);
            }
            Step::RossTalk(config) => {
                return self
                    .rosstalk
                    .apply(config.clone())
                    .await
                    .map(EngineApplied::RossTalk)
                    .map_err(Into::into);
            }
            Step::ChannelAdd(c) => (c.id.clone(), ChannelOperation::Add),
            Step::ChannelRemove(id) => (id.clone(), ChannelOperation::Remove),
            Step::ChannelReconfigure(c) => (c.id.clone(), ChannelOperation::Reconfigure),
            Step::ChannelRestart(c) => (c.id.clone(), ChannelOperation::Restart),
        };
        let old = self.channels.snapshot().get(&id).cloned();
        self.channels.hold(&id);
        let result = match step {
            Step::ChannelAdd(c) => self.channels.add(c).await,
            Step::ChannelRemove(id) => self.channels.remove(&id).await,
            Step::ChannelReconfigure(c) => self.channels.reconfigure_output(c).await,
            Step::ChannelRestart(c) => self.channels.restart(c).await,
            _ => unreachable!("non-channel steps returned above"),
        };
        if let Err(e) = result {
            self.channels.release(&id);
            return Err(e.into());
        }
        Ok(EngineApplied::Channel { id, old, kind })
    }
    async fn undo(&mut self, applied: Self::Applied) -> Result<(), StepError> {
        match applied {
            EngineApplied::Listener(lease) => self.http.undo(lease).await,
            EngineApplied::RossTalk(lease) => self.rosstalk.undo(lease).await.map_err(Into::into),
            EngineApplied::Channel { id, old, kind } => {
                let result = match old {
                    None => self.channels.remove(&id).await,
                    Some(old) => match kind {
                        ChannelOperation::Remove => self.channels.add(old).await,
                        ChannelOperation::Reconfigure => {
                            self.channels.reconfigure_output(old).await
                        }
                        ChannelOperation::Restart | ChannelOperation::Add => {
                            self.channels.restart(old).await
                        }
                    },
                };
                self.channels.release(&id);
                result.map_err(Into::into)
            }
        }
    }
    fn commit(&mut self, applied: Self::Applied) {
        match applied {
            EngineApplied::Listener(lease) => self.http.commit(lease),
            EngineApplied::RossTalk(lease) => self.rosstalk.commit(lease),
            EngineApplied::Channel { id, .. } => self.channels.release(&id),
        }
    }
}
