//! The health document served at `GET /api/v1/health` and shown by the app.

use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};
use std::time::Instant;

/// Lifecycle of one child process as the engine sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChildState {
    /// Not launched yet, or launched and not yet said `Hello`.
    Starting,
    /// Said a valid `Hello` and answers heartbeats.
    Ok,
    /// Its executable was not found.
    Missing,
    /// Failed to start, refused, or stopped answering.
    Failed,
    /// Exited after a `Shutdown`.
    Exited,
}

/// One child process (renderer or output).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildHealth {
    pub state: ChildState,
    pub pid: Option<u32>,
    /// Package version the child reported.
    pub version: Option<String>,
    /// Renderer only: CEF version, e.g. `156.0.31`.
    pub cef_version: Option<String>,
    /// Renderer only: Chromium version under CEF.
    pub chromium_version: Option<String>,
    /// Renderer only: paints CEF delivered so far (from the last `Pong`).
    pub paints: Option<u64>,
    /// Plain-language reason when `state` is `missing` or `failed`.
    pub detail: Option<String>,
}

impl ChildHealth {
    pub fn starting() -> Self {
        Self {
            state: ChildState::Starting,
            pid: None,
            version: None,
            cef_version: None,
            chromium_version: None,
            paints: None,
            detail: None,
        }
    }
}

/// The Health "Recovery" block's data for one channel (UI.md §6, PLAN §7 M4 task 6, ADR 0124
/// §5): the standby's state, each live instance's journal length (the cold-restore cost) and
/// the lag of each CEF page. Built by the channel supervisor from the host-bus `inspect` view
/// (journal lengths are counted there, never cloned) and published once per tick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryHealth {
    pub standby: StandbyHealth,
    pub instances: Vec<InstanceRecovery>,
    pub pages: Vec<PageLag>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandbyHealth {
    pub state: StandbyState,
    /// §2.13.3a eligibility (`exact`, `ready-inexact`, `not-ready`); the detail behind `ready`.
    pub eligibility: crate::recovery::StandbyEligibility,
    /// Failed standby launches since the last one that succeeded (0 after a success). With
    /// `state: failed` this is the attempt count the UI shows; the supervisor retries on every
    /// heartbeat and the state stays `failed` until a launch succeeds (ADR 0124 §5).
    #[serde(default)]
    pub launch_failures: u32,
}

/// UI.md §2.9 standby light, as the engine knows it: `ready` (promotable, exact or not),
/// `rebuilding` (starting, replaying, or not yet eligible), `off` (`NOPLAYOUT_STANDBY=0`),
/// `failed` (a standby launch failed and none has succeeded since; sticky, with the count).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StandbyState {
    Ready,
    Rebuilding,
    Off,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRecovery {
    pub instance_id: String,
    pub generation: u64,
    pub layer: u32,
    pub cued: bool,
    /// Journal entries a cold restore replays (UI.md §6 "1,284 actions").
    pub journal_len: usize,
}

/// Which CEF page a lag row describes (UI.md §6 "Page lag: program · standby · preview").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageKind {
    ProgramActive,
    ProgramStandby,
    Preview,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageLag {
    pub page: PageKind,
    /// The renderer incarnation hosting the page (program pages; a preview registers without).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inc: Option<u64>,
    /// Milliseconds since the page's last `Beat` (or its registration; §2.13.1 K3a reads it).
    pub since_last_ms: u64,
    /// The page's own `lagMs` from its last beat: receipt time minus the action's `ts`
    /// (§4.3); `None` before the first beat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag_ms: Option<f64>,
    /// How many seqs the page's `lastAppliedSeq` is behind the bus's newest dispatched seq.
    pub behind_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineHealth {
    /// Always `running` when the engine answers.
    pub state: String,
    pub version: String,
    pub pid: u32,
    pub uptime_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Health {
    pub engine: EngineHealth,
    pub renderer: ChildHealth,
    pub output: ChildHealth,
    /// The warm standby renderer (§2.13.3), when one runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standby: Option<ChildHealth>,
    /// The channel supervisor's state and recovery records (M1 task 8, S7a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supervisor: Option<serde_json::Value>,
    /// NDI runtime verdict (M2-D5).
    #[serde(default)]
    pub ndi: crate::outputs::NdiHealth,
    /// Per-channel format, frame counters, NDI senders and test pattern (M2-D5).
    #[serde(default)]
    pub channels: Vec<crate::outputs::ChannelHealth>,
    /// The playout engine: open show, autosave, restore offer, journal lengths (M4-D1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playout: Option<PlayoutHealth>,
    /// The RossTalk listener (M4-R, ADR 0127 §9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rosstalk: Option<RossTalkHealth>,
}

/// The `rosstalk` block (ADR 0127 §9). Unknown Take IDs asked for over RossTalk are in
/// `playout.unknownTakeIds` (D1 logs them); `unknownCount` counts commands not understood.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RossTalkHealth {
    pub enabled: bool,
    pub port: u16,
    /// `off`, `listening` or `failed`.
    pub state: String,
    /// Plain reason when `state` is `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub tcp_clients: usize,
    /// UTC ms of the last command that reached the engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_command_at: Option<u64>,
    pub unknown_count: u64,
}

/// The `playout` block (ADR 0122 §2/§5, ADR 0123 §14). Recovery presentation (standby state,
/// per-page lag) is the supervisor's, not here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayoutHealth {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<PlayoutShowHealth>,
    #[serde(default)]
    pub autosave: PlayoutAutosaveHealth,
    #[serde(default)]
    pub restore_offer_pending: bool,
    /// The last show could not be opened at start; the file was left untouched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused_show_file: Option<RefusedShowFile>,
    /// On-air instances with their journal length and the §2.13.2 warning above 50,000.
    #[serde(default)]
    pub instances: Vec<PlayoutInstanceHealth>,
    /// Take IDs asked for that no item has (UI.md §2.7), newest last.
    #[serde(default)]
    pub unknown_take_ids: Vec<UnknownTakeId>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayoutShowHealth {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayoutAutosaveHealth {
    /// `saved`, `saving` or `failing`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefusedShowFile {
    /// The file name only, never a path.
    pub file: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayoutInstanceHealth {
    pub channel: String,
    pub layer: u32,
    pub name: String,
    pub journal_len: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnknownTakeId {
    pub take_id: u16,
    pub at_utc_ms: u64,
}

#[derive(Debug, Clone)]
struct ProcessScope {
    renderer: Arc<RwLock<ChildHealth>>,
    output: Arc<RwLock<ChildHealth>>,
    standby: Arc<RwLock<Option<ChildHealth>>>,
    supervisor: Arc<RwLock<Option<serde_json::Value>>>,
    recovery: Arc<RwLock<Option<RecoveryHealth>>>,
}

/// Shared, cheaply cloned health state. Writers hold the lock only to copy small values.
#[derive(Debug, Clone)]
pub struct HealthState {
    started: Instant,
    renderer: Arc<RwLock<ChildHealth>>,
    output: Arc<RwLock<ChildHealth>>,
    standby: Arc<RwLock<Option<ChildHealth>>>,
    supervisor: Arc<RwLock<Option<serde_json::Value>>>,
    /// The channel's Recovery block (ADR 0124 §5), published by its supervisor.
    recovery: Arc<RwLock<Option<RecoveryHealth>>>,
    outputs: Arc<RwLock<crate::outputs::OutputsHealth>>,
    scopes: Arc<RwLock<std::collections::BTreeMap<String, ProcessScope>>>,
    playout: Arc<RwLock<Option<PlayoutHealth>>>,
    rosstalk: Arc<RwLock<Option<RossTalkHealth>>>,
}

impl Default for HealthState {
    fn default() -> Self {
        Self::new()
    }
}

impl HealthState {
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
            renderer: Arc::new(RwLock::new(ChildHealth::starting())),
            output: Arc::new(RwLock::new(ChildHealth::starting())),
            standby: Arc::new(RwLock::new(None)),
            supervisor: Arc::new(RwLock::new(None)),
            recovery: Arc::new(RwLock::new(None)),
            outputs: Arc::new(RwLock::new(Default::default())),
            scopes: Arc::new(RwLock::new(Default::default())),
            playout: Arc::new(RwLock::new(None)),
            rosstalk: Arc::new(RwLock::new(None)),
        }
    }

    pub fn renderer(&self) -> Arc<RwLock<ChildHealth>> {
        self.renderer.clone()
    }

    fn outputs_mut(&self, f: impl FnOnce(&mut crate::outputs::OutputsHealth)) {
        match self.outputs.write() {
            Ok(mut o) => f(&mut o),
            Err(p) => f(&mut p.into_inner()),
        }
    }

    fn outputs<T>(&self, f: impl FnOnce(&crate::outputs::OutputsHealth) -> T) -> T {
        match self.outputs.read() {
            Ok(o) => f(&o),
            Err(p) => f(&p.into_inner()),
        }
    }

    /// Register a channel's outputs (M2): its format and `OutputConfig`, before its output
    /// process reports anything.
    pub fn add_channel(&self, c: crate::outputs::ChannelOutputs) {
        self.outputs_mut(|o| o.add_channel(c));
    }

    /// Legacy top-level process fields belong to channel 1. Other supervisors share the
    /// channel output table, but never overwrite channel 1's recovery view.
    pub fn channel_scope(&self, id: &str) -> Self {
        let scoped = if id == "1" {
            self.clone()
        } else {
            Self {
                outputs: self.outputs.clone(),
                scopes: self.scopes.clone(),
                playout: self.playout.clone(),
                rosstalk: self.rosstalk.clone(),
                ..Self::new()
            }
        };
        self.scopes
            .write()
            .unwrap_or_else(|p| p.into_inner())
            .insert(
                id.into(),
                ProcessScope {
                    renderer: scoped.renderer.clone(),
                    output: scoped.output.clone(),
                    standby: scoped.standby.clone(),
                    supervisor: scoped.supervisor.clone(),
                    recovery: scoped.recovery.clone(),
                },
            );
        scoped
    }

    pub fn remove_channel(&self, id: &str) {
        self.outputs_mut(|o| o.remove_channel(id));
        self.scopes
            .write()
            .unwrap_or_else(|p| p.into_inner())
            .remove(id);
        if id == "1" {
            update(&self.renderer, |h| *h = ChildHealth::starting());
            update(&self.output, |h| *h = ChildHealth::starting());
            *self.standby.write().unwrap_or_else(|p| p.into_inner()) = None;
            *self.supervisor.write().unwrap_or_else(|p| p.into_inner()) = None;
            *self.recovery.write().unwrap_or_else(|p| p.into_inner()) = None;
        }
    }

    /// The supervisor publishes its channel's Recovery block here (ADR 0124 §5).
    pub fn publish_recovery(&self, r: RecoveryHealth) {
        match self.recovery.write() {
            Ok(mut s) => *s = Some(r),
            Err(p) => *p.into_inner() = Some(r),
        }
    }

    pub fn configure_channel(&self, id: &str, name: &str, config: noplayout_proto::OutputConfig) {
        self.outputs_mut(|o| {
            if let Some(c) = o.channel_mut(id) {
                c.set_name(name);
                c.set_config(config);
            }
        });
    }

    /// The output process's `Event::NdiRuntime` (M2-D4).
    pub fn ndi_runtime(&self, channel: &str, r: noplayout_proto::NdiRuntime) {
        self.outputs_mut(|o| o.ndi_runtime(channel, r));
    }

    /// The output process's 1 Hz `Event::OutputStats` (M2-D5).
    pub fn output_stats(&self, channel: &str, s: noplayout_proto::OutputStats) {
        let (now, utc) = (Instant::now(), crate::outputs::utc_ms());
        self.outputs_mut(|o| o.output_stats(channel, s, now, utc));
    }

    /// The channel's test-pattern flag (M2-D7); `None` for an unknown channel.
    pub fn test_pattern(&self, channel: &str) -> Option<bool> {
        self.outputs(|o| o.channel(channel).map(|c| c.test_pattern()))
    }

    pub fn set_test_pattern(&self, channel: &str, on: bool) {
        self.outputs_mut(|o| {
            if let Some(c) = o.channel_mut(channel) {
                c.set_test_pattern(on);
            }
        });
    }

    /// The channel's display name (health `channels[].name`); `None` for an unknown channel.
    pub fn channel_name(&self, channel: &str) -> Option<String> {
        self.outputs(|o| o.channel(channel).map(|c| c.name().to_owned()))
    }

    /// The supervisor publishes its active and standby renderers here (§2.13.3).
    pub fn publish_supervisor(&self, v: serde_json::Value) {
        match self.supervisor.write() {
            Ok(mut s) => *s = Some(v),
            Err(p) => *p.into_inner() = Some(v),
        }
    }

    pub fn publish_renderers(&self, active: Option<ChildHealth>, standby: Option<ChildHealth>) {
        if let Some(a) = active {
            update(&self.renderer, |h| *h = a);
        }
        match self.standby.write() {
            Ok(mut s) => *s = standby,
            Err(p) => *p.into_inner() = standby,
        }
    }

    pub fn output(&self) -> Arc<RwLock<ChildHealth>> {
        self.output.clone()
    }

    /// The playout actor publishes its block here on every change (M4-D1).
    pub fn publish_playout(&self, v: PlayoutHealth) {
        match self.playout.write() {
            Ok(mut p) => *p = Some(v),
            Err(p) => *p.into_inner() = Some(v),
        }
    }

    /// The RossTalk listener publishes its block here on every change (M4-R).
    pub fn publish_rosstalk(&self, v: RossTalkHealth) {
        match self.rosstalk.write() {
            Ok(mut p) => *p = Some(v),
            Err(p) => *p.into_inner() = Some(v),
        }
    }

    pub fn snapshot(&self) -> Health {
        let read = |slot: &Arc<RwLock<ChildHealth>>| match slot.read() {
            Ok(h) => h.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        let mut channels = self.outputs(|o| o.channels(Instant::now()));
        let scopes = self.scopes.read().unwrap_or_else(|p| p.into_inner());
        for ch in &mut channels {
            if let Some(s) = scopes.get(&ch.id) {
                ch.renderer = Some(read(&s.renderer));
                ch.output = Some(read(&s.output));
                ch.standby = s.standby.read().unwrap_or_else(|p| p.into_inner()).clone();
                ch.supervisor = s
                    .supervisor
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                ch.recovery = s.recovery.read().unwrap_or_else(|p| p.into_inner()).clone();
            }
        }
        Health {
            engine: EngineHealth {
                state: "running".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                pid: std::process::id(),
                uptime_ms: u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            },
            renderer: read(&self.renderer),
            output: read(&self.output),
            standby: match self.standby.read() {
                Ok(h) => h.clone(),
                Err(p) => p.into_inner().clone(),
            },
            supervisor: match self.supervisor.read() {
                Ok(h) => h.clone(),
                Err(p) => p.into_inner().clone(),
            },
            ndi: self.outputs(|o| o.ndi()),
            channels,
            playout: self
                .playout
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            rosstalk: self
                .rosstalk
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
        }
    }
}

/// Apply `f` to a shared child-health slot, tolerating a poisoned lock.
pub fn update(slot: &Arc<RwLock<ChildHealth>>, f: impl FnOnce(&mut ChildHealth)) {
    match slot.write() {
        Ok(mut h) => f(&mut h),
        Err(poisoned) => f(&mut poisoned.into_inner()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_health_names_order_and_removal_follow_specs() {
        let h = HealthState::new();
        let mut c = crate::outputs::ChannelOutputs::new(
            "2",
            noplayout_proto::Format::HD1080P5994,
            crate::outputs::output_config("2", |_| None),
        );
        c.set_name("Video Board");
        h.add_channel(c);
        h.add_channel(crate::outputs::ChannelOutputs::new(
            "1",
            noplayout_proto::Format::HD1080P5994,
            crate::outputs::output_config("1", |_| None),
        ));
        assert_eq!(
            h.snapshot()
                .channels
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            vec!["1", "2"]
        );
        assert_eq!(h.channel_name("2").as_deref(), Some("Video Board"));
        let other = h.channel_scope("2");
        update(&other.output(), |v| v.pid = Some(42));
        assert_eq!(h.snapshot().output.pid, None);
        h.remove_channel("2");
        assert_eq!(h.snapshot().channels.len(), 1);
        assert_eq!(h.channel_name("2"), None);
    }

    #[test]
    fn snapshot_serialises_with_snake_case_states() {
        let state = HealthState::new();
        update(&state.renderer(), |h| {
            h.state = ChildState::Ok;
            h.cef_version = Some("156.0.31".into());
        });
        let json = serde_json::to_value(state.snapshot()).unwrap();
        assert_eq!(json["engine"]["state"], "running");
        assert_eq!(json["renderer"]["state"], "ok");
        assert_eq!(json["renderer"]["cef_version"], "156.0.31");
        assert_eq!(json["output"]["state"], "starting");
        let back: Health = serde_json::from_value(json).unwrap();
        assert_eq!(back.renderer.state, ChildState::Ok);
    }

    #[test]
    fn m2_fields_are_additive_and_absent_fields_still_parse() {
        use crate::outputs::{ChannelOutputs, RuntimeState, output_config};
        use noplayout_proto::{Format, NdiRuntime, OutputStats};
        let state = HealthState::new();
        let json = serde_json::to_value(state.snapshot()).unwrap();
        assert_eq!(json["ndi"]["runtime"]["state"], "unknown");
        assert_eq!(json["channels"], serde_json::json!([]));
        // Events for an unregistered channel are harmless.
        state.output_stats("9", OutputStats::default());
        state.add_channel(ChannelOutputs::new(
            "1",
            Format::HD1080P5994,
            output_config("1", |_| None),
        ));
        state.ndi_runtime(
            "1",
            NdiRuntime::Found {
                version: "6.3.2.0".into(),
            },
        );
        state.output_stats(
            "1",
            OutputStats {
                slots: 10,
                held: 1,
                ..Default::default()
            },
        );
        state.set_test_pattern("1", true);
        assert_eq!(state.test_pattern("1"), Some(true));
        assert_eq!(state.test_pattern("2"), None);
        assert_eq!(state.channel_name("1").as_deref(), Some("Main"));
        let h = state.snapshot();
        assert_eq!(h.ndi.runtime.state, RuntimeState::Ok);
        assert_eq!(h.channels.len(), 1);
        assert_eq!(h.channels[0].frames.duplicated, 1);
        assert!(h.channels[0].test_pattern);
        // The M0/M1 shape (no `ndi`, no `channels`) still deserialises (an older app).
        let mut old = serde_json::to_value(&h).unwrap();
        old.as_object_mut().unwrap().remove("ndi");
        old.as_object_mut().unwrap().remove("channels");
        let back: Health = serde_json::from_value(old).unwrap();
        assert_eq!(back.ndi.runtime.state, RuntimeState::Unknown);
        assert!(back.channels.is_empty());
    }
}
