//! A stand-in for the output process's tests (feature `fake`). It does not speak NDI and
//! never claims to: it records what the output process would have handed the SDK, reports a
//! settable receiver count, and can hold `submit` for a while (SDK backpressure, K5).

use crate::{Frame, NdiApi, NdiError, Runtime, RuntimeMissing, Sender, SenderConfig};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What every fake sender created through one [`FakeApi`] shares with the test.
#[derive(Debug, Default)]
pub struct FakeLog {
    /// `(sender name, frame)` for every submitted frame, in order.
    pub frames: Mutex<Vec<(String, Frame)>>,
    /// Sender names created so far, in order (a replaced configuration adds new ones).
    pub created: Mutex<Vec<String>>,
    /// Sender names dropped so far.
    pub dropped: Mutex<Vec<String>>,
    /// Reported by every sender's `connection_count`.
    pub receivers: AtomicU32,
    /// Each `submit` sleeps this long first (ms), standing in for SDK backpressure.
    pub block_ms: AtomicU64,
    /// `connection_count` calls so far.
    pub polls: AtomicU64,
}

impl FakeLog {
    pub fn frames_for(&self, name: &str) -> Vec<Frame> {
        self.frames
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, f)| f.clone())
            .collect()
    }
}

/// Detection either "finds" a fake runtime or reports a missing one, as the test sets.
#[derive(Debug, Clone)]
pub struct FakeApi {
    pub log: Arc<FakeLog>,
    /// `Some`: `detect` fails with this.
    pub missing: Arc<Mutex<Option<RuntimeMissing>>>,
    pub detections: Arc<AtomicU64>,
}

impl FakeApi {
    pub fn found() -> Self {
        FakeApi {
            log: Arc::new(FakeLog::default()),
            missing: Arc::new(Mutex::new(None)),
            detections: Arc::new(AtomicU64::new(0)),
        }
    }

    /// A runtime that is missing until [`Self::install`].
    pub fn absent() -> Self {
        let api = Self::found();
        *api.missing.lock().unwrap_or_else(|p| p.into_inner()) = Some(RuntimeMissing {
            searched: vec!["/fake/libndi (next to the executable)".into()],
            detail: crate::RUNTIME_MISSING_DETAIL.into(),
            install_url: crate::INSTALL_URL,
        });
        api
    }

    /// From now on `detect` succeeds ("the operator installed the runtime").
    pub fn install(&self) {
        *self.missing.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}

impl NdiApi for FakeApi {
    fn detect(&self) -> Result<Box<dyn Runtime>, RuntimeMissing> {
        self.detections.fetch_add(1, Ordering::Relaxed);
        if let Some(m) = self
            .missing
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
        {
            return Err(m);
        }
        Ok(Box::new(FakeRuntime {
            log: self.log.clone(),
        }))
    }
}

#[derive(Debug)]
pub struct FakeRuntime {
    log: Arc<FakeLog>,
}

impl Runtime for FakeRuntime {
    fn version(&self) -> String {
        "fake 0.0 (not NDI)".into()
    }

    fn create_sender(&self, cfg: &SenderConfig) -> Result<Box<dyn Sender>, NdiError> {
        if cfg.rate_num == 0 || cfg.rate_den == 0 {
            return Err(NdiError::InvalidRate {
                num: cfg.rate_num,
                den: cfg.rate_den,
            });
        }
        if cfg.name.contains("REFUSE") {
            return Err(NdiError::CreateSender {
                name: cfg.name.clone(),
                why: "the fake refuses this name".into(),
            });
        }
        // Like the SDK: one live sender per name on a host. `NDIlib_send_create` returns null
        // for a name that is still registered, so a create-before-drop replacement fails.
        {
            let created = self.log.created.lock().unwrap_or_else(|p| p.into_inner());
            let dropped = self.log.dropped.lock().unwrap_or_else(|p| p.into_inner());
            let live = created.iter().filter(|n| *n == &cfg.name).count()
                > dropped.iter().filter(|n| *n == &cfg.name).count();
            if live {
                return Err(NdiError::CreateSender {
                    name: cfg.name.clone(),
                    why: "The NDI SDK did not perform NDIlib_send_create (fake: a sender with this name is still live)".into(),
                });
            }
        }
        self.log
            .created
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(cfg.name.clone());
        Ok(Box::new(FakeSender {
            name: cfg.name.clone(),
            log: self.log.clone(),
            held: None,
        }))
    }
}

#[derive(Debug)]
pub struct FakeSender {
    name: String,
    log: Arc<FakeLog>,
    /// The frame "inside the SDK": returned by the next submit, like grafton's.
    held: Option<Frame>,
}

impl Sender for FakeSender {
    fn submit(&mut self, frame: Frame) -> Result<Option<Frame>, NdiError> {
        let block = self.log.block_ms.load(Ordering::Relaxed);
        if block > 0 {
            std::thread::sleep(Duration::from_millis(block));
        }
        self.log
            .frames
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((self.name.clone(), frame.clone()));
        Ok(self.held.replace(frame))
    }

    fn reclaim(&mut self) -> Option<Frame> {
        self.held.take()
    }

    fn connection_count(&self) -> Result<u32, NdiError> {
        self.log.polls.fetch_add(1, Ordering::Relaxed);
        Ok(self.log.receivers.load(Ordering::Relaxed))
    }
}

impl Drop for FakeSender {
    fn drop(&mut self) {
        self.log
            .dropped
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(self.name.clone());
    }
}
