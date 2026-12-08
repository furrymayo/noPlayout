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
/// process reads the same variable through the same parser). Until channels have a configured
/// format (the M4 settings store), 1080p59.94.
pub const ENV_RATE: &str = Format::ENV_RATE;
/// Dev/harness override of the channel geometry, `NOPLAYOUT_SIZE=1920x1080` or `3840x2160`
/// (ADR 0111). Unset is 1080p; anything else refuses to start. The output process reads the
/// same variable through the same parser; the renderer gets the result in `RendererConfig`.
pub const ENV_SIZE: &str = Format::ENV_SIZE;

/// The engine could not resolve the channel format from the environment (ADR 0111): an
/// unsupported `NOPLAYOUT_SIZE`. The engine refuses to start rather than air 1080p under a
/// 2160p label.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormatEnvError {
    // Not `#[from]`/`#[source]`: anyhow's `{:#}` would print the inner message a second time.
    #[error("refusing to start: {0}")]
    Size(noplayout_proto::FormatOverrideError),
}

/// The channel format from `NOPLAYOUT_RATE` and `NOPLAYOUT_SIZE` (M4 C0 reconciles the settings
/// store with this function; it stays the one place the engine resolves a format from the
/// environment). Rate junk is warned about and ignored; a bad size is an error.
pub fn format_from_env() -> Result<Format, FormatEnvError> {
    format_from_vars(std::env::var(ENV_RATE).ok(), std::env::var(ENV_SIZE).ok())
}

/// [`format_from_env`] on given values, for tests and callers that already read the environment.
pub fn format_from_vars(
    rate: Option<String>,
    size: Option<String>,
) -> Result<Format, FormatEnvError> {
    let (f, warnings) =
        Format::with_overrides(rate.as_deref(), size.as_deref()).map_err(FormatEnvError::Size)?;
    for w in warnings {
        tracing::warn!("{w}");
    }
    Ok(f)
}

/// Mode-A begin-frame lead (PLAN §5.2 "one frame to start; S1 tunes it"): the renderer issues
/// slot k's begin-frame at `T_k − lead`. **Default: one period plus 4.17 ms** (ADR 0114, D-050;
/// ADR 0107 / D-047's 1.25 periods before, which it equals at 59.94 to the nanosecond). Why the
/// overhang: the CEF pump guard (ADR 0106) defers a pump requested within 10.5 ms of the next
/// begin-frame to that begin-frame + 0.5 ms; at lead 1.0 the next begin-frame is `T_k` itself,
/// so a paint whose pump request lands at the guard's edge is delivered ~2.7 ms after the
/// output's cut-off (`T_k − 1 ms`) and the slot is held — a cliff read directly in S1b run 7
/// and D-043 run 2. With the overhang the next begin-frame is `T_k − 4.17 ms` and the deferred
/// paint publishes ~1.6 ms before the cut-off (D-043 run 3, two minis, 0 repeats). Why not 1.25
/// periods at every rate (ADR 0114): the overhang is also how far slot k's begin-frame sits
/// before slot k−1's `T`; a paint lands ~3–7 ms after its begin-frame, so an overhang much past
/// ~4 ms puts paints across slot k−1's cut-off (1.25 periods at 50 Hz is 5 ms: the 12-05 1080p50
/// row's 3986 repeat/skip events), and at 29.97 and 25 (8.3 and 10 ms) every paint aired a slot
/// early. The 59.94 overhang keeps the geometry around both cut-offs the same at every rate.
/// The variable is a ratio in periods, accepted range 0.5–1.4 (an A/B knob: the kit's
/// `+lead100` / `+lead125`); outside it, or junk, → the default with a warning.
pub const ENV_BEGIN_FRAME_LEAD_PERIODS: &str = "NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS";

/// The begin-frame lead in nanoseconds for `period_ns`, from [`ENV_BEGIN_FRAME_LEAD_PERIODS`].
pub fn begin_frame_lead_ns(period_ns: u64) -> u64 {
    lead_ns_from(
        std::env::var(ENV_BEGIN_FRAME_LEAD_PERIODS).ok().as_deref(),
        period_ns,
    )
}

/// ADR 0107 / D-047: the lead ratio proven at 59.94 (D-043 run 3, the D-038 row). Since ADR
/// 0114 the default is [`BEGIN_FRAME_LEAD_OVERHANG_NS`] past one period, which is this ratio at
/// 59.94 exactly and less than it at the slower rates.
pub const DEFAULT_BEGIN_FRAME_LEAD_PERIODS: f64 = 1.25;

/// ADR 0114 (D-050): the default lead's overhang past one period, `round(1.25 × P₅₉.₉₄) − P₅₉.₉₄`
/// = 20 854 166 − 16 683 333 ns. Rate-independent: the pump guard and the paint latency it
/// protects against are absolute times, not fractions of a frame.
pub const BEGIN_FRAME_LEAD_OVERHANG_NS: u64 = 4_170_833;

fn default_lead_ns(period_ns: u64) -> u64 {
    period_ns + BEGIN_FRAME_LEAD_OVERHANG_NS
}

fn lead_ns_from(value: Option<&str>, period_ns: u64) -> u64 {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => default_lead_ns(period_ns),
        Some(v) => match v.parse::<f64>() {
            Ok(x) if (0.5..=1.4).contains(&x) => (period_ns as f64 * x).round() as u64,
            _ => {
                tracing::warn!(
                    "ignoring a bad {ENV_BEGIN_FRAME_LEAD_PERIODS}={v} (0.5–1.4); default lead (one period + 4.17 ms)"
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
    // Always logged: the kit reads what ran from here (ADR 0114: the default is per rate).
    tracing::info!(
        "begin-frame lead {:.4} periods ({lead_ns} ns, {})",
        lead_ns as f64 / period as f64,
        match std::env::var(ENV_BEGIN_FRAME_LEAD_PERIODS) {
            Ok(v) if !v.trim().is_empty() => format!("{ENV_BEGIN_FRAME_LEAD_PERIODS}={}", v.trim()),
            _ => "default: one period + 4.17 ms".into(),
        }
    );
    renderer
        .send(Down::Configure(RendererConfig {
            format: spec.format,
            mode: spec.mode,
            epoch_mono_ns: spec.epoch_mono_ns,
            // PLAN §5.2 "one frame to start; S1 tunes it": one period + 4.17 ms since ADR 0114
            // (D-050; = ADR 0107's 1.25 periods at 59.94).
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
    /// The begin-frame lead knob: unset/empty → the default (1.25 periods at 59.94, ADR 0107 /
    /// ADR 0114); a ratio in 0.5–1.4 scales it; out of range or junk → the default (never
    /// widened by a typo).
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

    /// ADR 0114 (D-050): the default lead is one period plus the 59.94 overhang, so slot k's
    /// begin-frame sits the same 4.17 ms before slot k−1's `T` at every rate. At 59.94 it is
    /// byte-identical to 1.25 periods (the D-038 row); at 50 it is 1.2085 periods (1.25 put the
    /// begin-frame 5 ms before `T_k−1`, so its paint, ~3–7 ms later, straddled slot k−1's
    /// cut-off: the 12-05 row's 3986 repeat/skip events, band one period).
    #[test]
    fn default_lead_keeps_the_5994_geometry_at_every_rate() {
        use noplayout_frames::clock::Rate;
        let p5994 = Rate {
            num: 60000,
            den: 1001,
        }
        .period_ns();
        assert_eq!(p5994, 16_683_333);
        // 59.94: unchanged, byte for byte (ADR 0107's value).
        assert_eq!(super::default_lead_ns(p5994), 20_854_166);
        assert_eq!(
            super::default_lead_ns(p5994),
            (p5994 as f64 * 1.25).round() as u64
        );
        for (num, den, lead) in [
            (60000, 1001, 20_854_166),
            (50, 1, 24_170_833),
            (30000, 1001, 37_537_499),
            (25, 1, 44_170_833),
        ] {
            let p = Rate { num, den }.period_ns();
            let l = super::default_lead_ns(p);
            assert_eq!(l, lead, "{num}/{den}");
            // The overhang past one period is the 59.94 value at every rate.
            assert_eq!(l - p, super::BEGIN_FRAME_LEAD_OVERHANG_NS, "{num}/{den}");
            // Inside the knob's accepted range in periods.
            let ratio = l as f64 / p as f64;
            assert!((1.0..=1.4).contains(&ratio), "{num}/{den}: {ratio}");
        }
        // Unset, empty or junk → the per-rate default; an explicit ratio is still periods.
        let p50 = Rate { num: 50, den: 1 }.period_ns();
        assert_eq!(super::lead_ns_from(None, p50), 24_170_833);
        assert_eq!(super::lead_ns_from(Some(""), p50), 24_170_833);
        assert_eq!(super::lead_ns_from(Some("two"), p50), 24_170_833);
        assert_eq!(super::lead_ns_from(Some("1.25"), p50), 25_000_000);
        assert_eq!(super::lead_ns_from(Some("1"), p50), p50);
    }

    /// ADR 0111: the engine's format comes from the one proto parser; an unsupported
    /// `NOPLAYOUT_SIZE` is a refusal to start with a plain message, rate junk a warning.
    #[test]
    fn format_from_vars_refuses_a_bad_size_and_keeps_rate_semantics() {
        use noplayout_proto::Format;
        assert_eq!(
            super::format_from_vars(None, None).unwrap(),
            Format::HD1080P5994
        );
        assert_eq!(
            super::format_from_vars(None, Some("3840x2160".into())).unwrap(),
            Format::UHD2160P5994
        );
        let f = super::format_from_vars(Some("50".into()), Some("3840x2160".into())).unwrap();
        assert_eq!(
            (f.width, f.height, f.rate_num, f.rate_den),
            (3840, 2160, 50, 1)
        );
        // Rate junk: warned (tracing), ignored.
        assert_eq!(
            super::format_from_vars(Some("abc".into()), None).unwrap(),
            Format::HD1080P5994
        );
        for bad in ["1280x720", "3840X2160x", "abc", "0x0"] {
            let err = super::format_from_vars(None, Some(bad.into())).unwrap_err();
            let msg = err.to_string();
            assert!(msg.contains("NOPLAYOUT_SIZE") && msg.contains(bad), "{msg}");
            assert!(
                msg.contains("1920x1080") && msg.contains("3840x2160"),
                "{msg}"
            );
        }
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
