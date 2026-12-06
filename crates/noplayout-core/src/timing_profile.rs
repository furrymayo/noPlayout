//! The engine's first-air timing profile for its children (ADR 0109, amended by D-048 and D-049).
//!
//! The D-043 two-mini pass (2026-12-05, 35,964 frames, 0 repeats / skips / arrival gaps) ran
//! the output process and the renderer under `NOPLAYOUT_RT_POLICY=tc-pacer` and
//! `NOPLAYOUT_CEF_PIN_FRAMES=1`, exported by the kit. The children's own parse default for the
//! policy is `qos` (ADR 0087), so an ordinary engine or app launch did not run that policy
//! (post-merge review R1). This module is the one place that decides what the engine puts in a
//! child's environment, and [`crate::children`] applies it on every launch.
//!
//! The first-air profile is **`tc-pacer` with the compositor pin ON** (D-049, Caleb,
//! 2026-12-05). D-048 had turned the pin off because under it a graphic's `play` that awaits Web
//! Animations `finished` never returned (504); ADR 0113 fixed that in the renderer (the pin now
//! also runs animations on Blink's main thread), and without the pin a late paint ratchets latency
//! a slot for good (D-043 at pin 0, 17 ms band). The engine sets the pin knob (`1`) on the child
//! so the child's environment states the profile; an explicit `0` is honoured for diagnostics.
//!
//! - **macOS arm64 (the first-air platform, D-017, D-038):** a knob that is *absent* on the
//!   engine side (unset, or empty / whitespace-only) is set to the first-air value; a knob with
//!   any explicit non-empty value is inherited unchanged and parsed by the child exactly as
//!   before (`qos`, `tc-both`, `0`, `1`, junk alike). The two knobs are independent.
//! - **Every other platform** (macOS x86_64, Windows, Linux): nothing is injected; the children
//!   keep today's `qos` / pin-off until D-019's native rows say otherwise.
//!
//! The bare parse defaults (`RtPolicy::parse(None)`, `pin_frames_from_env()`) are untouched,
//! so test binaries and other platforms keep their semantics; CI sets both knobs explicitly to
//! `qos` / `0` (`.github/workflows/ci.yml`, checked by an xtask test) because the 3-vCPU
//! runners starve CEF under a time-constraint pacer (ADR 0071). Nothing here reads a `CI`
//! variable: the workflow states its profile, the engine does not guess it.

use noplayout_frames::clock::{ENV_RT_POLICY, RtPolicy};

/// `NOPLAYOUT_CEF_PIN_FRAMES` as the renderer reads it (`noplayout-renderer::cef_host`; the
/// engine never links the renderer, E-040, so the name is repeated here).
pub const ENV_CEF_PIN_FRAMES: &str = "NOPLAYOUT_CEF_PIN_FRAMES";

/// The first-air policy variant (D-043 run 3; D-048 keeps it).
pub const FIRST_AIR_RT_POLICY: RtPolicy = RtPolicy::TcPacer;
/// The first-air compositor pin: on (D-049; with ADR 0113's main-thread animations, so Web
/// Animations finish). `NOPLAYOUT_CEF_PIN_FRAMES=0` set explicitly still turns it off for
/// diagnostics.
pub const FIRST_AIR_PIN_FRAMES: &str = "1";
/// What a child reads when the pin knob is absent (the bare parse default: off).
const BARE_PIN_FRAMES: &str = "0";

/// The engine's host, as `std::env::consts::{OS, ARCH}` spell it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform<'a> {
    pub os: &'a str,
    pub arch: &'a str,
}

impl Platform<'static> {
    /// The running engine's platform.
    pub fn host() -> Self {
        Platform {
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
        }
    }
}

impl Platform<'_> {
    /// The first-air platform (D-017: macOS arm64 first), the only one with a proven profile.
    pub fn first_air(&self) -> bool {
        self.os == "macos" && self.arch == "aarch64"
    }
}

/// Where a knob's effective value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Absent on the engine side: the profile's default (set on the child on the first-air
    /// platform; the child's own bare default elsewhere, nothing set).
    Default,
    /// Set explicitly on the engine side; inherited by the child as is.
    Explicit,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Default => "default",
            Source::Explicit => "explicit",
        }
    }
}

/// One knob of the profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Knob {
    /// The environment variable.
    pub var: &'static str,
    /// What the child will read: the explicit text (trimmed), or the default it gets.
    pub effective: String,
    pub source: Source,
    /// The value `launch_inner` puts in the child's environment; `None` = inherit as is.
    pub set: Option<String>,
}

/// What the engine does to a child's timing environment on one launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimingProfile {
    pub rt_policy: Knob,
    pub pin_frames: Knob,
}

impl TimingProfile {
    /// The variables to set on the child, in a fixed order.
    pub fn set_on_child(&self) -> Vec<(&'static str, &str)> {
        [&self.rt_policy, &self.pin_frames]
            .into_iter()
            .filter_map(|k| k.set.as_deref().map(|v| (k.var, v)))
            .collect()
    }

    /// The one info line per launch: `timing profile: rt=<value> (<source>) pin=<value>
    /// (<source>)`. No tokens, no paths.
    pub fn log_line(&self) -> String {
        format!(
            "timing profile: rt={} ({}) pin={} ({})",
            self.rt_policy.effective,
            self.rt_policy.source.name(),
            self.pin_frames.effective,
            self.pin_frames.source.name()
        )
    }
}

/// Absent = unset, or empty / whitespace-only; anything else is explicit and kept verbatim.
fn explicit(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn knob(
    var: &'static str,
    inherited: Option<String>,
    first_air: bool,
    first_air_value: &str,
    bare_default: &str,
) -> Knob {
    match explicit(inherited) {
        Some(v) => Knob {
            var,
            effective: v,
            source: Source::Explicit,
            set: None,
        },
        None if first_air => Knob {
            var,
            effective: first_air_value.to_owned(),
            source: Source::Default,
            set: Some(first_air_value.to_owned()),
        },
        None => Knob {
            var,
            effective: bare_default.to_owned(),
            source: Source::Default,
            set: None,
        },
    }
}

/// The profile for one child launch on `platform`, given the engine-side environment the child
/// would otherwise inherit (`inherited(var)`: `None` when unset or removed for the child). Pure:
/// no environment is read or written here.
pub fn child_env(
    platform: Platform<'_>,
    inherited: impl Fn(&str) -> Option<String>,
) -> TimingProfile {
    let first_air = platform.first_air();
    TimingProfile {
        rt_policy: knob(
            ENV_RT_POLICY,
            inherited(ENV_RT_POLICY),
            first_air,
            FIRST_AIR_RT_POLICY.name(),
            RtPolicy::parse(None).name(),
        ),
        pin_frames: knob(
            ENV_CEF_PIN_FRAMES,
            inherited(ENV_CEF_PIN_FRAMES),
            first_air,
            FIRST_AIR_PIN_FRAMES,
            BARE_PIN_FRAMES,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const MAC_ARM: Platform<'static> = Platform {
        os: "macos",
        arch: "aarch64",
    };

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |k: &str| m.get(k).cloned()
    }

    fn sets(p: &TimingProfile) -> Vec<(&'static str, String)> {
        p.set_on_child()
            .into_iter()
            .map(|(k, v)| (k, v.to_owned()))
            .collect()
    }

    #[test]
    fn absent_knobs_get_the_first_air_defaults_on_macos_arm64() {
        let p = child_env(MAC_ARM, env(&[]));
        assert_eq!(
            sets(&p),
            vec![
                (ENV_RT_POLICY, "tc-pacer".to_owned()),
                (ENV_CEF_PIN_FRAMES, "1".to_owned()),
            ]
        );
        assert_eq!(
            (p.rt_policy.source, p.pin_frames.source),
            (Source::Default, Source::Default)
        );
        assert_eq!(
            p.log_line(),
            "timing profile: rt=tc-pacer (default) pin=1 (default)"
        );
    }

    #[test]
    fn empty_or_whitespace_counts_as_absent() {
        for v in ["", " ", "\t\n"] {
            let p = child_env(MAC_ARM, env(&[(ENV_RT_POLICY, v), (ENV_CEF_PIN_FRAMES, v)]));
            assert_eq!(sets(&p).len(), 2, "{v:?} must count as absent");
            assert_eq!(p.rt_policy.effective, "tc-pacer");
            assert_eq!(p.pin_frames.effective, "1");
        }
    }

    #[test]
    fn explicit_qos_and_pin_off_are_preserved() {
        let p = child_env(
            MAC_ARM,
            env(&[(ENV_RT_POLICY, "qos"), (ENV_CEF_PIN_FRAMES, "0")]),
        );
        assert!(sets(&p).is_empty(), "{p:?}");
        assert_eq!(
            (p.rt_policy.effective.as_str(), p.rt_policy.source),
            ("qos", Source::Explicit)
        );
        assert_eq!(
            (p.pin_frames.effective.as_str(), p.pin_frames.source),
            ("0", Source::Explicit)
        );
        assert_eq!(
            p.log_line(),
            "timing profile: rt=qos (explicit) pin=0 (explicit)"
        );
    }

    #[test]
    fn explicit_pin_values_are_honoured_for_diagnostics() {
        // D-049: the default is pin on, but an explicit `0` (the D-048 profile, diagnostics)
        // or `1` reaches the child unchanged, with the policy still defaulted.
        for v in ["0", "1"] {
            let p = child_env(MAC_ARM, env(&[(ENV_CEF_PIN_FRAMES, v)]));
            assert_eq!(sets(&p), vec![(ENV_RT_POLICY, "tc-pacer".to_owned())]);
            assert_eq!(
                (p.pin_frames.effective.as_str(), p.pin_frames.source),
                (v, Source::Explicit)
            );
            assert_eq!(
                p.log_line(),
                format!("timing profile: rt=tc-pacer (default) pin={v} (explicit)")
            );
        }
    }

    #[test]
    fn the_first_air_pin_default_is_on() {
        // D-049 (Caleb, 2026-12-05): win the pin back once Web Animations finish under it
        // (ADR 0113). D-048 had it off.
        assert_eq!(FIRST_AIR_PIN_FRAMES, "1");
        assert_eq!(FIRST_AIR_RT_POLICY, RtPolicy::TcPacer);
    }

    #[test]
    fn explicit_tc_both_and_junk_are_preserved_verbatim() {
        let p = child_env(
            MAC_ARM,
            env(&[(ENV_RT_POLICY, " tc-both "), (ENV_CEF_PIN_FRAMES, "maybe")]),
        );
        assert!(sets(&p).is_empty(), "{p:?}");
        assert_eq!(p.rt_policy.effective, "tc-both");
        assert_eq!(p.pin_frames.effective, "maybe");
        assert_eq!(p.pin_frames.source, Source::Explicit);
    }

    #[test]
    fn knobs_are_independent() {
        // Explicit policy, absent pin: only the pin is defaulted.
        let p = child_env(MAC_ARM, env(&[(ENV_RT_POLICY, "qos")]));
        assert_eq!(sets(&p), vec![(ENV_CEF_PIN_FRAMES, "1".to_owned())]);
        assert_eq!(
            p.log_line(),
            "timing profile: rt=qos (explicit) pin=1 (default)"
        );
        // Absent policy, explicit pin: only the policy is defaulted.
        let p = child_env(MAC_ARM, env(&[(ENV_CEF_PIN_FRAMES, "0")]));
        assert_eq!(sets(&p), vec![(ENV_RT_POLICY, "tc-pacer".to_owned())]);
        assert_eq!(
            p.log_line(),
            "timing profile: rt=tc-pacer (default) pin=0 (explicit)"
        );
    }

    #[test]
    fn other_platforms_inject_nothing_and_report_the_bare_defaults() {
        for pf in [
            Platform {
                os: "macos",
                arch: "x86_64",
            },
            Platform {
                os: "windows",
                arch: "x86_64",
            },
            Platform {
                os: "linux",
                arch: "x86_64",
            },
            Platform {
                os: "linux",
                arch: "aarch64",
            },
        ] {
            assert!(!pf.first_air(), "{pf:?}");
            let p = child_env(pf, env(&[]));
            assert!(sets(&p).is_empty(), "{pf:?}: {p:?}");
            assert_eq!(
                p.log_line(),
                "timing profile: rt=qos (default) pin=0 (default)"
            );
            // Explicit values pass through there too.
            let p = child_env(
                pf,
                env(&[(ENV_RT_POLICY, "tc-pacer"), (ENV_CEF_PIN_FRAMES, "1")]),
            );
            assert!(sets(&p).is_empty());
            assert_eq!(
                p.log_line(),
                "timing profile: rt=tc-pacer (explicit) pin=1 (explicit)"
            );
        }
    }

    #[test]
    fn the_host_platform_is_the_compile_target() {
        assert_eq!(
            Platform::host().first_air(),
            cfg!(all(target_os = "macos", target_arch = "aarch64"))
        );
    }
}
