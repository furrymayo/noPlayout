//! Per-computer preview policy (D-056); never consulted on the frame/timing path.
use tokio::sync::watch;

pub fn preview_default(total_ram_bytes: Option<u64>) -> bool {
    total_ram_bytes.is_none_or(|n| n > 8 * 1024 * 1024 * 1024)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewPolicy {
    pub effective: bool,
    pub automatic: bool,
}

#[derive(Clone)]
pub struct Policy {
    default: bool,
    force_off: bool,
    state: watch::Sender<PreviewPolicy>,
}
impl Policy {
    pub fn new(total_ram_bytes: Option<u64>, force_off: bool) -> Self {
        let default = preview_default(total_ram_bytes);
        Self {
            default,
            force_off,
            state: watch::channel(PreviewPolicy {
                effective: default && !force_off,
                automatic: true,
            })
            .0,
        }
    }
    /// Called once at engine startup. sysinfo reports bytes; zero means unavailable.
    pub fn detect() -> Self {
        let ram = sysinfo::System::new().ok().and_then(|mut system| {
            system.refresh_memory();
            let bytes = system.total_memory();
            (bytes != 0).then_some(bytes)
        });
        if ram.is_none() {
            tracing::warn!("total memory is unavailable; preview monitors default to on");
        }
        Self::new(
            ram,
            std::env::var(crate::supervisor::ENV_PREVIEW).is_ok_and(|v| v == "0"),
        )
    }
    pub fn set(&self, value: Option<bool>) {
        let next = PreviewPolicy {
            effective: value.unwrap_or(self.default) && !self.force_off,
            automatic: value.is_none(),
        };
        self.state.send_if_modified(|state| {
            if *state == next {
                return false;
            }
            *state = next;
            true
        });
    }
    pub fn current(&self) -> PreviewPolicy {
        *self.state.borrow()
    }
    pub fn subscribe(&self) -> watch::Receiver<PreviewPolicy> {
        self.state.subscribe()
    }
}
impl Default for Policy {
    fn default() -> Self {
        Self::new(None, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ram_threshold_and_unknown() {
        assert!(!preview_default(Some(8 * 1024 * 1024 * 1024)));
        assert!(!preview_default(Some(8 * 1024 * 1024 * 1024 - 1024 * 1024)));
        assert!(preview_default(Some(16 * 1024 * 1024 * 1024)));
        assert!(preview_default(None));
    }
    #[test]
    fn explicit_values_automatic_and_force_off() {
        let policy = Policy::new(Some(8 * 1024 * 1024 * 1024), false);
        assert_eq!(
            policy.current(),
            PreviewPolicy {
                effective: false,
                automatic: true
            }
        );
        policy.set(Some(true));
        assert_eq!(
            policy.current(),
            PreviewPolicy {
                effective: true,
                automatic: false
            }
        );
        policy.set(None);
        assert!(!policy.current().effective);
        let forced = Policy::new(None, true);
        forced.set(Some(true));
        assert!(!forced.current().effective);
    }
}
