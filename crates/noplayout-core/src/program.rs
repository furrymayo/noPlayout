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
    let mut f = noplayout_proto::Format::HD1080P5994;
    if let Ok(v) = std::env::var(ENV_RATE) {
        let (n, d) = v.split_once('/').unwrap_or((&v, "1"));
        match (n.parse::<u32>(), d.parse::<u32>()) {
            (Ok(n), Ok(d)) if n > 0 && d > 0 => (f.rate_num, f.rate_den) = (n, d),
            _ => tracing::warn!("ignoring a bad {ENV_RATE}={v}"),
        }
    }
    f
}

/// Mode-A begin-frame lead as a multiple of the frame period (PLAN §5.2 "one frame to start;
/// S1 tunes it"): the renderer issues slot k's begin-frame at `T_k − lead`. Default 1.0. The
/// knob exists for the kit's A/B (`+lead125` → 1.25): D-043 run 2 showed the paint's pump request
/// landing ~1 ms outside the CEF pump guard (ADR 0106) at the default lead, so a paint 1–2 ms
/// later than usual has its pump deferred past the next begin-frame and misses the cut-off by
/// ~2.5 ms (two of the row's three events). A larger lead moves the paint's pump away from the
/// guard window without touching the guard. Accepted range 0.5–1.4 (above ~1.4 a paint lands
/// before the previous slot's cut-off and airs a slot early); outside it, or junk, → 1.0 with a
/// warning. Not a default change: that is Caleb's call after the A/B.
pub const ENV_BEGIN_FRAME_LEAD_PERIODS: &str = "NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS";

/// The begin-frame lead in nanoseconds for `period_ns`, from [`ENV_BEGIN_FRAME_LEAD_PERIODS`].
pub fn begin_frame_lead_ns(period_ns: u64) -> u64 {
    lead_ns_from(
        std::env::var(ENV_BEGIN_FRAME_LEAD_PERIODS).ok().as_deref(),
        period_ns,
    )
}

fn lead_ns_from(value: Option<&str>, period_ns: u64) -> u64 {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => period_ns,
        Some(v) => match v.parse::<f64>() {
            Ok(x) if (0.5..=1.4).contains(&x) => (period_ns as f64 * x).round() as u64,
            _ => {
                tracing::warn!(
                    "ignoring a bad {ENV_BEGIN_FRAME_LEAD_PERIODS}={v} (0.5–1.4); lead 1.0"
                );
                period_ns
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

/// Give `renderer` its program page. With `active`, the new incarnation becomes authoritative.
pub async fn open(
    bus: &HostBus,
    registry: &Registry,
    renderer: &ChildHandle,
    spec: ProgramSpec<'_>,
) -> Result<Opened, String> {
    let ch = bus
        .channel(spec.channel)
        .ok_or_else(|| format!("no channel {}", spec.channel))?;
    let token = page_token();
    let inc = ch
        .new_incarnation(token.clone())
        .await
        .map_err(|e| e.to_string())?;
    let ring = noplayout_frames::ring_name(spec.run, spec.channel, inc);
    registry
        .record(&ring)
        .map_err(|e| format!("cannot record ring {ring}: {e}"))?;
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
            // One frame to start (PLAN §5.2); S1 tunes it — the kit's `+lead125` A/B does.
            lead_ns,
            url: program_url(spec.port, spec.channel),
            page_inc: inc,
            page_token: token,
            ring: ring.clone(),
            active: spec.active,
        }))
        .await?;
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
        assert_eq!(super::lead_ns_from(None, p), p);
        assert_eq!(super::lead_ns_from(Some(""), p), p);
        assert_eq!(super::lead_ns_from(Some(" 1.25 "), p), 20_854_166);
        assert_eq!(super::lead_ns_from(Some("1"), p), p);
        assert_eq!(super::lead_ns_from(Some("0.5"), p), 8_341_667);
        assert_eq!(super::lead_ns_from(Some("1.5"), p), p);
        assert_eq!(super::lead_ns_from(Some("0"), p), p);
        assert_eq!(super::lead_ns_from(Some("-1"), p), p);
        assert_eq!(super::lead_ns_from(Some("two"), p), p);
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
    }
}
