//! Engine side of a channel's outputs (M2): the `OutputConfig` the engine sends its output
//! process (M2-D2, PLAN §2.10.1), and the output half of the health document (M2-D5): NDI
//! runtime, format, frame counters, sender rows and the test-pattern flag, mapped from the
//! output process's `Event::NdiRuntime` and 1 Hz `Event::OutputStats`.
//!
//! The supervisor only calls [`configure`] (after `Hello` and after every respawn) and feeds
//! events into `HealthState`; everything else lives here so the recovery logic in
//! `supervisor.rs` stays untouched.
//
// TODO(M4): the settings store replaces the `NOPLAYOUT_NDI*` environment variables below
// (STATUS.md, "M2 (in progress)").

use noplayout_proto::{
    Down, FillType, Format, MonitorConfig, NdiConfig, NdiLayout, NdiRuntime, OutputConfig,
    OutputStats, SenderKind, SenderState,
};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// `NOPLAYOUT_NDI=0`: NDI output off for every channel (M2-D2).
pub const ENV_NDI: &str = "NOPLAYOUT_NDI";
/// NDI source name; default `NOPLAYOUT <channel display name>` (D-001).
pub const ENV_NDI_NAME: &str = "NOPLAYOUT_NDI_NAME";
/// `fill-alpha` (default) or `fill-key`.
pub const ENV_NDI_LAYOUT: &str = "NOPLAYOUT_NDI_LAYOUT";
/// `shaped` or `unshaped`; default `NdiLayout::default_fill_type()` (D-010).
pub const ENV_NDI_FILL: &str = "NOPLAYOUT_NDI_FILL";

/// Health reports `rate_fps: 0` once the output's 1 Hz stats are this old.
const STATS_STALE: Duration = Duration::from_secs(3);

/// Sender detail when the NDI runtime is missing (M2-D5; UI.md §6 "Error: NDI Runtime not
/// installed").
pub const RUNTIME_MISSING_DETAIL: &str = "NDI Runtime not installed";

/// The channel's display name (UI.md §1.2): channel `1` and `main` are "Main" (the default
/// channel); any other id is shown with its first letter in upper case.
pub fn display_name(channel: &str) -> String {
    match channel {
        "1" | "main" | "Main" => "Main".to_owned(),
        other => {
            let mut c = other.chars();
            match c.next() {
                Some(first) => first.to_uppercase().chain(c).collect(),
                None => String::new(),
            }
        }
    }
}

/// Build the channel's `OutputConfig` from the environment (M2-D2).
pub fn output_config_from_env(channel: &str) -> OutputConfig {
    output_config(channel, |k| std::env::var(k).ok())
}

/// [`output_config_from_env`] with an injectable environment (tests).
pub fn output_config(channel: &str, env: impl Fn(&str) -> Option<String>) -> OutputConfig {
    let ndi = if env(ENV_NDI).is_some_and(|v| v.trim() == "0") {
        None
    } else {
        let layout = match env(ENV_NDI_LAYOUT).as_deref().map(str::trim) {
            Some("fill-key") | Some("fill_key") | Some("fillkey") => NdiLayout::FillKey,
            Some("fill-alpha") | Some("fill_alpha") | Some("fillalpha") | None | Some("") => {
                NdiLayout::FillAlpha
            }
            Some(other) => {
                tracing::warn!("ignoring a bad {ENV_NDI_LAYOUT}={other}; using fill-alpha");
                NdiLayout::FillAlpha
            }
        };
        let fill_type = match env(ENV_NDI_FILL).as_deref().map(str::trim) {
            Some("shaped") => FillType::Shaped,
            Some("unshaped") => FillType::Unshaped,
            None | Some("") => layout.default_fill_type(),
            Some(other) => {
                tracing::warn!("ignoring a bad {ENV_NDI_FILL}={other}; using the layout default");
                layout.default_fill_type()
            }
        };
        let name = env(ENV_NDI_NAME)
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("NOPLAYOUT {}", display_name(channel)));
        Some(NdiConfig {
            name,
            layout,
            fill_type,
        })
    };
    OutputConfig {
        ndi,
        monitor: MonitorConfig::default(),
    }
}

/// Send `Down::ConfigureOutput` (idempotent; M2-D2). Called after the output's `Hello` and after
/// every respawn. Returns whether the message was sent.
pub async fn configure(output: &crate::children::ChildHandle, config: &OutputConfig) -> bool {
    if let Err(e) = output.send(Down::ConfigureOutput(config.clone())).await {
        tracing::error!("cannot configure the output process: {e}");
        false
    } else {
        tracing::info!(
            ndi = ?config.ndi.as_ref().map(|n| (&n.name, n.layout, n.fill_type)),
            "output configured"
        );
        true
    }
}

/// A request from an API route to the channel's output process, carried out by the supervisor.
#[derive(Debug)]
pub enum Request {
    /// `POST /api/v1/outputs/ndi/check` → `Down::NdiCheckAgain` (M2-D4).
    NdiCheckAgain {
        channel: String,
        reply: tokio::sync::oneshot::Sender<Result<(), String>>,
    },
}

/// `"1080p59.94"`, `"1080p50"`, `"2160p29.97"` (UI.md §1.1).
pub fn format_label(f: &Format) -> String {
    let fps = f64::from(f.rate_num) / f64::from(f.rate_den.max(1));
    let rate = if (fps - fps.round()).abs() < 1e-6 {
        format!("{}", fps.round() as u64)
    } else {
        format!("{fps:.2}")
    };
    format!("{}p{rate}", f.height)
}

fn nominal_fps(f: &Format) -> f64 {
    round2(f64::from(f.rate_num) / f64::from(f.rate_den.max(1)))
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// `ndi.runtime.state` (M2-D5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeState {
    Ok,
    Missing,
    #[default]
    Unknown,
}

/// `ndi.runtime` (M2-D5): the latest `Event::NdiRuntime` from any output process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RuntimeHealth {
    pub state: RuntimeState,
    pub version: Option<String>,
    #[serde(default)]
    pub searched: Vec<String>,
    pub detail: Option<String>,
    pub install_url: Option<String>,
}

impl RuntimeHealth {
    pub fn from_event(r: &NdiRuntime) -> Self {
        match r {
            NdiRuntime::Found { version } => RuntimeHealth {
                state: RuntimeState::Ok,
                version: Some(version.clone()),
                ..Default::default()
            },
            NdiRuntime::Missing {
                searched,
                detail,
                install_url,
            } => RuntimeHealth {
                state: RuntimeState::Missing,
                version: None,
                searched: searched.clone(),
                detail: Some(detail.clone()),
                install_url: Some(install_url.clone()),
            },
        }
    }
}

/// Top-level `ndi` of the health document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NdiHealth {
    pub runtime: RuntimeHealth,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormatHealth {
    pub width: u32,
    pub height: u32,
    pub rate_num: u32,
    pub rate_den: u32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FramesHealth {
    /// Slots per second measured over the last 1 Hz stats interval; 0 while no stats arrive.
    pub rate_fps: f64,
    pub nominal_fps: f64,
    /// `slots_skipped`: the pacer could not make the slot.
    pub dropped: u64,
    /// `held`: the slot resent the previous paint.
    pub duplicated: u64,
    pub last_drop_utc_ms: Option<u64>,
    pub submit_blocked: u64,
    pub pair_partial: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutHealth {
    FillAlpha,
    FillKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillTypeHealth {
    Shaped,
    Unshaped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SenderKindHealth {
    FillAlpha,
    Fill,
    Key,
}

/// Sender light (UI.md §6): green `sending`, amber `waiting`, red `error`, `slow` (K5 warning),
/// `off` (configured, not running yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SenderStateHealth {
    Sending,
    Waiting,
    Slow,
    Error,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderHealth {
    pub name: String,
    pub kind: SenderKindHealth,
    pub state: SenderStateHealth,
    pub receivers: u32,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelNdiHealth {
    pub enabled: bool,
    pub layout: Option<LayoutHealth>,
    pub fill_type: Option<FillTypeHealth>,
    pub senders: Vec<SenderHealth>,
}

/// One entry of `channels` (M2-D5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChannelHealth {
    pub id: String,
    pub name: String,
    pub format: FormatHealth,
    pub frames: FramesHealth,
    pub ndi: ChannelNdiHealth,
    pub test_pattern: bool,
    /// Exact process scope, populated by HealthState rather than copied from channel 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renderer: Option<crate::health::ChildHealth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<crate::health::ChildHealth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standby: Option<crate::health::ChildHealth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supervisor: Option<serde_json::Value>,
    /// The Health Recovery block (UI.md §6; ADR 0124 §5), from the channel's supervisor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<crate::health::RecoveryHealth>,
}

fn kind(k: SenderKind) -> SenderKindHealth {
    match k {
        SenderKind::FillAlpha => SenderKindHealth::FillAlpha,
        SenderKind::Fill => SenderKindHealth::Fill,
        SenderKind::Key => SenderKindHealth::Key,
    }
}

fn state(s: SenderState) -> SenderStateHealth {
    match s {
        SenderState::Sending => SenderStateHealth::Sending,
        SenderState::Waiting => SenderStateHealth::Waiting,
        SenderState::Slow => SenderStateHealth::Slow,
        SenderState::Error => SenderStateHealth::Error,
    }
}

/// What the engine knows about one channel's outputs; owned by `HealthState`.
#[derive(Debug, Clone)]
pub struct ChannelOutputs {
    id: String,
    name: String,
    format: Format,
    config: OutputConfig,
    runtime: Option<NdiRuntime>,
    stats: Option<(OutputStats, Instant)>,
    rate_fps: f64,
    last_drop_utc_ms: Option<u64>,
    test_pattern: bool,
}

impl ChannelOutputs {
    pub fn new(id: &str, format: Format, config: OutputConfig) -> Self {
        Self {
            id: id.to_owned(),
            name: display_name(id),
            format,
            config,
            runtime: None,
            stats: None,
            rate_fps: 0.0,
            last_drop_utc_ms: None,
            test_pattern: false,
        }
    }

    pub fn set_name(&mut self, name: &str) {
        self.name = name.to_owned();
    }

    /// A changed output config starts the sender set over, so its stats start over too; a
    /// rename-only reconfigure re-applies the same config and keeps them (R3-11).
    pub fn set_config(&mut self, config: OutputConfig) {
        if self.config != config {
            self.stats = None;
            self.rate_fps = 0.0;
        }
        self.config = config;
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn config(&self) -> &OutputConfig {
        &self.config
    }

    pub fn runtime(&self) -> Option<&NdiRuntime> {
        self.runtime.as_ref()
    }

    pub fn test_pattern(&self) -> bool {
        self.test_pattern
    }

    pub fn set_test_pattern(&mut self, on: bool) {
        self.test_pattern = on;
    }

    pub fn apply_runtime(&mut self, r: NdiRuntime) {
        self.runtime = Some(r);
    }

    /// Fold one 1 Hz `OutputStats` in at `now` (`utc_ms` stamps a new drop).
    pub fn apply_stats(&mut self, s: OutputStats, now: Instant, utc_ms: u64) {
        if let Some((prev, at)) = &self.stats {
            let secs = now.saturating_duration_since(*at).as_secs_f64();
            // Counters restart with a respawned output process (`slots` falls back).
            let slots = s.slots.saturating_sub(prev.slots);
            self.rate_fps = if secs > 0.0 && s.slots >= prev.slots {
                round2(slots as f64 / secs)
            } else {
                0.0
            };
            if s.slots_skipped > prev.slots_skipped {
                self.last_drop_utc_ms = Some(utc_ms);
            }
        } else if s.slots_skipped > 0 {
            self.last_drop_utc_ms = Some(utc_ms);
        }
        self.stats = Some((s, now));
    }

    fn senders(&self) -> Vec<SenderHealth> {
        let Some(cfg) = &self.config.ndi else {
            return vec![];
        };
        let live: &[noplayout_proto::NdiSenderStats] = self
            .stats
            .as_ref()
            .map(|(s, _)| s.ndi.as_slice())
            .unwrap_or(&[]);
        let missing = matches!(self.runtime, Some(NdiRuntime::Missing { .. }));
        let mut rows: Vec<SenderHealth> = cfg
            .senders()
            .into_iter()
            .map(|(name, k)| match live.iter().find(|s| s.name == name) {
                Some(s) => SenderHealth {
                    name,
                    kind: kind(s.kind),
                    state: state(s.state),
                    receivers: s.receivers,
                    detail: s.detail.clone(),
                },
                None if missing => SenderHealth {
                    name,
                    kind: kind(k),
                    state: SenderStateHealth::Error,
                    receivers: 0,
                    detail: Some(RUNTIME_MISSING_DETAIL.to_owned()),
                },
                None => SenderHealth {
                    name,
                    kind: kind(k),
                    state: SenderStateHealth::Off,
                    receivers: 0,
                    detail: None,
                },
            })
            .collect();
        // Senders the output still runs under an older config (a rename in flight).
        for s in live {
            if !rows.iter().any(|r| r.name == s.name) {
                rows.push(SenderHealth {
                    name: s.name.clone(),
                    kind: kind(s.kind),
                    state: state(s.state),
                    receivers: s.receivers,
                    detail: s.detail.clone(),
                });
            }
        }
        rows
    }

    /// The channel's health entry as of `now`.
    pub fn health(&self, now: Instant) -> ChannelHealth {
        let stats = self.stats.as_ref();
        let fresh = stats.is_some_and(|(_, at)| now.saturating_duration_since(*at) < STATS_STALE);
        let counters = stats.map(|(s, _)| s);
        ChannelHealth {
            id: self.id.clone(),
            name: self.name.clone(),
            format: FormatHealth {
                width: self.format.width,
                height: self.format.height,
                rate_num: self.format.rate_num,
                rate_den: self.format.rate_den,
                label: format_label(&self.format),
            },
            frames: FramesHealth {
                rate_fps: if fresh { self.rate_fps } else { 0.0 },
                nominal_fps: nominal_fps(&self.format),
                dropped: counters.map_or(0, |s| s.slots_skipped),
                duplicated: counters.map_or(0, |s| s.held),
                last_drop_utc_ms: self.last_drop_utc_ms,
                submit_blocked: counters.map_or(0, |s| s.submit_blocked),
                pair_partial: counters.map_or(0, |s| s.pair_partial),
            },
            ndi: ChannelNdiHealth {
                enabled: self.config.ndi.is_some(),
                layout: self.config.ndi.as_ref().map(|n| match n.layout {
                    NdiLayout::FillAlpha => LayoutHealth::FillAlpha,
                    NdiLayout::FillKey => LayoutHealth::FillKey,
                }),
                fill_type: self.config.ndi.as_ref().map(|n| match n.fill_type {
                    FillType::Shaped => FillTypeHealth::Shaped,
                    FillType::Unshaped => FillTypeHealth::Unshaped,
                }),
                senders: self.senders(),
            },
            test_pattern: self.test_pattern,
            renderer: None,
            output: None,
            standby: None,
            supervisor: None,
            recovery: None,
        }
    }
}

/// Every channel's outputs plus the engine-wide NDI runtime verdict.
#[derive(Debug, Clone, Default)]
pub struct OutputsHealth {
    channels: Vec<ChannelOutputs>,
    runtime: Option<NdiRuntime>,
}

impl OutputsHealth {
    pub fn add_channel(&mut self, c: ChannelOutputs) {
        self.channels.retain(|x| x.id != c.id);
        self.channels.push(c);
        self.channels.sort_by(|a, b| a.id.cmp(&b.id));
    }

    pub fn remove_channel(&mut self, id: &str) {
        self.channels.retain(|c| c.id != id);
    }

    pub fn channel(&self, id: &str) -> Option<&ChannelOutputs> {
        self.channels.iter().find(|c| c.id == id)
    }

    pub fn channel_mut(&mut self, id: &str) -> Option<&mut ChannelOutputs> {
        self.channels.iter_mut().find(|c| c.id == id)
    }

    /// `Event::NdiRuntime` from the channel's output process.
    pub fn ndi_runtime(&mut self, channel: &str, r: NdiRuntime) {
        if let Some(c) = self.channel_mut(channel) {
            c.apply_runtime(r.clone());
        }
        self.runtime = Some(r);
    }

    pub fn output_stats(&mut self, channel: &str, s: OutputStats, now: Instant, utc_ms: u64) {
        if let Some(c) = self.channel_mut(channel) {
            c.apply_stats(s, now, utc_ms);
        }
    }

    pub fn ndi(&self) -> NdiHealth {
        NdiHealth {
            runtime: self
                .runtime
                .as_ref()
                .map(RuntimeHealth::from_event)
                .unwrap_or_default(),
        }
    }

    pub fn channels(&self, now: Instant) -> Vec<ChannelHealth> {
        self.channels.iter().map(|c| c.health(now)).collect()
    }
}

/// Milliseconds since the Unix epoch, for `last_drop_utc_ms`.
pub fn utc_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use noplayout_proto::NdiSenderStats;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn config_defaults_follow_m2_d2() {
        let c = output_config("1", env(&[]));
        let ndi = c.ndi.expect("NDI on by default");
        assert_eq!(ndi.name, "NOPLAYOUT Main");
        assert_eq!(ndi.layout, NdiLayout::FillAlpha);
        assert_eq!(ndi.fill_type, FillType::Unshaped);
        assert_eq!(c.monitor, MonitorConfig::default());
        assert_eq!(
            output_config("main", env(&[])).ndi.unwrap().name,
            "NOPLAYOUT Main"
        );
        assert_eq!(
            output_config("video-board", env(&[])).ndi.unwrap().name,
            "NOPLAYOUT Video-board"
        );
    }

    #[test]
    fn config_reads_every_variable() {
        assert!(output_config("1", env(&[(ENV_NDI, "0")])).ndi.is_none());
        let c = output_config(
            "1",
            env(&[(ENV_NDI_NAME, " Studio A "), (ENV_NDI_LAYOUT, "fill-key")]),
        )
        .ndi
        .unwrap();
        assert_eq!(c.name, "Studio A");
        assert_eq!(c.layout, NdiLayout::FillKey);
        assert_eq!(
            c.fill_type,
            FillType::Shaped,
            "fill-key defaults to shaped (D-010)"
        );
        assert_eq!(
            c.senders(),
            vec![
                ("Studio A FILL".to_string(), SenderKind::Fill),
                ("Studio A KEY".to_string(), SenderKind::Key)
            ]
        );
        let c = output_config(
            "1",
            env(&[(ENV_NDI_LAYOUT, "fill-key"), (ENV_NDI_FILL, "unshaped")]),
        )
        .ndi
        .unwrap();
        assert_eq!(c.fill_type, FillType::Unshaped);
        let c = output_config("1", env(&[(ENV_NDI_FILL, "shaped")]))
            .ndi
            .unwrap();
        assert_eq!(
            (c.layout, c.fill_type),
            (NdiLayout::FillAlpha, FillType::Shaped)
        );
        // Bad values fall back to the defaults instead of refusing to start.
        let c = output_config(
            "1",
            env(&[(ENV_NDI_LAYOUT, "sideways"), (ENV_NDI_FILL, "x")]),
        )
        .ndi
        .unwrap();
        assert_eq!(
            (c.layout, c.fill_type),
            (NdiLayout::FillAlpha, FillType::Unshaped)
        );
    }

    #[test]
    fn format_labels() {
        assert_eq!(format_label(&Format::HD1080P5994), "1080p59.94");
        let f = |h, n, d| Format {
            width: 1920,
            height: h,
            rate_num: n,
            rate_den: d,
        };
        assert_eq!(format_label(&f(1080, 50, 1)), "1080p50");
        assert_eq!(format_label(&f(1080, 30000, 1001)), "1080p29.97");
        assert_eq!(format_label(&f(720, 60000, 1001)), "720p59.94");
        assert_eq!(format_label(&f(2160, 25, 1)), "2160p25");
        assert_eq!(nominal_fps(&Format::HD1080P5994), 59.94);
    }

    fn stats(slots: u64, skipped: u64, held: u64, ndi: Vec<NdiSenderStats>) -> OutputStats {
        OutputStats {
            slots,
            held,
            slots_skipped: skipped,
            ndi,
            ..Default::default()
        }
    }

    fn sender(name: &str, state: SenderState, receivers: u32) -> NdiSenderStats {
        NdiSenderStats {
            name: name.into(),
            kind: SenderKind::FillAlpha,
            state,
            receivers,
            submitted: 0,
            detail: None,
        }
    }

    #[test]
    fn health_before_any_stats_or_runtime_verdict() {
        let c = ChannelOutputs::new("1", Format::HD1080P5994, output_config("1", env(&[])));
        let h = c.health(Instant::now());
        assert_eq!((h.id.as_str(), h.name.as_str()), ("1", "Main"));
        assert_eq!(h.format.label, "1080p59.94");
        assert_eq!(h.frames.rate_fps, 0.0);
        assert_eq!(h.frames.nominal_fps, 59.94);
        assert_eq!((h.frames.dropped, h.frames.duplicated), (0, 0));
        assert_eq!(h.frames.last_drop_utc_ms, None);
        assert!(h.ndi.enabled);
        assert_eq!(h.ndi.layout, Some(LayoutHealth::FillAlpha));
        assert_eq!(h.ndi.fill_type, Some(FillTypeHealth::Unshaped));
        assert_eq!(h.ndi.senders.len(), 1);
        assert_eq!(h.ndi.senders[0].name, "NOPLAYOUT Main");
        assert_eq!(h.ndi.senders[0].state, SenderStateHealth::Off);
        assert!(!h.test_pattern);
        let json = serde_json::to_value(&h).unwrap();
        assert_eq!(json["ndi"]["senders"][0]["kind"], "fill_alpha");
        assert_eq!(json["ndi"]["senders"][0]["state"], "off");
        assert_eq!(json["ndi"]["layout"], "fill_alpha");
        assert_eq!(json["ndi"]["fill_type"], "unshaped");
    }

    #[test]
    fn frame_rate_dropped_duplicated_and_last_drop_from_stats() {
        let mut c = ChannelOutputs::new("1", Format::HD1080P5994, output_config("1", env(&[])));
        let t0 = Instant::now();
        c.apply_stats(stats(1000, 0, 2, vec![]), t0, 1_000);
        let h = c.health(t0);
        assert_eq!(h.frames.rate_fps, 0.0, "one sample gives no rate yet");
        assert_eq!(h.frames.duplicated, 2);
        let t1 = t0 + Duration::from_secs(1);
        c.apply_stats(stats(1060, 0, 2, vec![]), t1, 2_000);
        assert_eq!(c.health(t1).frames.rate_fps, 60.0);
        assert_eq!(c.health(t1).frames.last_drop_utc_ms, None);
        // A drop: `slots_skipped` rises; the time is the stats' arrival.
        let t2 = t1 + Duration::from_millis(1001);
        c.apply_stats(stats(1119, 1, 3, vec![]), t2, 3_000);
        let h = c.health(t2);
        assert_eq!(h.frames.rate_fps, 58.94);
        assert_eq!((h.frames.dropped, h.frames.duplicated), (1, 3));
        assert_eq!(h.frames.last_drop_utc_ms, Some(3_000));
        // No new drop: the timestamp stays.
        let t3 = t2 + Duration::from_secs(1);
        c.apply_stats(stats(1179, 1, 3, vec![]), t3, 4_000);
        assert_eq!(c.health(t3).frames.last_drop_utc_ms, Some(3_000));
        // Stale stats (the output died): the rate reads 0, the counters stay.
        let h = c.health(t3 + STATS_STALE);
        assert_eq!(h.frames.rate_fps, 0.0);
        assert_eq!(h.frames.dropped, 1);
        // A respawned output restarts its counters: no negative rate.
        let t4 = t3 + Duration::from_secs(1);
        c.apply_stats(stats(30, 0, 0, vec![]), t4, 5_000);
        assert_eq!(c.health(t4).frames.rate_fps, 0.0);
    }

    /// R3-11: a rename-only reconfigure re-applies the same output config; the NDI stats and
    /// rate survive it. A real config change still resets them.
    #[test]
    fn same_config_keeps_stats_but_a_changed_config_resets_them() {
        let config = output_config("1", env(&[]));
        let mut c = ChannelOutputs::new("1", Format::HD1080P5994, config.clone());
        let t0 = Instant::now();
        c.apply_stats(stats(1000, 0, 0, vec![]), t0, 1_000);
        let t1 = t0 + Duration::from_secs(1);
        c.apply_stats(stats(1060, 0, 0, vec![]), t1, 2_000);
        assert_eq!(c.health(t1).frames.rate_fps, 60.0);
        c.set_name("Video Board");
        c.set_config(config.clone());
        assert_eq!(
            c.health(t1).frames.rate_fps,
            60.0,
            "same config: stats kept"
        );
        let mut changed = config;
        changed.ndi.as_mut().unwrap().name = "Other".into();
        c.set_config(changed);
        assert_eq!(c.health(t1).frames.rate_fps, 0.0, "new config: stats reset");
    }

    #[test]
    fn senders_follow_stats_and_receivers_changing() {
        let mut c = ChannelOutputs::new("1", Format::HD1080P5994, output_config("1", env(&[])));
        let t = Instant::now();
        c.apply_runtime(NdiRuntime::Found {
            version: "6.3.2.0".into(),
        });
        c.apply_stats(
            stats(
                60,
                0,
                0,
                vec![sender("NOPLAYOUT Main", SenderState::Waiting, 0)],
            ),
            t,
            0,
        );
        let s = &c.health(t).ndi.senders[0];
        assert_eq!((s.state, s.receivers), (SenderStateHealth::Waiting, 0));
        c.apply_stats(
            stats(
                120,
                0,
                0,
                vec![sender("NOPLAYOUT Main", SenderState::Sending, 2)],
            ),
            t + Duration::from_secs(1),
            0,
        );
        let s = &c.health(t).ndi.senders[0];
        assert_eq!((s.state, s.receivers), (SenderStateHealth::Sending, 2));
        c.apply_stats(
            stats(
                180,
                0,
                0,
                vec![sender("NOPLAYOUT Main", SenderState::Sending, 1)],
            ),
            t + Duration::from_secs(2),
            0,
        );
        assert_eq!(c.health(t).ndi.senders[0].receivers, 1);
        let json = serde_json::to_value(c.health(t)).unwrap();
        assert_eq!(json["ndi"]["senders"][0]["state"], "sending");
    }

    #[test]
    fn runtime_missing_turns_configured_senders_red_with_the_install_link() {
        let mut outputs = OutputsHealth::default();
        outputs.add_channel(ChannelOutputs::new(
            "1",
            Format::HD1080P5994,
            output_config("1", env(&[(ENV_NDI_LAYOUT, "fill-key")])),
        ));
        assert_eq!(outputs.ndi().runtime.state, RuntimeState::Unknown);
        outputs.ndi_runtime(
            "1",
            NdiRuntime::Missing {
                searched: vec!["/usr/local/lib/libndi.dylib".into()],
                detail: "library not found".into(),
                install_url: "https://ndi.link/NDIRedistV6Apple".into(),
            },
        );
        let ndi = outputs.ndi();
        assert_eq!(ndi.runtime.state, RuntimeState::Missing);
        assert_eq!(
            ndi.runtime.install_url.as_deref(),
            Some("https://ndi.link/NDIRedistV6Apple")
        );
        assert_eq!(ndi.runtime.searched.len(), 1);
        let json = serde_json::to_value(&ndi).unwrap();
        assert_eq!(json["runtime"]["state"], "missing");
        assert!(json["runtime"]["version"].is_null());
        let ch = &outputs.channels(Instant::now())[0];
        assert_eq!(ch.ndi.senders.len(), 2);
        for (s, kind) in ch
            .ndi
            .senders
            .iter()
            .zip([SenderKindHealth::Fill, SenderKindHealth::Key])
        {
            assert_eq!(s.state, SenderStateHealth::Error);
            assert_eq!(s.detail.as_deref(), Some(RUNTIME_MISSING_DETAIL));
            assert_eq!(s.kind, kind);
        }
        assert_eq!(ch.ndi.senders[0].name, "NOPLAYOUT Main FILL");
        assert_eq!(ch.ndi.senders[1].name, "NOPLAYOUT Main KEY");
        // Check again found it: the verdict flips and senders go back to "off" until stats
        // report them.
        outputs.ndi_runtime(
            "1",
            NdiRuntime::Found {
                version: "6.3.2.0".into(),
            },
        );
        assert_eq!(outputs.ndi().runtime.state, RuntimeState::Ok);
        assert_eq!(outputs.ndi().runtime.version.as_deref(), Some("6.3.2.0"));
        assert!(
            outputs.channels(Instant::now())[0]
                .ndi
                .senders
                .iter()
                .all(|s| s.state == SenderStateHealth::Off)
        );
    }

    #[test]
    fn ndi_off_has_no_sender_rows() {
        let c = ChannelOutputs::new(
            "1",
            Format::HD1080P5994,
            output_config("1", env(&[(ENV_NDI, "0")])),
        );
        let h = c.health(Instant::now());
        assert!(!h.ndi.enabled);
        assert_eq!(h.ndi.layout, None);
        assert!(h.ndi.senders.is_empty());
        let json = serde_json::to_value(&h).unwrap();
        assert!(json["ndi"]["layout"].is_null());
    }

    #[test]
    fn display_names() {
        assert_eq!(display_name("1"), "Main");
        assert_eq!(display_name("main"), "Main");
        assert_eq!(display_name("board"), "Board");
        assert_eq!(display_name(""), "");
    }
}
