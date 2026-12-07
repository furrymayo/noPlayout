//! The receiver side of the oracle (PLAN §5.5, §7 M2 task 7; ADR 0094): a grafton-ndi
//! `Receiver` on `NOPLAYOUT <name>` (Fill+Alpha) or on `… FILL` and `… KEY`, decoding each
//! received frame's **pixels and timecode only**, never noPlayout's metadata or counters.
//!
//! What it adds to the dump path's [`crate::analyze`]: the frame geometry, `FrameRate` and
//! FourCC as the receiver reports them; arrival gaps (> 2 periods between consecutive frames
//! of one plane, on the receiver's monotonic clock); FILL/KEY timecode equality for the same
//! paint `n`; and the alpha round trip on the ramp (`premul → straight → re-premul` within
//! 1 LSB for `a ≥ 16`). The judgement itself ([`judge`]) is a pure function of the decoded
//! frames, so it is unit-tested without a runtime; [`run`] does the receiving.
//!
//! The alpha round trip is **differential** when `--alpha-reference FILE` names this
//! receiver's own report of a run against the plain reference sender (`send-ref`,
//! [`crate::send_ref`]; D-036, ADR 0103): each sample's error must be within 1 LSB of the
//! reference's mean error at the same ramp step, either side (`|err − ref_mean| ≤ 1`), so the
//! codec's own level error is measured, not assumed. Without a reference the rule is the
//! absolute 1 LSB, unchanged (the same rule with a reference mean of 0).
//!
//! `--stream FILE` (S7b) writes one JSON line per received frame of either plane with its
//! arrival time, timecode and decoded patches (A, B, the probe, the alpha patch), plus
//! connect/disconnect events, so a harness can time a recovery at the receiver (§2.13.1 t1).
//!
//! When a run ends `incomplete` is decided per required plane by [`crate::watchdog`] (ADR 0110
//! §3): `--lead-in-timeout` until each plane's first frame, `--frame-timeout` from each plane's
//! own last arrival after that, and a plane done once it has its frames; the reason names the
//! plane(s). KEY is required in the Separate Fill & Key layout only.

use crate::analyze::{Observed, Report, Spec, analyze};
use crate::decode::{self, Plane, Probe};
use crate::layout;
use crate::watchdog::{Plane as WatchedPlane, Stall, Watchdog};
use noplayout_frames::clock;
use noplayout_ndi::{
    Grafton, GraftonRuntime, PixelFormat, ReceivedFrame, Runtime as _, RuntimeMissing, Source,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// The alpha round trip's bound, in LSB: absolute (`err ≤ 1`) without a reference, relative
/// to the reference sender's mean error at the step (`|err − ref_mean| ≤ 1`) with one (D-036:
/// "within 1 LSB of the reference sender's error, per sample"). The same constant in both
/// rules; not configurable.
pub const ROUND_TRIP_LSB: f64 = 1.0;

/// Judged steps need this many reference samples each (D-036: 300 frames is the kit's run).
pub const REFERENCE_MIN_SAMPLES: u32 = 60;

/// Which NDI sources carry the channel (PLAN §2.10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    /// One BGRA source, `<name>`.
    FillAlpha,
    /// Two BGRX sources, `<name> FILL` and `<name> KEY` (KEY: R = G = B = A).
    FillKey,
}

/// The declared fill type (M2-D1): what the round trip expects on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fill {
    /// RGB premultiplied as rendered.
    Shaped,
    /// RGB un-premultiplied.
    Unshaped,
}

impl Layout {
    /// M2-D1's default fill type per layout (D-010).
    pub fn default_fill(self) -> Fill {
        match self {
            Layout::FillAlpha => Fill::Unshaped,
            Layout::FillKey => Fill::Shaped,
        }
    }

    pub fn sources(self, name: &str) -> Vec<String> {
        match self {
            Layout::FillAlpha => vec![name.to_owned()],
            Layout::FillKey => vec![format!("{name} FILL"), format!("{name} KEY")],
        }
    }
}

/// How a receiver run is made.
#[derive(Debug, Clone)]
pub struct Options {
    pub spec: Spec,
    /// The channel's source name, e.g. `NOPLAYOUT Main`.
    pub name: String,
    pub layout: Layout,
    pub fill: Fill,
    /// Frames judged after the warm-up (`spec.warmup`). 0 with `stream`: run until stopped.
    pub frames: usize,
    pub width: u32,
    pub height: u32,
    /// How long to look for the source(s).
    pub find_timeout: Duration,
    /// From the first frame to the first *readable* one (the page loading).
    pub lead_in_timeout: Duration,
    /// No frame of a plane for this long ends the run (reported, and a failure).
    pub frame_timeout: Duration,
    /// S7b: one JSON line per received frame and connection event.
    pub stream: Option<PathBuf>,
    /// D-036: the reference sender's round-trip errors; `None` = the absolute rule.
    pub alpha_reference: Option<AlphaReference>,
}

impl Options {
    pub fn new(spec: Spec, name: &str, layout: Layout) -> Self {
        Options {
            spec,
            name: name.to_owned(),
            layout,
            fill: layout.default_fill(),
            frames: 600,
            width: 1920,
            height: 1080,
            find_timeout: Duration::from_secs(20),
            lead_in_timeout: Duration::from_secs(60),
            frame_timeout: Duration::from_secs(10),
            stream: None,
            alpha_reference: None,
        }
    }
}

/// How the alpha round trip was judged (D-036).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlphaMode {
    /// `err ≤ 1` LSB per sample.
    #[default]
    Absolute,
    /// `|err − ref_mean[step]| ≤ 1` LSB per sample, the reference being a plain sender's run
    /// through the same codec.
    Differential,
}

/// What the receiver takes from a reference report (`--alpha-reference`): the plain sender's
/// mean round-trip error per ramp step, and the options the reference run was made with.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlphaReference {
    pub path: String,
    pub layout: Layout,
    pub fill: Fill,
    /// `WxH`.
    pub size: String,
    /// `num/den`.
    pub rate: String,
    /// All 16 steps, in ramp order.
    pub by_step: Vec<ReferenceStep>,
}

/// One ramp step of the reference: its mean error and how many cells it was measured on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceStep {
    pub nominal: u32,
    pub mean_err: f64,
    pub samples: u32,
}

/// The fields read back from a reference report's `receiver` object.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReferenceFile {
    receiver: ReferenceReceiver,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReferenceReceiver {
    layout: Option<Layout>,
    fill_type: Option<Fill>,
    width: u32,
    height: u32,
    rate_num: u32,
    rate_den: u32,
    #[serde(default)]
    alpha_round_trip_by_step: Vec<RampStep>,
}

impl AlphaReference {
    /// Read a receiver report written by a run against `send-ref` and check it was made with
    /// the same layout, fill type, size and rate as `opts`, with at least
    /// [`REFERENCE_MIN_SAMPLES`] cells at every judged step. Anything else is an error: the
    /// reference is what the rule is relative to, so a wrong one is refused, never adjusted.
    pub fn load(path: &Path, opts: &Options) -> Result<AlphaReference, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("alpha reference {}: {e}", path.display()))?;
        let line = text
            .lines()
            .find(|l| l.starts_with('{'))
            .ok_or_else(|| format!("alpha reference {}: no report in it", path.display()))?;
        let file: ReferenceFile = serde_json::from_str(line)
            .map_err(|e| format!("alpha reference {}: {e}", path.display()))?;
        let r = file.receiver;
        Self::from_parts(
            &path.display().to_string(),
            r.layout,
            r.fill_type,
            (r.width, r.height),
            (r.rate_num, r.rate_den),
            &r.alpha_round_trip_by_step,
            opts,
        )
    }

    /// The same reference, from a reference run's report held in memory (an in-process
    /// harness that ran `send_ref` itself, ADR 0103). `label` stands in for the file path in
    /// the reference's `path` and in error text.
    pub fn from_report(
        label: &str,
        report: &ReceiverReport,
        opts: &Options,
    ) -> Result<AlphaReference, String> {
        let r = &report.receiver;
        Self::from_parts(
            label,
            r.layout,
            r.fill_type,
            (r.width, r.height),
            (r.rate_num, r.rate_den),
            &r.alpha_round_trip_by_step,
            opts,
        )
    }

    fn from_parts(
        path: &str,
        layout: Option<Layout>,
        fill_type: Option<Fill>,
        (width, height): (u32, u32),
        (rate_num, rate_den): (u32, u32),
        alpha_round_trip_by_step: &[RampStep],
        opts: &Options,
    ) -> Result<AlphaReference, String> {
        let want_size = format!("{}x{}", opts.width, opts.height);
        let want_rate = format!("{}/{}", opts.spec.num, opts.spec.den);
        let size = format!("{width}x{height}");
        let rate = format!("{rate_num}/{rate_den}");
        let mismatch = |what: &str, got: String, want: String| {
            format!("alpha reference {path}: its {what} is {got}, this run's is {want}")
        };
        let r = ReferenceReceiver {
            layout,
            fill_type,
            width,
            height,
            rate_num,
            rate_den,
            alpha_round_trip_by_step: alpha_round_trip_by_step.to_vec(),
        };
        if r.layout != Some(opts.layout) {
            return Err(mismatch(
                "layout",
                format!("{:?}", r.layout),
                format!("{:?}", Some(opts.layout)),
            ));
        }
        if r.fill_type != Some(opts.fill) {
            return Err(mismatch(
                "fill type",
                format!("{:?}", r.fill_type),
                format!("{:?}", Some(opts.fill)),
            ));
        }
        if size != want_size {
            return Err(mismatch("size", size, want_size));
        }
        if rate != want_rate {
            return Err(mismatch("rate", rate, want_rate));
        }
        if r.alpha_round_trip_by_step.len() != STEPS {
            return Err(format!(
                "alpha reference {path}: {} ramp steps, not {STEPS}",
                r.alpha_round_trip_by_step.len()
            ));
        }
        let by_step: Vec<ReferenceStep> = r
            .alpha_round_trip_by_step
            .iter()
            .map(|s| ReferenceStep {
                nominal: s.nominal,
                mean_err: s.mean_err,
                samples: s.samples,
            })
            .collect();
        for (i, s) in by_step.iter().enumerate() {
            if s.nominal != 17 * i as u32 {
                return Err(format!(
                    "alpha reference {path}: step {i} is nominal {}, not {}",
                    s.nominal,
                    17 * i
                ));
            }
            if judged_step(i) && s.samples < REFERENCE_MIN_SAMPLES {
                return Err(format!(
                    "alpha reference {path}: step {i} (a = {}) has {} samples, fewer than {REFERENCE_MIN_SAMPLES}",
                    s.nominal, s.samples
                ));
            }
        }
        Ok(AlphaReference {
            path: path.to_owned(),
            layout: opts.layout,
            fill: opts.fill,
            size,
            rate,
            by_step,
        })
    }

    /// How far one sample's error `err` at ramp step `i` is from the reference's mean error
    /// there, either side, in LSB (D-036 judges this against [`ROUND_TRIP_LSB`]).
    pub fn deviation(&self, i: usize, err: f64) -> f64 {
        (err - self.by_step[i].mean_err).abs()
    }

    /// Whether one sample's error `err` at ramp step `i` is within [`ROUND_TRIP_LSB`] of the
    /// reference's mean error there (D-036). Two-sided: a sample better than the reference by
    /// more than 1 LSB means noPlayout's pixels differ from the plain sender's, which is the
    /// conversion fault the check exists to find, so it fails too.
    pub fn admits(&self, i: usize, err: f64) -> bool {
        self.deviation(i, err) <= ROUND_TRIP_LSB
    }
}

/// Ramp steps with `a ≥ 16` are judged (PLAN §5.5).
fn judged_step(i: usize) -> bool {
    17 * i >= 16
}

/// One received FILL (or Fill+Alpha) frame, decoded.
#[derive(Debug, Clone, PartialEq)]
pub struct FillFrame {
    pub arrival_ns: u64,
    pub tc_100ns: i64,
    pub width: u32,
    pub height: u32,
    pub fourcc: u32,
    pub rate_num: u32,
    pub rate_den: u32,
    pub a: Option<(u32, u64)>,
    pub b: Option<(u32, u64)>,
    /// Fill+Alpha only: the alpha patch and the ramp from this frame's alpha channel.
    pub alpha: Option<(Option<u32>, u32)>,
    /// Mean colour (B, G, R averaged) of each ramp cell's 8 × 8 centre.
    pub ramp_colour: [Option<f64>; layout::RAMP_STEPS as usize],
    /// Fill+Alpha only: mean alpha of each ramp cell's centre.
    pub ramp_alpha: [Option<f64>; layout::RAMP_STEPS as usize],
}

/// One received KEY frame, decoded.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyFrame {
    pub arrival_ns: u64,
    pub tc_100ns: i64,
    pub width: u32,
    pub height: u32,
    pub fourcc: u32,
    pub rate_num: u32,
    pub rate_den: u32,
    pub alpha_n: Option<u32>,
    pub ramp_errors: u32,
    pub ramp_alpha: [Option<f64>; layout::RAMP_STEPS as usize],
}

const STEPS: usize = layout::RAMP_STEPS as usize;

fn ramp_means(p: &Plane<'_>, channels: &[u32]) -> [Option<f64>; STEPS] {
    let mut out = [None; STEPS];
    for (i, o) in out.iter_mut().enumerate() {
        let x0 = layout::RAMP_ORIGIN.0 + i as u32 * layout::CELL;
        let y0 = layout::RAMP_ORIGIN.1;
        *o = decode::mean_channels(p, x0, y0, channels);
    }
    out
}

/// Decode a FILL / Fill+Alpha frame (packed rows, 4 bytes per pixel).
pub fn decode_fill(arrival_ns: u64, f: &ReceivedFrame, layout: Layout) -> FillFrame {
    let p = decode::Plane {
        width: f.width,
        height: f.height,
        bpp: 4,
        data: &f.data,
        crops: &[],
    };
    let (alpha, ramp_alpha) = if layout == Layout::FillAlpha {
        let a: Vec<u8> = f.data.as_chunks::<4>().0.iter().map(|px| px[3]).collect();
        let ap = decode::Plane {
            width: f.width,
            height: f.height,
            bpp: 1,
            data: &a,
            crops: &[],
        };
        (
            Some((decode::read_alpha(&ap), decode::ramp_errors(&ap))),
            ramp_means(&ap, &[0]),
        )
    } else {
        (None, [None; STEPS])
    };
    FillFrame {
        arrival_ns,
        tc_100ns: f.timecode_100ns,
        width: f.width,
        height: f.height,
        fourcc: f.fourcc,
        rate_num: f.rate_num,
        rate_den: f.rate_den,
        a: decode::read_patch(&p, layout::patch_a()),
        b: decode::read_patch(&p, layout::patch_b(f.width, f.height)),
        alpha,
        ramp_colour: ramp_means(&p, &[0, 1, 2]),
        ramp_alpha,
    }
}

/// Decode a KEY frame (BGRX, R = G = B = A).
pub fn decode_key(arrival_ns: u64, f: &ReceivedFrame) -> KeyFrame {
    let p = decode::Plane {
        width: f.width,
        height: f.height,
        bpp: 4,
        data: &f.data,
        crops: &[],
    };
    KeyFrame {
        arrival_ns,
        tc_100ns: f.timecode_100ns,
        width: f.width,
        height: f.height,
        fourcc: f.fourcc,
        rate_num: f.rate_num,
        rate_den: f.rate_den,
        alpha_n: decode::read_alpha(&p),
        ramp_errors: decode::ramp_errors(&p),
        // The KEY's level as a keyer reads it: its luminance, which the decoder takes from G
        // everywhere (ADR 0084). B and R of a grey carry the codec's chroma error (about
        // 1–2 LSB on the M2 mini) and are not what keys the picture.
        ramp_alpha: ramp_means(&p, &[1]),
    }
}

/// The receiver-side fields of the report, beside the dump path's.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReceiverFields {
    pub source: String,
    pub layout: Option<Layout>,
    pub fill_type: Option<Fill>,
    pub runtime_version: String,
    /// The advertised names the finder matched.
    pub sources_found: Vec<String>,
    /// From the first `find` to the first frame of every plane, ms.
    pub connect_ms: f64,
    /// Frames before the first readable FILL frame (the page loading), dropped.
    pub lead_in: usize,
    pub warmup: usize,
    pub fill_received: usize,
    pub key_received: usize,
    pub width: u32,
    pub height: u32,
    pub fourcc_fill: String,
    pub fourcc_key: Option<String>,
    pub rate_num: u32,
    pub rate_den: u32,
    pub resolution_ok: bool,
    pub frame_rate_ok: bool,
    pub fourcc_ok: bool,
    /// Consecutive FILL arrivals more than 2 periods apart (after warm-up), and the largest.
    pub arrival_gaps: u32,
    pub max_arrival_gap_ms: f64,
    pub key_arrival_gaps: u32,
    pub key_max_arrival_gap_ms: f64,
    /// Where each FILL arrival gap sits (the first [`ARRIVAL_GAPS_LISTED`], in run order), so a
    /// gap can be set against the sender's log and the renderer's stats for that second: the
    /// judged frame the gap ended at, its timecode, the gap, and the time since the first
    /// judged frame's arrival. Empty when `arrivalGaps` is 0.
    #[serde(default)]
    pub arrival_gap_at: Vec<ArrivalGap>,
    #[serde(default)]
    pub key_arrival_gap_at: Vec<ArrivalGap>,
    /// Judged KEY frames whose `(n, tc)` has no FILL frame with the same `(n, tc)`.
    pub fill_key_tc_mismatch: u32,
    /// Ramp cells (`a ≥ 16`, judged frames) that fail the rule (error > 1 LSB absolute, or
    /// more than 1 LSB either side of the reference mean at that step); how many were checked;
    /// the largest error seen.
    pub alpha_round_trip_errors: u32,
    pub alpha_round_trip_checked: u32,
    pub alpha_round_trip_max_err: f64,
    /// Differential runs only (D-036): the largest `|err − ref_mean[step]|` over every judged
    /// sample, the number the 1 LSB rule is applied to. `null` when judged absolutely.
    pub alpha_round_trip_max_ref_dev: Option<f64>,
    /// Per ramp step (16 entries, `a = 17·i`): the largest round-trip error seen, and the mean
    /// colour and alpha read back at that worst frame, so a codec finding is attributable;
    /// plus the step's mean error and sample count (what a reference run supplies, D-036).
    pub alpha_round_trip_by_step: Vec<RampStep>,
    /// D-036: which rule judged the round trip, and the reference it was relative to.
    pub alpha_round_trip_mode: AlphaMode,
    pub alpha_round_trip_reference: Option<AlphaReference>,
    /// Times a plane's receiver reported losing its connection.
    pub disconnects: u32,
    /// Why the run ended before `frames` were judged, if it did.
    pub stopped_early: Option<String>,
}

/// How many arrival gaps per plane the report lists with their position.
pub const ARRIVAL_GAPS_LISTED: usize = 16;

/// One arrival gap: consecutive arrivals of a plane more than 2 periods apart (ADR 0094 §4).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ArrivalGap {
    /// Index of the judged frame the gap ended at (the late arrival; `frame` in `frames.csv`).
    pub frame: usize,
    /// That frame's timecode, µs (`tcUs` in `frames.csv`).
    pub tc_us: i64,
    /// The gap on the receiver's monotonic clock, ms.
    pub gap_ms: f64,
    /// The late arrival's time since the first judged frame's arrival, s.
    pub at_s: f64,
}

/// One ramp step's round trip: the worst sample (diagnostic), the mean over all samples
/// (what a reference run supplies) and the best sample (with `maxErr`, enough to re-judge a
/// report against the two-sided differential rule offline: every sample is in
/// `[minErr, maxErr]`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RampStep {
    pub nominal: u32,
    pub max_err: f64,
    pub colour: f64,
    pub alpha: f64,
    #[serde(default)]
    pub mean_err: f64,
    #[serde(default)]
    pub samples: u32,
    #[serde(default)]
    pub min_err: f64,
}

/// The dump path's report plus the receiver fields (same JSON keys at the top level).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiverReport {
    #[serde(flatten)]
    pub report: Report,
    pub receiver: ReceiverFields,
}

fn fourcc_str(c: u32) -> String {
    let b = c.to_le_bytes();
    if b.iter().all(|x| x.is_ascii_graphic() || *x == b' ') {
        String::from_utf8_lossy(&b).trim_end().to_owned()
    } else {
        format!("{c:#x}")
    }
}

/// Judge received, already-decoded frames (`fills` in arrival order, the first one readable;
/// `keys` in arrival order). `stopped_early` is folded into the failures.
pub fn judge(
    opts: &Options,
    fills: &[FillFrame],
    keys: &[KeyFrame],
    mut fields: ReceiverFields,
) -> ReceiverReport {
    // Row identity (ADR 0110; round-3 amendment, R4): the geometry actually received, and only
    // when every frame of every plane is the size this run was told to measure (`--size`) **and**
    // carries the rate it was told to judge (`--rate`); otherwise the row's identity is unknown or
    // contradictory and the judge stays strict (no D-038 exception). Never assumed: an observed
    // rate that contradicts the requested one cannot select the first-air bar for it.
    let want_size = (opts.width, opts.height);
    let resolution_ok = !fills.is_empty()
        && fills.iter().all(|f| (f.width, f.height) == want_size)
        && keys.iter().all(|k| (k.width, k.height) == want_size);
    let want_rate = (opts.spec.num, opts.spec.den);
    let frame_rate_ok = !fills.is_empty()
        && fills.iter().all(|f| (f.rate_num, f.rate_den) == want_rate)
        && keys.iter().all(|k| (k.rate_num, k.rate_den) == want_rate);
    let identity_known = resolution_ok && frame_rate_ok;
    let spec = &Spec {
        width: identity_known.then_some(opts.width),
        height: identity_known.then_some(opts.height),
        ..opts.spec
    };
    let period_ns = f64::from(spec.den) * 1e9 / f64::from(spec.num);
    fields.layout = Some(opts.layout);
    fields.fill_type = Some(opts.fill);
    fields.warmup = spec.warmup;
    fields.fill_received = fills.len();
    fields.key_received = keys.len();

    // Pair KEY to FILL by timecode (as a switcher does, §5.4).
    let mut key_by_tc: HashMap<i64, (Option<u32>, u32)> = HashMap::new();
    for k in keys {
        key_by_tc
            .entry(k.tc_100ns)
            .or_insert((k.alpha_n, k.ramp_errors));
    }
    let observed: Vec<Observed> = fills
        .iter()
        .map(|f| Observed {
            tc_100ns: f.tc_100ns,
            a: f.a,
            b: f.b,
            key: match opts.layout {
                Layout::FillAlpha => f.alpha,
                Layout::FillKey => key_by_tc.get(&f.tc_100ns).copied(),
            },
        })
        .collect();
    let key_tcs: Vec<i64> = match opts.layout {
        Layout::FillAlpha => fills.iter().map(|f| f.tc_100ns).collect(),
        Layout::FillKey => keys.iter().map(|k| k.tc_100ns).collect(),
    };
    let mut report = analyze(spec, &observed, &key_tcs);

    let judged = &fills[fills.len().min(spec.warmup)..];
    // Geometry, rate, FourCC: every frame of every plane.
    if let Some(f) = fills.first() {
        fields.width = f.width;
        fields.height = f.height;
        fields.rate_num = f.rate_num;
        fields.rate_den = f.rate_den;
        fields.fourcc_fill = fourcc_str(f.fourcc);
    }
    if let Some(k) = keys.first() {
        fields.fourcc_key = Some(fourcc_str(k.fourcc));
    }
    let want_fourcc = match opts.layout {
        Layout::FillAlpha => PixelFormat::Bgra.fourcc(),
        Layout::FillKey => PixelFormat::Bgrx.fourcc(),
    };
    fields.resolution_ok = resolution_ok;
    fields.frame_rate_ok = frame_rate_ok;
    fields.fourcc_ok = !fills.is_empty()
        && fills.iter().all(|f| f.fourcc == want_fourcc)
        && keys.iter().all(|k| k.fourcc == PixelFormat::Bgrx.fourcc());

    // Arrival gaps after warm-up, per plane, each one placed (frame, tc, size, time since the
    // first judged arrival) so it can be set against the sender's and renderer's logs.
    let gaps = |times: &[(u64, i64)]| -> (u32, f64, Vec<ArrivalGap>) {
        let mut n = 0;
        let mut max = 0.0f64;
        let mut at = Vec::new();
        let t0 = times.first().map_or(0, |t| t.0);
        for (i, w) in times.windows(2).enumerate() {
            let g = w[1].0.saturating_sub(w[0].0) as f64;
            max = max.max(g);
            if g > 2.0 * period_ns {
                n += 1;
                if at.len() < ARRIVAL_GAPS_LISTED {
                    at.push(ArrivalGap {
                        frame: i + 1,
                        tc_us: w[1].1 / 10,
                        gap_ms: g / 1e6,
                        at_s: w[1].0.saturating_sub(t0) as f64 / 1e9,
                    });
                }
            }
        }
        (n, max / 1e6, at)
    };
    let fill_times: Vec<(u64, i64)> = judged.iter().map(|f| (f.arrival_ns, f.tc_100ns)).collect();
    (
        fields.arrival_gaps,
        fields.max_arrival_gap_ms,
        fields.arrival_gap_at,
    ) = gaps(&fill_times);
    if opts.layout == Layout::FillKey {
        let from = judged.first().map_or(i64::MAX, |f| f.tc_100ns);
        let key_times: Vec<(u64, i64)> = keys
            .iter()
            .filter(|k| k.tc_100ns >= from)
            .map(|k| (k.arrival_ns, k.tc_100ns))
            .collect();
        (
            fields.key_arrival_gaps,
            fields.key_max_arrival_gap_ms,
            fields.key_arrival_gap_at,
        ) = gaps(&key_times);

        // FILL/KEY timecode equality for the same paint: every judged KEY (n, tc) must be a
        // FILL (n, tc) too. (The other direction is `keyMismatch`/`unpaired` above.)
        let to = judged.last().map_or(i64::MIN, |f| f.tc_100ns);
        let fill_pairs: HashSet<(u32, i64)> = judged
            .iter()
            .filter_map(|f| f.a.map(|(n, _)| (n, f.tc_100ns)))
            .collect();
        fields.fill_key_tc_mismatch = keys
            .iter()
            .filter(|k| k.tc_100ns >= from && k.tc_100ns <= to)
            .filter(|k| {
                k.alpha_n
                    .is_some_and(|n| !fill_pairs.contains(&(n, k.tc_100ns)))
            })
            .count() as u32;
    }

    // Alpha round trip on the ramp (judged frames, a ≥ 16). Per sample: error ≤ 1 LSB, or,
    // with a reference, error within 1 LSB of the reference sender's mean error at the step,
    // either side (D-036).
    let key_ramp: HashMap<i64, [Option<f64>; STEPS]> =
        keys.iter().map(|k| (k.tc_100ns, k.ramp_alpha)).collect();
    fields.alpha_round_trip_by_step = (0..STEPS)
        .map(|i| RampStep {
            nominal: 17 * i as u32,
            ..RampStep::default()
        })
        .collect();
    fields.alpha_round_trip_mode = match &opts.alpha_reference {
        Some(_) => AlphaMode::Differential,
        None => AlphaMode::Absolute,
    };
    fields.alpha_round_trip_reference = opts.alpha_reference.clone();
    let mut err_sum = [0.0f64; STEPS];
    for f in judged {
        let alpha = match opts.layout {
            Layout::FillAlpha => Some(f.ramp_alpha),
            Layout::FillKey => key_ramp.get(&f.tc_100ns).copied(),
        };
        let Some(alpha) = alpha else { continue };
        for i in 0..STEPS {
            if !judged_step(i) {
                continue;
            }
            let nominal = (17 * i) as f64;
            let (Some(c), Some(a)) = (f.ramp_colour[i], alpha[i]) else {
                continue;
            };
            let premul = match opts.fill {
                // straight × a / 255 is the premultiplied value again.
                Fill::Unshaped => c * a / 255.0,
                // The wire carries the premultiplied value; straight = c·255/a and back.
                Fill::Shaped => c,
            };
            let err = (premul - nominal).abs();
            let ok = match &opts.alpha_reference {
                Some(r) => {
                    let dev = r.deviation(i, err);
                    let max = fields.alpha_round_trip_max_ref_dev.get_or_insert(0.0);
                    *max = max.max(dev);
                    r.admits(i, err)
                }
                None => err <= ROUND_TRIP_LSB,
            };
            fields.alpha_round_trip_checked += 1;
            fields.alpha_round_trip_max_err = fields.alpha_round_trip_max_err.max(err);
            if !ok {
                fields.alpha_round_trip_errors += 1;
            }
            let step = &mut fields.alpha_round_trip_by_step[i];
            if step.samples == 0 || err < step.min_err {
                step.min_err = err;
            }
            step.samples += 1;
            err_sum[i] += err;
            if err >= step.max_err {
                step.max_err = err;
                step.colour = c;
                step.alpha = a;
            }
        }
    }
    for (step, sum) in fields.alpha_round_trip_by_step.iter_mut().zip(err_sum) {
        if step.samples > 0 {
            step.mean_err = sum / f64::from(step.samples);
        }
    }

    let mut fail = |what: &str, bad: bool| {
        if bad {
            report.failures.push(what.to_owned());
        }
    };
    fail("resolution", !fields.resolution_ok);
    fail("frameRate", !fields.frame_rate_ok);
    fail("fourcc", !fields.fourcc_ok);
    fail(
        "arrivalGaps",
        fields.arrival_gaps > 0 || fields.key_arrival_gaps > 0,
    );
    fail("fillKeyTimecode", fields.fill_key_tc_mismatch > 0);
    fail("alphaRoundTrip", fields.alpha_round_trip_errors > 0);
    fail("incomplete", fields.stopped_early.is_some());
    fail("frames", opts.frames > 0 && report.frames < opts.frames);
    report.pass = report.failures.is_empty();
    for (plane, at) in [
        ("fill", &fields.arrival_gap_at),
        ("key", &fields.key_arrival_gap_at),
    ] {
        for g in at {
            eprintln!(
                "noplayout-oracle: arrival gap: {plane} judged frame {} tc {} us, {:.1} ms, t+{:.1} s",
                g.frame, g.tc_us, g.gap_ms, g.at_s
            );
        }
    }
    let arrivals: Vec<u64> = fills.iter().map(|f| f.arrival_ns).collect();
    let from = spec.warmup.min(observed.len());
    match crate::analyze::write_frames_sidecar(&observed[from..], Some(&arrivals[from..])) {
        Ok(Some(p)) => eprintln!("noplayout-oracle: judged frames written to {p}"),
        Ok(None) => {}
        Err(e) => eprintln!("noplayout-oracle: frames sidecar not written: {e}"),
    }
    ReceiverReport {
        report,
        receiver: fields,
    }
}

/// Why [`run`] could not run.
#[derive(Debug)]
pub enum RunError {
    /// No NDI runtime: the caller prints [`noplayout_ndi::skipped_line`].
    RuntimeMissing(RuntimeMissing),
    Other(String),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::RuntimeMissing(m) => write!(f, "{m}"),
            RunError::Other(s) => f.write_str(s),
        }
    }
}

enum Got {
    Frame(u64, ReceivedFrame),
    Connected(u64, bool),
    Error(String),
}

fn receive_thread(
    rt: GraftonRuntime,
    source: Source,
    label: &'static str,
    tx: mpsc::Sender<(&'static str, Got)>,
    stop: Arc<AtomicBool>,
) -> Result<std::thread::JoinHandle<()>, String> {
    let rx = rt.receiver(source).map_err(|e| e.to_string())?;
    std::thread::Builder::new()
        .name(format!("ndi-rx-{label}"))
        .spawn(move || {
            let mut connected = false;
            while !stop.load(Ordering::Relaxed) {
                match rx.capture_video(Duration::from_millis(100)) {
                    Ok(Some(f)) => {
                        let now = clock::mono_ns();
                        if !connected {
                            connected = true;
                            let _ = tx.send((label, Got::Connected(now, true)));
                        }
                        if tx.send((label, Got::Frame(now, f))).is_err() {
                            return;
                        }
                    }
                    Ok(None) => {
                        let c = rx.is_connected();
                        if c != connected {
                            connected = c;
                            let _ = tx.send((label, Got::Connected(clock::mono_ns(), c)));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send((label, Got::Error(e.to_string())));
                        return;
                    }
                }
            }
        })
        .map_err(|e| e.to_string())
}

/// The `stoppedEarly` text for a watchdog decision. FILL's lead-in text is the existing one
/// (ADR 0094); the steady-state text names the plane(s) that went silent.
fn stall_reason(stall: &Stall, opts: &Options, judged: usize, lead_in: usize) -> String {
    let names = |planes: &[WatchedPlane]| {
        planes
            .iter()
            .map(|p| p.label())
            .collect::<Vec<_>>()
            .join(" or ")
    };
    match stall {
        Stall::LeadIn { missing } => {
            let fill = missing.contains(&WatchedPlane::Fill);
            let key = missing.contains(&WatchedPlane::Key);
            match (fill, key) {
                (true, false) => format!(
                    "no readable FILL frame within {:?} ({lead_in} unreadable received)",
                    opts.lead_in_timeout
                ),
                (true, true) => format!(
                    "no readable FILL frame within {:?} ({lead_in} unreadable received), and no KEY frame",
                    opts.lead_in_timeout
                ),
                _ => format!(
                    "no KEY frame within {:?} (FILL readable)",
                    opts.lead_in_timeout
                ),
            }
        }
        Stall::Frame { planes } => format!(
            "no {} frame for {:?} ({judged} FILL frames judged so far)",
            names(planes),
            opts.frame_timeout
        ),
    }
}

fn probe_json(p: Option<Probe>) -> serde_json::Value {
    match p {
        Some(p) => serde_json::json!({"counter": p.counter, "hash": p.hash, "step": p.step}),
        None => serde_json::Value::Null,
    }
}

/// Find the source(s), receive, decode and judge. Prints progress to stderr.
pub fn run(opts: &Options) -> Result<ReceiverReport, RunError> {
    let rt = Grafton::new()
        .detect_runtime()
        .map_err(RunError::RuntimeMissing)?;
    let other = RunError::Other;
    let mut fields = ReceiverFields {
        source: opts.name.clone(),
        runtime_version: rt.version(),
        ..ReceiverFields::default()
    };
    let t_find = Instant::now();
    let names = opts.layout.sources(&opts.name);
    let labels: [&'static str; 2] = ["fill", "key"];
    let mut sources = Vec::new();
    for n in &names {
        let left = opts.find_timeout.saturating_sub(t_find.elapsed());
        match rt.find_source(n, left.max(Duration::from_millis(500))) {
            Ok(Some(s)) => {
                fields.sources_found.push(s.name().to_owned());
                sources.push(s);
            }
            Ok(None) => {
                let visible = rt.list_sources(Duration::from_secs(1)).unwrap_or_default();
                return Err(other(format!(
                    "source {n:?} not found within {:?}; visible: {visible:?}",
                    opts.find_timeout
                )));
            }
            Err(e) => return Err(other(e.to_string())),
        }
    }
    eprintln!(
        "noplayout-oracle: receiving {:?} (NDI runtime {})",
        fields.sources_found, fields.runtime_version
    );
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let mut threads = Vec::new();
    for (i, s) in sources.into_iter().enumerate() {
        threads.push(
            receive_thread(rt.clone(), s, labels[i], tx.clone(), stop.clone()).map_err(other)?,
        );
    }
    drop(tx);

    let mut stream = match &opts.stream {
        Some(p) => Some(std::io::BufWriter::new(
            std::fs::File::create(p).map_err(|e| other(format!("{}: {e}", p.display())))?,
        )),
        None => None,
    };
    let mut fills: Vec<FillFrame> = Vec::new();
    let mut keys: Vec<KeyFrame> = Vec::new();
    let mut lead_in = 0usize;
    let mut first_frame: HashMap<&str, Instant> = HashMap::new();
    let want = if opts.frames == 0 && opts.stream.is_some() {
        usize::MAX
    } else {
        opts.spec.warmup + opts.frames
    };
    let started = Instant::now();
    // Per-plane watchdog (ADR 0110 §3): lead-in until each required plane's first frame,
    // `frame_timeout` from each plane's own last arrival after that, a plane done once it has
    // its frames. KEY is required in the Separate Fill & Key layout only.
    let key_required = opts.layout == Layout::FillKey;
    let mut wd = Watchdog::new(
        started,
        key_required,
        opts.lead_in_timeout,
        opts.frame_timeout,
    );
    // Once FILL has its frames: the timecode of the last judged FILL. The KEY plane is done
    // when a KEY frame at or after that timecode has arrived (the KEY of the last FILL).
    let mut last_fill_tc: Option<i64> = None;
    let mut last_progress = Instant::now();
    loop {
        if wd.complete() {
            break;
        }
        if let Some(stall) = wd.check(Instant::now()) {
            fields.stopped_early = Some(stall_reason(
                &stall,
                opts,
                fills.len().saturating_sub(opts.spec.warmup),
                lead_in,
            ));
            break;
        }
        let Ok((label, got)) = rx.recv_timeout(Duration::from_millis(50)) else {
            if rx.try_iter().next().is_none() && threads.iter().all(|t| t.is_finished()) {
                fields
                    .stopped_early
                    .get_or_insert("receiver threads ended".into());
                break;
            }
            continue;
        };
        match got {
            Got::Error(e) => {
                fields.stopped_early = Some(format!("{label}: {e}"));
                break;
            }
            Got::Connected(at, c) => {
                if !c {
                    fields.disconnects += 1;
                }
                // Wall time too, so a loss can be set against the sender's own log (D-043
                // run 1: the receiver went 16 s without frames and the sender saw its receiver
                // count fall 1 → 0 → 1; which side let go needs both clocks).
                let wall = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis());
                eprintln!(
                    "noplayout-oracle: connection: {label} {} at mono {} ns, wall {}.{:03} s UTC (unix)",
                    if c { "connected" } else { "disconnected" },
                    at,
                    wall / 1000,
                    wall % 1000
                );
                if let Some(s) = &mut stream {
                    let _ = writeln!(
                        s,
                        "{}",
                        serde_json::json!({"plane": label, "event": if c {"connected"} else {"disconnected"}, "atNs": at})
                    );
                    let _ = s.flush();
                }
            }
            Got::Frame(at, f) => {
                let now = Instant::now();
                if first_frame.len() < names.len() {
                    first_frame.entry(label).or_insert(now);
                    if first_frame.len() == names.len() {
                        fields.connect_ms = t_find.elapsed().as_secs_f64() * 1e3;
                    }
                }
                if label == "key" {
                    wd.observe(WatchedPlane::Key, now, true);
                    let k = decode_key(at, &f);
                    if last_fill_tc.is_some_and(|tc| k.tc_100ns >= tc) {
                        wd.mark_done(WatchedPlane::Key);
                    }
                    if let Some(s) = &mut stream {
                        let _ = writeln!(
                            s,
                            "{}",
                            serde_json::json!({"plane": "key", "arrivalNs": at, "tc": k.tc_100ns, "alphaN": k.alpha_n})
                        );
                        let _ = s.flush();
                    }
                    if !fills.is_empty() || opts.stream.is_some() {
                        keys.push(k);
                    }
                    continue;
                }
                let d = decode_fill(at, &f, opts.layout);
                wd.observe(WatchedPlane::Fill, now, d.a.is_some());
                if let Some(s) = &mut stream {
                    let p = decode::Plane {
                        width: f.width,
                        height: f.height,
                        bpp: 4,
                        data: &f.data,
                        crops: &[],
                    };
                    let _ = writeln!(
                        s,
                        "{}",
                        serde_json::json!({
                            "plane": "fill", "arrivalNs": at, "tc": d.tc_100ns,
                            "a": d.a.map(|(n, _)| n), "b": d.b.map(|(n, _)| n),
                            "probe": probe_json(decode::read_probe(&p)),
                            "alphaN": d.alpha.and_then(|(n, _)| n),
                        })
                    );
                    let _ = s.flush();
                }
                if fills.is_empty() && d.a.is_none() {
                    lead_in += 1;
                    continue;
                }
                if fills.is_empty() {
                    // KEY frames before the first readable FILL belong to the lead-in.
                    keys.retain(|k| k.tc_100ns >= d.tc_100ns);
                    eprintln!(
                        "noplayout-oracle: first readable frame after {lead_in} lead-in frame(s), {:.1} s",
                        started.elapsed().as_secs_f64()
                    );
                }
                if fills.len() < want {
                    fills.push(d);
                }
                if fills.len() >= want && last_fill_tc.is_none() {
                    let tc = fills.last().map_or(i64::MIN, |f| f.tc_100ns);
                    last_fill_tc = Some(tc);
                    wd.mark_done(WatchedPlane::Fill);
                    // The KEY of that timecode may already be here (KEY ahead of FILL).
                    if keys.iter().any(|k| k.tc_100ns >= tc) {
                        wd.mark_done(WatchedPlane::Key);
                    }
                }
                if last_progress.elapsed() > Duration::from_secs(30) {
                    last_progress = Instant::now();
                    eprintln!(
                        "noplayout-oracle: {} FILL / {} KEY frames received",
                        fills.len(),
                        keys.len()
                    );
                }
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    for t in threads {
        let _ = t.join();
    }
    fields.lead_in = lead_in;
    Ok(judge(opts, &fills, &keys, fields))
}
