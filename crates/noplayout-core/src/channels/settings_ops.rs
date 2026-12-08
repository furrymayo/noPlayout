//! Settings' sole channel-set writer; synchronous reads never enter the runtime (ADR 0121).
use super::{ChannelManager, ChannelOpError, ChannelSpec};
use crate::settings::ChannelOps;
use std::collections::BTreeMap;

pub struct ManagerChannelOps {
    manager: ChannelManager,
    specs: BTreeMap<String, ChannelSpec>,
    counts: tokio::sync::watch::Receiver<BTreeMap<String, usize>>,
}
impl ManagerChannelOps {
    pub async fn new(manager: ChannelManager) -> Result<Self, ChannelOpError> {
        let specs = manager
            .specs()
            .await?
            .into_iter()
            .map(|s| (s.id.clone(), s))
            .collect();
        let counts = manager.onair_watch();
        Ok(Self {
            manager,
            specs,
            counts,
        })
    }
    async fn finish(
        &mut self,
        result: Result<(), ChannelOpError>,
        id: String,
        spec: Option<ChannelSpec>,
    ) -> Result<(), String> {
        match result {
            Ok(()) => {
                if let Some(spec) = spec {
                    self.specs.insert(id, spec);
                } else {
                    self.specs.remove(&id);
                }
                Ok(())
            }
            Err(error) => {
                // Re-read the actual running set; if even that fails, the operation's own
                // error is still the one the operator needs (R1-12).
                match self.manager.specs().await {
                    Ok(specs) => {
                        self.specs = specs.into_iter().map(|s| (s.id.clone(), s)).collect();
                    }
                    Err(e) => {
                        tracing::error!(channel = %id, error = %e, "running channel set could not be re-read after a failed operation");
                    }
                }
                Err(error.message)
            }
        }
    }
}
impl ChannelOps for ManagerChannelOps {
    fn set_preview_monitors(&mut self, value: Option<bool>) {
        self.manager.set_preview_monitors(value);
    }
    fn snapshot(&self) -> BTreeMap<String, ChannelSpec> {
        self.specs.clone()
    }
    fn onair_count(&self, id: &str) -> usize {
        self.counts.borrow().get(id).copied().unwrap_or(0)
    }
    fn hold(&mut self, id: &str) {
        self.manager.hold(id);
    }
    fn release(&mut self, id: &str) {
        self.manager.release(id);
    }
    async fn add(&mut self, spec: ChannelSpec) -> Result<(), String> {
        let result = self.manager.add(spec.clone()).await;
        self.finish(result, spec.id.clone(), Some(spec)).await
    }
    async fn remove(&mut self, id: &str) -> Result<(), String> {
        let result = self.manager.remove(id).await;
        self.finish(result, id.into(), None).await
    }
    async fn reconfigure_output(&mut self, spec: ChannelSpec) -> Result<(), String> {
        let result = self.manager.reconfigure_output(spec.clone()).await;
        self.finish(result, spec.id.clone(), Some(spec)).await
    }
    async fn restart(&mut self, spec: ChannelSpec) -> Result<(), String> {
        let result = self.manager.restart(spec.clone()).await;
        self.finish(result, spec.id.clone(), Some(spec)).await
    }
}
