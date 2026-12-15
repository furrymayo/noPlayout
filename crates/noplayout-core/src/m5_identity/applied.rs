//! Retained identity of an acknowledged private Host Action. Never a new counter.
use crate::hostbus::wire::{Action, Method, PageResult};
use std::collections::BTreeMap;
#[derive(Default)]
pub struct PrivateIdentity {
    pending: BTreeMap<u64, (String, u64, Method)>,
    applied: Option<(String, u64, u64)>,
}
impl PrivateIdentity {
    pub fn queued(&mut self, action: &Action) {
        self.pending.insert(
            action.seq,
            (action.instance_id.clone(), action.generation, action.method),
        );
    }
    pub fn complete(&mut self, result: &PageResult) -> bool {
        let Some((instance, generation, method)) = self.pending.get(&result.seq) else {
            return false;
        };
        if *instance != result.instance_id || *generation != result.generation {
            return false;
        }
        let (instance, generation, method) = (instance.clone(), *generation, *method);
        self.pending.remove(&result.seq);
        if !result.ok() {
            return false;
        }
        if method == Method::Load
            || self
                .applied
                .as_ref()
                .is_some_and(|(id, g, _)| id == &instance && *g == generation)
        {
            self.applied = Some((instance, generation, result.seq));
            return true;
        }
        false
    }
    pub fn current(&self) -> Option<u32> {
        self.applied
            .as_ref()
            .and_then(|(_, _, seq)| u32::try_from(*seq).ok())
    }
    pub fn cancel_pending(&mut self) {
        self.pending.clear();
    }
    pub fn retain_pending(&mut self, keep: impl Fn(&u64) -> bool) {
        self.pending.retain(|seq, _| keep(seq));
    }
}
