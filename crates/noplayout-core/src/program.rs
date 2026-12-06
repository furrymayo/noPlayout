//! Opening a channel's program page in a renderer (PLAN §2.4, §2.14, E-046): a fresh
//! incarnation and single-use page token on the host bus, the paint ring name recorded before
//! the renderer creates it, then `Configure`.

use crate::children::ChildHandle;
use crate::hostbus::HostBus;
use noplayout_frames::shm::Registry;
use noplayout_proto::{Down, DriveMode, Format, RendererConfig};

/// Environment override for the drive mode (`A` or `B`); mode A is preferred (PLAN §5.2).
pub const ENV_DRIVE_MODE: &str = "NOPLAYOUT_DRIVE_MODE";

pub fn drive_mode_from_env() -> DriveMode {
    match std::env::var(ENV_DRIVE_MODE).ok().as_deref() {
        Some("B" | "b") => DriveMode::B,
        _ => DriveMode::A,
    }
}

/// Dev/harness override of the channel rate, `NOPLAYOUT_RATE=50` or `60000/1001` (the output
/// process reads the same variable). Until channels have a configured format (M2), 1080p59.94.
pub const ENV_RATE: &str = "NOPLAYOUT_RATE";

pub fn format_from_env() -> noplayout_proto::Format {
    format_with_env(|k| std::env::var(k).ok())
}

/// The M2 rate parser, shared with channel-spec startup without mutating the environment.
pub(crate) fn format_with_env(env: impl Fn(&str) -> Option<String>) -> noplayout_proto::Format {
    let mut f = noplayout_proto::Format::HD1080P5994;
    if let Some(v) = env(ENV_RATE) {
        let (n, d) = v.split_once('/').unwrap_or((&v, "1"));
        match (n.parse::<u32>(), d.parse::<u32>()) {
            (Ok(n), Ok(d)) if n > 0 && d > 0 => (f.rate_num, f.rate_den) = (n, d),
            _ => tracing::warn!("ignoring a bad {ENV_RATE}={v}"),
        }
    }
    f
}

/// Mode-A begin-frame lead as a multiple of the frame period (PLAN §5.2 "one frame to start;
/// S1 tunes it"): the renderer issues slot k's begin-frame at `T_k − lead`. **Default 1.25**
/// (ADR 0107, D-047, 2026-12-05; 1.0 before). Why: the CEF pump guard (ADR 0106) defers a pump
/// requested within 10.5 ms of the next begin-frame to that begin-frame + 0.5 ms; at lead 1.0
/// the next begin-frame is `T_k` itself, so a paint whose pump request lands at the guard's edge
/// is delivered ~2.7 ms after the output's cut-off (`T_k − 1 ms`) and the slot is held — a cliff
/// read directly in S1b run 7 (both default-lead repeats) and D-043 run 2. At 1.25 the next
/// begin-frame is `T_k − 4.17 ms` and the deferred paint publishes ~1.6 ms before the cut-off;
/// D-043 run 3 (two minis) passed with 0 repeats at 1.25. Accepted range 0.5–1.4 (above ~1.4 a
/// paint lands before the previous slot's cut-off and airs a slot early); outside it, or junk,
/// → 1.25 with a warning. The kit's `+lead100` token runs the old value for an A/B.
pub const ENV_BEGIN_FRAME_LEAD_PERIODS: &str = "NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS";

/// The begin-frame lead in nanoseconds for `period_ns`, from [`ENV_BEGIN_FRAME_LEAD_PERIODS`].
pub fn begin_frame_lead_ns(period_ns: u64) -> u64 {
    lead_ns_from(
        std::env::var(ENV_BEGIN_FRAME_LEAD_PERIODS).ok().as_deref(),
        period_ns,
    )
}

/// ADR 0107 / D-047: the lead when `NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS` is unset or junk.
pub const DEFAULT_BEGIN_FRAME_LEAD_PERIODS: f64 = 1.25;

fn default_lead_ns(period_ns: u64) -> u64 {
    (period_ns as f64 * DEFAULT_BEGIN_FRAME_LEAD_PERIODS).round() as u64
}

fn lead_ns_from(value: Option<&str>, period_ns: u64) -> u64 {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => default_lead_ns(period_ns),
        Some(v) => match v.parse::<f64>() {
            Ok(x) if (0.5..=1.4).contains(&x) => (period_ns as f64 * x).round() as u64,
            _ => {
                tracing::warn!(
                    "ignoring a bad {ENV_BEGIN_FRAME_LEAD_PERIODS}={v} (0.5–1.4); lead {DEFAULT_BEGIN_FRAME_LEAD_PERIODS}"
                );
                default_lead_ns(period_ns)
            }
        },
    }
}

/// A page token: two UUIDv7 bodies (148 random bits), alphabet `[0-9a-f]`.
pub fn page_token() -> String {
    format!("{}{}", crate::new_token(), crate::new_token())
}

/// The program page URL on this engine.
pub fn program_url(port: u16, channel: &str) -> String {
    format!("http://127.0.0.1:{port}/host/renderer.html?channel={channel}&role=program")
}

/// The preview page URL on this engine's private renderer origin (PLAN §2.10.2 role page,
/// ADR 0124 §2): `/out/<ch>/preview`, which the engine serves as the host runtime in role
/// `preview`. Only a standby's `Configure` carries it.
pub fn preview_url(port: u16, channel: &str) -> String {
    format!("http://127.0.0.1:{port}/out/{channel}/preview")
}

#[derive(Debug, Clone)]
pub struct Opened {
    pub inc: u64,
    pub ring: String,
}

pub struct ProgramSpec<'a> {
    pub channel: &'a str,
    pub run: &'a str,
    pub port: u16,
    pub format: Format,
    pub mode: DriveMode,
    pub epoch_mono_ns: u64,
    pub active: bool,
}

/// Program startup keeps its diagnostic error separate from settings-facing copy.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("no channel {0}")]
    MissingChannel(String),
    #[error("{0}")]
    Incarnation(#[source] crate::hostbus::BusError),
    #[error("cannot record ring {ring}: {source}")]
    Record {
        ring: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{0}")]
    Configure(String),
}

impl OpenError {
    pub(crate) fn plain_reason(&self) -> String {
        match self {
            Self::MissingChannel(_) => "the channel is no longer available".into(),
            Self::Incarnation(_) => {
                "the channel stopped before its picture could be prepared".into()
            }
            Self::Record { source, .. } => format!(
                "could not save the picture buffer record: {}",
                crate::children::plain_io_reason(source.kind())
            ),
            Self::Configure(_) => {
                "the renderer disconnected before it could receive its settings".into()
            }
        }
    }
}

/// Give `renderer` its program page. With `active`, the new incarnation becomes authoritative.
pub async fn open(
    bus: &HostBus,
    registry: &Registry,
    renderer: &ChildHandle,
    spec: ProgramSpec<'_>,
) -> Result<Opened, OpenError> {
    let ch = bus
        .channel(spec.channel)
        .ok_or_else(|| OpenError::MissingChannel(spec.channel.into()))?;
    let token = page_token();
    let inc = ch
        .new_incarnation(token.clone())
        .await
        .map_err(OpenError::Incarnation)?;
    let ring = noplayout_frames::ring_name(spec.run, spec.channel, inc);
    registry.record(&ring).map_err(|source| {
        tracing::error!(
            channel = spec.channel,
            registry = %registry.path().display(),
            ring,
            error = %source,
            "cannot record program ring"
        );
        OpenError::Record {
            ring: ring.clone(),
            source,
        }
    })?;
    let period = noplayout_frames::clock::Rate {
        num: spec.format.rate_num,
        den: spec.format.rate_den,
    }
    .period_ns();
    let lead_ns = begin_frame_lead_ns(period);
    if lead_ns != period {
        tracing::info!(
            "begin-frame lead {} periods ({lead_ns} ns) from {ENV_BEGIN_FRAME_LEAD_PERIODS}",
            lead_ns as f64 / period as f64
        );
    }
    renderer
        .send(Down::Configure(RendererConfig {
            format: spec.format,
            mode: spec.mode,
            epoch_mono_ns: spec.epoch_mono_ns,
            // PLAN §5.2 "one frame to start; S1 tunes it": 1.25 periods since ADR 0107 (D-047).
            lead_ns,
            url: program_url(spec.port, spec.channel),
            page_inc: inc,
            page_token: token,
            ring: ring.clone(),
            active: spec.active,
            // ADR 0124 §1–2: the preview browser lives in the standby slot only. An active
            // renderer never hosts one, so an active `Configure` carries no URL to open.
            preview_url: (!spec.active).then(|| preview_url(spec.port, spec.channel)),
        }))
        .await
        .map_err(OpenError::Configure)?;
    if spec.active {
        ch.promote(inc).await;
    }
    Ok(Opened { inc, ring })
}

#[cfg(test)]
mod tests {
    /// The begin-frame lead knob: unset/empty → one period; a ratio in 0.5–1.4 scales it; out
    /// of range or junk → one period (the default is never widened by a typo).
    #[test]
    fn begin_frame_lead_knob_defaults_scales_and_rejects_junk() {
        let p = 16_683_333;
        let d = 20_854_166; // 1.25 periods (ADR 0107, D-047)
        assert_eq!(super::DEFAULT_BEGIN_FRAME_LEAD_PERIODS, 1.25);
        assert_eq!(super::lead_ns_from(None, p), d);
        assert_eq!(super::lead_ns_from(Some(""), p), d);
        assert_eq!(super::lead_ns_from(Some(" 1.25 "), p), d);
        assert_eq!(super::lead_ns_from(Some("1"), p), p);
        assert_eq!(super::lead_ns_from(Some("1.00"), p), p);
        assert_eq!(super::lead_ns_from(Some("0.5"), p), 8_341_667);
        assert_eq!(super::lead_ns_from(Some("1.5"), p), d);
        assert_eq!(super::lead_ns_from(Some("0"), p), d);
        assert_eq!(super::lead_ns_from(Some("-1"), p), d);
        assert_eq!(super::lead_ns_from(Some("two"), p), d);
    }

    #[test]
    fn page_token_alphabet_and_url() {
        let t = super::page_token();
        assert_eq!(t.len(), 64);
        assert!(t.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(
            super::program_url(8686, "1"),
            "http://127.0.0.1:8686/host/renderer.html?channel=1&role=program"
        );
        assert_eq!(
            super::preview_url(8686, "2"),
            "http://127.0.0.1:8686/out/2/preview"
        );
    }
}
