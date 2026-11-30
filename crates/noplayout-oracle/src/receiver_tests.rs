//! The receiver-side judgement on synthetic wire frames (no NDI runtime): what the output
//! process puts on the wire for each M2-D1 row, decoded and judged by [`receiver::judge`], and
//! each receiver-only detector tripped by one defect.

use crate::analyze::{Mode, Spec};
use crate::layout;
use crate::receiver::{self, Fill, FillFrame, KeyFrame, Layout, Options, ReceiverFields};
use noplayout_ndi::{PixelFormat, ReceivedFrame};

const W: u32 = 640;
const H: u32 = 480;
const RATE: (u32, u32) = (60000, 1001);
const PERIOD_100NS: i64 = 166_833;
const PERIOD_NS: u64 = 16_683_333;
const U0: i64 = 17_000_000_000_000_000;
const EPOCH_NS: u64 = 5_000_000_000;
/// Mode A: one paint per slot, `s` one output period apart.
const P_SRC_US: u64 = 16_683;

fn spec() -> Spec {
    Spec {
        mode: Mode::A,
        num: RATE.0,
        den: RATE.1,
        warmup: 5,
    }
}

fn opts(layout: Layout, frames: usize) -> Options {
    let mut o = Options::new(spec(), "NOPLAYOUT Test", layout);
    o.frames = frames;
    o.width = W;
    o.height = H;
    o
}

/// The premultiplied paint `n` (as CEF delivers it), `s = n · P_src`.
fn premul(n: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (W * H * 4) as usize];
    layout::paint(&mut buf, W, H, n, u64::from(n) * P_SRC_US, n);
    buf
}

fn unpremul(c: u8, a: u8) -> u8 {
    let (c, a) = (u32::from(c), u32::from(a));
    (c * 255 + a / 2)
        .checked_div(a)
        .map_or(0, |v| v.min(255) as u8)
}

/// Fill+Alpha, Unshaped (M2-D1 row 1): straight BGR, A as rendered.
fn wire_fill_alpha(n: u32) -> Vec<u8> {
    let mut p = premul(n);
    for px in p.as_chunks_mut::<4>().0 {
        let a = px[3];
        for c in &mut px[..3] {
            *c = unpremul(*c, a);
        }
    }
    p
}

/// FILL + KEY, Shaped (row 3): FILL = P.rgb unchanged, X = 255; KEY = A expanded, X = 255.
fn wire_fill_key(n: u32) -> (Vec<u8>, Vec<u8>) {
    let p = premul(n);
    let mut fill = p.clone();
    let mut key = p.clone();
    for (f, k) in fill
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(key.as_chunks_mut::<4>().0.iter_mut())
    {
        let a = f[3];
        f[3] = 255;
        k.copy_from_slice(&[a, a, a, 255]);
    }
    (fill, key)
}

fn frame(k: u64, format: PixelFormat, data: Vec<u8>) -> ReceivedFrame {
    ReceivedFrame {
        width: W,
        height: H,
        fourcc: format.fourcc(),
        rate_num: RATE.0,
        rate_den: RATE.1,
        timecode_100ns: U0 + k as i64 * PERIOD_100NS,
        metadata: None,
        data,
    }
}

fn arrival(k: u64) -> u64 {
    EPOCH_NS + k * PERIOD_NS + 2_000_000
}

/// A clean Fill+Alpha run: slot `k` carries paint `k + 1`.
fn fill_alpha_frames(slots: u64) -> Vec<FillFrame> {
    (0..slots)
        .map(|k| {
            let f = frame(k, PixelFormat::Bgra, wire_fill_alpha(k as u32 + 1));
            receiver::decode_fill(arrival(k), &f, Layout::FillAlpha)
        })
        .collect()
}

fn fill_key_frames(slots: u64) -> (Vec<FillFrame>, Vec<KeyFrame>) {
    let mut fills = Vec::new();
    let mut keys = Vec::new();
    for k in 0..slots {
        let (fill, key) = wire_fill_key(k as u32 + 1);
        fills.push(receiver::decode_fill(
            arrival(k),
            &frame(k, PixelFormat::Bgrx, fill),
            Layout::FillKey,
        ));
        keys.push(receiver::decode_key(
            arrival(k) + 300_000,
            &frame(k, PixelFormat::Bgrx, key),
        ));
    }
    (fills, keys)
}

fn failures(r: &receiver::ReceiverReport) -> Vec<&str> {
    let mut f: Vec<&str> = r.report.failures.iter().map(String::as_str).collect();
    f.sort_unstable();
    f
}

#[test]
fn clean_fill_alpha_run_passes_with_the_receiver_fields() {
    let o = opts(Layout::FillAlpha, 50);
    let fills = fill_alpha_frames(55);
    let r = receiver::judge(&o, &fills, &[], ReceiverFields::default());
    assert!(r.report.pass, "{r:?}");
    assert_eq!(r.report.frames, 50);
    let x = &r.receiver;
    assert_eq!((x.width, x.height), (W, H));
    assert_eq!((x.rate_num, x.rate_den), RATE);
    assert_eq!(x.fourcc_fill, "BGRA");
    assert_eq!(x.fourcc_key, None);
    assert!(x.resolution_ok && x.frame_rate_ok && x.fourcc_ok);
    assert_eq!((x.arrival_gaps, x.key_arrival_gaps), (0, 0));
    assert!((x.max_arrival_gap_ms - 16.683).abs() < 0.01, "{x:?}");
    assert_eq!(x.fill_key_tc_mismatch, 0);
    // 15 ramp steps with a ≥ 16 per judged frame, every one exact.
    assert_eq!(x.alpha_round_trip_checked, 50 * 15);
    assert_eq!(x.alpha_round_trip_errors, 0);
    assert_eq!(x.alpha_round_trip_max_err, 0.0);
    assert_eq!(r.report.unpaired, 0);
    assert_eq!(r.report.key_mismatch, 0);
    assert_eq!(r.report.ramp_errors, 0);
    // The JSON keeps the dump path's keys at the top level and adds `receiver`.
    let v: serde_json::Value = serde_json::to_value(&r).unwrap();
    assert_eq!(v["pass"], true);
    // `s` is a whole number of µs per paint, `tc` a whole number of 100 ns ticks: the lag
    // drifts 0.3 µs a frame on these synthetic frames, nothing more.
    assert!(v["lagBandMs"].as_f64().unwrap() < 0.05, "{v}");
    assert_eq!(v["receiver"]["layout"], "fill-alpha");
    assert_eq!(v["receiver"]["fillType"], "unshaped");
}

#[test]
fn clean_fill_key_run_passes_and_pairs_key_by_timecode() {
    let o = opts(Layout::FillKey, 50);
    let (fills, keys) = fill_key_frames(55);
    let r = receiver::judge(&o, &fills, &keys, ReceiverFields::default());
    assert!(r.report.pass, "{r:?}");
    assert_eq!(r.receiver.fourcc_fill, "BGRX");
    assert_eq!(r.receiver.fourcc_key.as_deref(), Some("BGRX"));
    assert_eq!(r.receiver.alpha_round_trip_checked, 50 * 15);
    assert_eq!(r.receiver.alpha_round_trip_errors, 0);
    assert_eq!(r.receiver.fill_key_tc_mismatch, 0);
    assert_eq!(r.receiver.key_arrival_gaps, 0);
}

#[test]
fn receiver_only_detectors_each_trip_on_their_defect() {
    let o = opts(Layout::FillAlpha, 50);
    let clean = fill_alpha_frames(55);

    let mut small = clean.clone();
    small[20].width = 1280;
    let r = receiver::judge(&o, &small, &[], ReceiverFields::default());
    assert_eq!(failures(&r), ["resolution"], "{r:?}");

    let mut rate = clean.clone();
    rate[20].rate_num = 50;
    rate[20].rate_den = 1;
    let r = receiver::judge(&o, &rate, &[], ReceiverFields::default());
    assert_eq!(failures(&r), ["frameRate"]);

    let mut fourcc = clean.clone();
    fourcc[20].fourcc = PixelFormat::Bgrx.fourcc();
    let r = receiver::judge(&o, &fourcc, &[], ReceiverFields::default());
    assert_eq!(failures(&r), ["fourcc"]);

    // Frames 30.. arrive 3 periods late (timecodes untouched): one gap of 3 periods.
    let mut late = clean.clone();
    for f in &mut late[30..] {
        f.arrival_ns += 3 * PERIOD_NS;
    }
    let r = receiver::judge(&o, &late, &[], ReceiverFields::default());
    assert_eq!(failures(&r), ["arrivalGaps"]);
    assert_eq!(r.receiver.arrival_gaps, 1);
    assert!((r.receiver.max_arrival_gap_ms - 4.0 * 16.683).abs() < 0.01);

    // The run ended early, and with fewer frames than asked.
    let r = receiver::judge(
        &o,
        &clean[..40],
        &[],
        ReceiverFields {
            stopped_early: Some("no frame for 10 s".into()),
            ..ReceiverFields::default()
        },
    );
    assert_eq!(failures(&r), ["frames", "incomplete"]);
}

#[test]
fn alpha_round_trip_catches_a_wrong_level_and_a_wrong_fill_type() {
    let o = opts(Layout::FillAlpha, 50);
    let mut frames = fill_alpha_frames(55);
    // Step 8's alpha read back 2 LSB low on one frame: the ramp check (keyMismatch, as the
    // dump path labels it) and the round trip both see it.
    frames[20].ramp_alpha[8] = Some(17.0 * 8.0 - 2.0);
    let mut alpha = frames[20].alpha.unwrap();
    alpha.1 = 1;
    frames[20].alpha = Some(alpha);
    let r = receiver::judge(&o, &frames, &[], ReceiverFields::default());
    assert_eq!(failures(&r), ["alphaRoundTrip", "keyMismatch"], "{r:?}");
    assert_eq!(r.receiver.alpha_round_trip_errors, 1);
    assert!((r.receiver.alpha_round_trip_max_err - 2.0).abs() < 0.01);

    // A premultiplied (Shaped) FILL judged as Unshaped: the colour is 17·i, not 255, so
    // re-premultiplying gives (17·i)² / 255, wrong at every step above a = 16 except the
    // opaque one (a = 255, where straight and premultiplied agree).
    let o = opts(Layout::FillKey, 50);
    let (fills, keys) = fill_key_frames(55);
    let mut as_unshaped = o.clone();
    as_unshaped.fill = Fill::Unshaped;
    let r = receiver::judge(&as_unshaped, &fills, &keys, ReceiverFields::default());
    assert_eq!(failures(&r), ["alphaRoundTrip"]);
    assert_eq!(r.receiver.alpha_round_trip_errors, 50 * 14);
}

#[test]
fn a_key_from_another_paint_fails_pairing_both_ways() {
    let o = opts(Layout::FillKey, 50);
    let (fills, mut keys) = fill_key_frames(55);
    // Slot 30's KEY carries paint 30 (the previous one) under slot 30's timecode.
    let (_, prev_key) = wire_fill_key(30);
    keys[30] = receiver::decode_key(arrival(30), &frame(30, PixelFormat::Bgrx, prev_key));
    let r = receiver::judge(&o, &fills, &keys, ReceiverFields::default());
    assert_eq!(failures(&r), ["fillKeyTimecode", "keyMismatch"], "{r:?}");
    assert_eq!(r.report.key_mismatch, 1);
    assert_eq!(r.receiver.fill_key_tc_mismatch, 1);

    // A KEY plane that stops for 300 ms (injection 8 seen at the receiver): unpaired FILL
    // slots, a KEY timecode step and a KEY arrival gap; FILL untouched.
    let (fills, mut keys) = fill_key_frames(55);
    keys.drain(30..48);
    for k in &mut keys[30..] {
        k.arrival_ns += 0; // arrivals keep their slot times: the gap is the missing frames
    }
    let r = receiver::judge(&o, &fills, &keys, ReceiverFields::default());
    assert_eq!(
        failures(&r),
        ["arrivalGaps", "keyTimecode", "unpaired"],
        "{r:?}"
    );
    assert_eq!(r.report.unpaired, 18);
    assert_eq!(r.receiver.key_arrival_gaps, 1);
    assert_eq!((r.report.timecode_errors, r.report.skips), (0, 0));
}
