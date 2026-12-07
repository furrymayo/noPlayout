//! Receiver-path row identity (ADR 0110; round-3 amendment, R4), through the real
//! [`receiver::judge`] on synthetic decoded wire frames: not mini timing evidence. Every piece
//! of identity the receiver observes (each frame's geometry **and** rate, on both planes) must
//! agree with what the run was told to judge before the D-038 first-air bar can apply; mixed,
//! unknown or contradictory identity is judged strictly. The first test is the independent
//! reviewer's control (card t_6d1aa9d9, `reviewer_rate_identity.rs`), adapted only for
//! `cargo fmt`; on 76eae28 it selected `D038FirstAir` for an observed 50/1 stream judged as
//! 60000/1001 (the run still FAILed overall on `frameRate`).

use noplayout_ndi::PixelFormat;
use noplayout_oracle::analyze::{Mode, RepeatBar, Spec};
use noplayout_oracle::receiver::{
    self, FillFrame, KeyFrame, Layout, Options, ReceiverFields, ReceiverReport,
};

const HD: (u32, u32) = (1920, 1080);
const UHD: (u32, u32) = (3840, 2160);
const A5994: (u32, u32) = (60000, 1001);

/// One mode-A slot `k` of a clean 59.94 run at `size`, stamped with `rate` on the wire.
fn fill(k: u64, size: (u32, u32), rate: (u32, u32)) -> FillFrame {
    FillFrame {
        arrival_ns: 5_000_000_000 + k * 1_001_000_000 / 60,
        tc_100ns: 17_000_000_000_000_000 + (k * 10_010_000 / 60) as i64,
        width: size.0,
        height: size.1,
        fourcc: PixelFormat::Bgra.fourcc(),
        rate_num: rate.0,
        rate_den: rate.1,
        a: Some((k as u32, k * 1_001_000 / 60)),
        b: Some((k as u32, k * 1_001_000 / 60)),
        alpha: Some((Some(k as u32), 0)),
        ramp_colour: std::array::from_fn(|_| Some(255.0)),
        ramp_alpha: std::array::from_fn(|i| Some((17 * i) as f64)),
    }
}

fn spec(mode: Mode, rate: (u32, u32), first_air: bool) -> Spec {
    Spec {
        mode,
        num: rate.0,
        den: rate.1,
        warmup: 0,
        first_air,
        width: None,
        height: None,
    }
}

fn opts(spec: Spec, layout: Layout, size: (u32, u32)) -> Options {
    let mut o = Options::new(spec, "NOPLAYOUT Identity review", layout);
    o.width = size.0;
    o.height = size.1;
    o.frames = 200;
    o
}

fn fills(size: (u32, u32), rate: (u32, u32)) -> Vec<FillFrame> {
    (0..200).map(|k| fill(k, size, rate)).collect()
}

/// The D-038 bar on the exact first-air identity: only on a macOS arm64 judge.
fn hd_bar() -> RepeatBar {
    if Spec::JUDGE_IS_MACOS_ARM64 {
        RepeatBar::D038FirstAir
    } else {
        RepeatBar::Zero
    }
}

fn judge_alpha(o: &Options, f: &[FillFrame]) -> ReceiverReport {
    receiver::judge(o, f, &[], ReceiverFields::default())
}

#[test]
fn contradictory_observed_rate_cannot_select_first_air_exception() {
    let o = opts(spec(Mode::A, A5994, true), Layout::FillAlpha, HD);
    let r = judge_alpha(&o, &fills(HD, (50, 1)));
    println!(
        "pass={} bar={:?} rate_ok={} failures={:?}",
        r.report.pass, r.report.repeat_bar, r.receiver.frame_rate_ok, r.report.failures
    );
    assert!(!r.report.pass, "frameRate already prevents an overall PASS");
    assert_eq!(
        r.report.repeat_bar,
        RepeatBar::Zero,
        "contradictory observed 50/1 rate is not known 60000/1001 identity"
    );
}

#[test]
fn consistent_hd_5994_identity_is_the_first_air_row() {
    let o = opts(spec(Mode::A, A5994, true), Layout::FillAlpha, HD);
    let r = judge_alpha(&o, &fills(HD, A5994));
    assert!(r.receiver.resolution_ok && r.receiver.frame_rate_ok);
    assert_eq!(r.report.repeat_bar, hd_bar());
    assert!(r.report.pass, "{:?}", r.report.failures);
}

#[test]
fn every_observed_rate_contradiction_is_strict() {
    for wire in [(50, 1), (60, 1), (30000, 1001), (25, 1), (60000, 1000)] {
        let o = opts(spec(Mode::A, A5994, true), Layout::FillAlpha, HD);
        let r = judge_alpha(&o, &fills(HD, wire));
        assert_eq!(r.report.repeat_bar, RepeatBar::Zero, "wire {wire:?}");
        assert_eq!(r.report.repeat_cap, 0, "wire {wire:?}");
        assert!(
            r.report.failures.iter().any(|f| f == "frameRate"),
            "{wire:?}"
        );
    }
    // One contradicting frame in an otherwise consistent stream is enough.
    let o = opts(spec(Mode::A, A5994, true), Layout::FillAlpha, HD);
    let mut f = fills(HD, A5994);
    f[120].rate_num = 50;
    f[120].rate_den = 1;
    let r = judge_alpha(&o, &f);
    assert_eq!(r.report.repeat_bar, RepeatBar::Zero);
    assert!(!r.report.pass);
}

#[test]
fn a_key_plane_rate_or_geometry_contradiction_is_strict() {
    let f = fills(HD, A5994);
    let key = |size: (u32, u32), rate: (u32, u32)| -> Vec<KeyFrame> {
        f.iter()
            .map(|f| KeyFrame {
                arrival_ns: f.arrival_ns + 300_000,
                tc_100ns: f.tc_100ns,
                width: size.0,
                height: size.1,
                fourcc: PixelFormat::Bgrx.fourcc(),
                rate_num: rate.0,
                rate_den: rate.1,
                alpha_n: f.a.map(|(n, _)| n),
                ramp_errors: 0,
                ramp_alpha: std::array::from_fn(|i| Some((17 * i) as f64)),
            })
            .collect()
    };
    let mut fk: Vec<FillFrame> = f.clone();
    for x in &mut fk {
        x.fourcc = PixelFormat::Bgrx.fourcc();
    }
    let o = opts(spec(Mode::A, A5994, true), Layout::FillKey, HD);
    // Control: the matched KEY at the same identity keeps the first-air bar.
    let r = receiver::judge(&o, &fk, &key(HD, A5994), ReceiverFields::default());
    assert_eq!(r.report.repeat_bar, hd_bar(), "{:?}", r.report.failures);
    for (size, rate) in [(HD, (50, 1)), (UHD, A5994)] {
        let r = receiver::judge(&o, &fk, &key(size, rate), ReceiverFields::default());
        assert_eq!(
            r.report.repeat_bar,
            RepeatBar::Zero,
            "key {size:?} {rate:?}"
        );
        assert!(!r.report.pass);
    }
}

#[test]
fn geometry_mode_platform_and_first_air_flags_stay_strict() {
    // Received UHD, or a mixed stream, judged as 1920x1080: strict.
    let o = opts(spec(Mode::A, A5994, true), Layout::FillAlpha, HD);
    assert_eq!(
        judge_alpha(&o, &fills(UHD, A5994)).report.repeat_bar,
        RepeatBar::Zero
    );
    let mut mixed = fills(HD, A5994);
    mixed[50].width = UHD.0;
    mixed[50].height = UHD.1;
    assert_eq!(judge_alpha(&o, &mixed).report.repeat_bar, RepeatBar::Zero);
    // Consistent UHD 59.94: identity known, not the row.
    let o = opts(spec(Mode::A, A5994, true), Layout::FillAlpha, UHD);
    assert_eq!(
        judge_alpha(&o, &fills(UHD, A5994)).report.repeat_bar,
        RepeatBar::Zero
    );
    // Mode B, or not judged for first air, at the exact identity: strict.
    for s in [spec(Mode::B, A5994, true), spec(Mode::A, A5994, false)] {
        let o = opts(s, Layout::FillAlpha, HD);
        assert_eq!(
            judge_alpha(&o, &fills(HD, A5994)).report.repeat_bar,
            RepeatBar::Zero,
            "{s:?}"
        );
    }
    // Other requested rates whose wire agrees: identity known, still not the row.
    for rate in [(50, 1), (30000, 1001), (25, 1)] {
        let o = opts(spec(Mode::A, rate, true), Layout::FillAlpha, HD);
        assert_eq!(
            judge_alpha(&o, &fills(HD, rate)).report.repeat_bar,
            RepeatBar::Zero,
            "{rate:?}"
        );
    }
    // Platform: the same identity on another judge host is strict (the predicate).
    let mut s = spec(Mode::A, A5994, true);
    (s.width, s.height) = (Some(HD.0), Some(HD.1));
    assert_eq!(s.repeat_bar_on(false), RepeatBar::Zero);
    assert_eq!(s.repeat_bar_on(true), RepeatBar::D038FirstAir);
}
