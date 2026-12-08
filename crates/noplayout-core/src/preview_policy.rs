//! Per-computer preview policy (D-056, D-058); never consulted on the frame/timing path.
use tokio::sync::watch;

/// The automatic (`null`) preview default. D-058: off on every computer until the D-056
/// option-A fix ships (pause the preview renderer while hidden, ~10 fps cap when shown); the
/// Settings switch still turns previews on. `TODO(M4)` (STATUS.md, D-058): RAM is still read at
/// startup and passed in, so restoring D-056's rule (`total_ram_bytes.is_none_or(|n| n > 8 GiB)`)
/// is a change here only.
pub fn preview_default(_total_ram_bytes: Option<u64>) -> bool {
    false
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
            tracing::warn!("total memory is unavailable; preview monitors default to off");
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
    const GIB: u64 = 1024 * 1024 * 1024;
    #[test]
    fn automatic_is_off_on_every_computer_d058() {
        assert!(!preview_default(Some(8 * GIB)));
        assert!(!preview_default(Some(8 * GIB - 1024 * 1024)));
        assert!(!preview_default(Some(16 * GIB)));
        assert!(!preview_default(Some(64 * GIB)));
        assert!(!preview_default(None));
        for ram in [Some(16 * GIB), None] {
            assert_eq!(
                Policy::new(ram, false).current(),
                PreviewPolicy {
                    effective: false,
                    automatic: true
                },
                "{ram:?}"
            );
        }
    }
    #[test]
    fn explicit_values_automatic_and_force_off() {
        for ram in [Some(8 * GIB), Some(16 * GIB), None] {
            let policy = Policy::new(ram, false);
            policy.set(Some(true));
            assert_eq!(
                policy.current(),
                PreviewPolicy {
                    effective: true,
                    automatic: false
                },
                "{ram:?}"
            );
            policy.set(Some(false));
            assert!(!policy.current().effective);
            policy.set(None);
            assert_eq!(
                policy.current(),
                PreviewPolicy {
                    effective: false,
                    automatic: true
                },
                "{ram:?}"
            );
        }
        let forced = Policy::new(None, true);
        forced.set(Some(true));
        assert!(!forced.current().effective);
    }
}
