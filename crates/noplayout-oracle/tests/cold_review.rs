//! Cold reviewer probes (post-merge review R4, card t_dea3084b), kept as a regression test:
//! synthetic decoded wire frames, not mini timing evidence. On the reviewed merge (829162c)
//! `d038_must_not_relax_2160_row` failed: a 3840 × 2160 59.94 mode-A row with one paired hold
//! passed under `first_air` (`repeatCap` 3). ADR 0110 binds the D-038 exception to the exact
//! 1920 × 1080 row. Adapted from the reviewer's file only for the explicit geometry on `Spec`
//! (`width` / `height`) and for `cargo fmt`; the assertions are the reviewer's.
use noplayout_ndi::PixelFormat;
use noplayout_oracle::analyze::{Mode, Spec};
use noplayout_oracle::receiver::{self, FillFrame, Layout, Options, ReceiverFields};
fn frames(width: u32, height: u32, hold: bool) -> Vec<FillFrame> {
    (0..200u64)
        .map(|k| {
            let n = if hold && k == 80 { 79 } else { k };
            let stamp = n * 1_001_000 / 60;
            FillFrame {
                arrival_ns: 5_000_000_000 + k * 1_001_000_000 / 60,
                tc_100ns: 17000000000000000 + (k * 10_010_000 / 60) as i64,
                width,
                height,
                fourcc: PixelFormat::Bgra.fourcc(),
                rate_num: 60000,
                rate_den: 1001,
                a: Some((n as u32, stamp)),
                b: Some((n as u32, stamp)),
                alpha: Some((Some(n as u32), 0)),
                ramp_colour: std::array::from_fn(|_| Some(255.0)),
                ramp_alpha: std::array::from_fn(|i| Some((17 * i) as f64)),
            }
        })
        .collect()
}
fn judged(w: u32, h: u32, hold: bool, first_air: bool) -> receiver::ReceiverReport {
    let spec = Spec {
        mode: Mode::A,
        num: 60000,
        den: 1001,
        warmup: 0,
        first_air,
        width: Some(w),
        height: Some(h),
    };
    let mut o = Options::new(spec, "NOPLAYOUT Cold review", Layout::FillAlpha);
    o.width = w;
    o.height = h;
    o.frames = 200;
    receiver::judge(&o, &frames(w, h, hold), &[], ReceiverFields::default())
}
#[test]
fn control_1080_first_air_accepts_one_paired_hold() {
    let r = judged(1920, 1080, true, true);
    println!("1080 first_air: {}", serde_json::to_string(&r).unwrap());
    // The reviewer's control: on the macOS arm64 judge the paired hold is within the cap.
    assert_eq!(
        r.report.pass,
        Spec::JUDGE_IS_MACOS_ARM64,
        "{:?}",
        r.report.failures
    );
}
#[test]
fn control_2160_strict_rejects_a_hold() {
    let r = judged(3840, 2160, true, false);
    println!(
        "2160 strict: pass={} failures={:?}",
        r.report.pass, r.report.failures
    );
    assert!(!r.report.pass);
}
#[test]
fn d038_must_not_relax_2160_row() {
    let r = judged(3840, 2160, true, true);
    println!(
        "2160 first_air: pass={} repeats={} cap={} bar={:?} failures={:?}",
        r.report.pass,
        r.report.repeats,
        r.report.repeat_cap,
        r.report.repeat_bar,
        r.report.failures
    );
    assert!(
        !r.report.pass,
        "D-038 is restricted to 1080p59.94, but 2160p hold was accepted"
    );
}
#[test]
fn no_environment_policy_is_not_the_reference_profile() {
    // The bare parse default stays `qos` (ADR 0109 supplies the first-air default from the
    // engine, not from this parse).
    assert_eq!(
        noplayout_frames::clock::RtPolicy::parse(None),
        noplayout_frames::clock::RtPolicy::Qos
    );
    println!(
        "unset RT_POLICY is Qos; D-043 sender exports tc-pacer; the engine sets it (ADR 0109)"
    );
}
