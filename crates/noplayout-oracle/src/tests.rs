use crate::analyze::{Event, LagBandRule, Mode, Observed, Spec, StepRule, analyze};
use crate::decode::{self, Plane};
use crate::layout;

/// FILL (straight BGRA) and KEY of a premultiplied BGRA frame, as the output process makes them.
fn planes(src: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut fill = Vec::with_capacity(src.len());
    let mut key = Vec::with_capacity(src.len() / 4);
    for p in src.chunks(4) {
        let a = u32::from(p[3]);
        for &c in &p[..3] {
            fill.push(
                (u32::from(c) * 255 + a / 2)
                    .checked_div(a)
                    .map_or(0, |v| v.min(255) as u8),
            );
        }
        fill.push(255);
        key.push(p[3]);
    }
    (fill, key)
}

fn crop(data: &[u8], w: u32, bpp: u32, crops: &[[u32; 4]]) -> Vec<u8> {
    let mut out = Vec::new();
    for &[x, y, cw, ch] in crops {
        for row in y..y + ch {
            let s = ((row * w + x) * bpp) as usize;
            out.extend_from_slice(&data[s..s + (cw * bpp) as usize]);
        }
    }
    out
}

/// D-050 (2160p): the pattern decodes at both geometries, whole and through the dump crops;
/// and the page the 12-05 UHD rows aired (the graphic's slot 1920×1080 in a 3840×2160 page,
/// so the canvas drawn at half scale in the top-left quarter, patch B absent) is unreadable,
/// never a wrong value. The fix was engine-side (`renderCharacteristics`, ADR 0111 amendment);
/// the pattern and the decoder are unchanged.
#[test]
fn pattern_decodes_at_both_sizes_and_a_half_scale_page_never_reads() {
    let (n, s) = (0x0012_3456, 0x00_0102_0304_u64 | (1 << 38));
    for (w, h) in [(1920u32, 1080u32), (3840, 2160)] {
        let mut buf = vec![0u8; (w * h * 4) as usize];
        layout::paint(&mut buf, w, h, n, s, n);
        let (fill, key) = planes(&buf);
        let crops = layout::crops(w, h);
        let (fc, kc) = (crop(&fill, w, 4, &crops), crop(&key, w, 1, &crops));
        for (fd, kd, cr) in [
            (&fill[..], &key[..], &[][..]),
            (&fc[..], &kc[..], &crops[..]),
        ] {
            let f = Plane {
                width: w,
                height: h,
                bpp: 4,
                data: fd,
                crops: cr,
            };
            let k = Plane {
                width: w,
                height: h,
                bpp: 1,
                data: kd,
                crops: cr,
            };
            assert_eq!(
                decode::read_patch(&f, layout::patch_a()),
                Some((n, s)),
                "{w}x{h}"
            );
            assert_eq!(
                decode::read_patch(&f, layout::patch_b(w, h)),
                Some((n, s)),
                "{w}x{h}"
            );
            assert_eq!(decode::read_alpha(&k), Some(n), "{w}x{h}");
            assert_eq!(decode::ramp_errors(&k), 0, "{w}x{h}");
        }
    }
    // The 12-05 UHD page: a 3840×2160 canvas squeezed into a 1920×1080 box at the top left.
    let (w, h) = (3840u32, 2160u32);
    let mut full = vec![0u8; (w * h * 4) as usize];
    layout::paint(&mut full, w, h, n, s, n);
    let mut page = vec![0u8; full.len()];
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let (d, src) = (
                ((y * w + x) * 4) as usize,
                ((2 * y * w + 2 * x) * 4) as usize,
            );
            page[d..d + 4].copy_from_slice(&full[src..src + 4]);
        }
    }
    let (fill, key) = planes(&page);
    let f = Plane {
        width: w,
        height: h,
        bpp: 4,
        data: &fill,
        crops: &[],
    };
    let k = Plane {
        width: w,
        height: h,
        bpp: 1,
        data: &key,
        crops: &[],
    };
    assert_eq!(decode::read_patch(&f, layout::patch_a()), None);
    assert_eq!(decode::read_patch(&f, layout::patch_b(w, h)), None);
    assert_ne!(decode::read_alpha(&k), Some(n));
    assert!(decode::ramp_errors(&k) > 0);
}

#[test]
fn encode_decode_round_trip_whole_and_cropped() {
    let (w, h) = (1920, 1080);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let (n, s) = (0x00ab_cdef, 0x00_fedc_ba98_u64 | (1 << 39));
    layout::paint(&mut buf, w, h, n, s, n);
    let (fill, key) = planes(&buf);
    let f = Plane {
        width: w,
        height: h,
        bpp: 4,
        data: &fill,
        crops: &[],
    };
    let k = Plane {
        width: w,
        height: h,
        bpp: 1,
        data: &key,
        crops: &[],
    };
    assert_eq!(decode::read_patch(&f, layout::patch_a()), Some((n, s)));
    assert_eq!(decode::read_patch(&f, layout::patch_b(w, h)), Some((n, s)));
    assert_eq!(decode::read_alpha(&k), Some(n));
    assert_eq!(decode::ramp_errors(&k), 0);

    let crops = layout::crops(w, h);
    let (fc, kc) = (crop(&fill, w, 4, &crops), crop(&key, w, 1, &crops));
    let f = Plane {
        width: w,
        height: h,
        bpp: 4,
        data: &fc,
        crops: &crops,
    };
    let k = Plane {
        width: w,
        height: h,
        bpp: 1,
        data: &kc,
        crops: &crops,
    };
    assert_eq!(decode::read_patch(&f, layout::patch_b(w, h)), Some((n, s)));
    assert_eq!(decode::read_alpha(&k), Some(n));
    assert_eq!(decode::ramp_errors(&k), 0);

    // A flipped cell breaks parity: unreadable, never a wrong value.
    let mut bad = fill.clone();
    for y in 0..16 {
        for x in 16..32 {
            let i = ((y * w + x) * 4) as usize;
            bad[i..i + 3].iter_mut().for_each(|c| *c = 255 - *c);
        }
    }
    let f = Plane {
        width: w,
        height: h,
        bpp: 4,
        data: &bad,
        crops: &[],
    };
    assert_eq!(decode::read_patch(&f, layout::patch_a()), None);
}

/// PLAN §5.5's model (`oracle_model.py` rev 4), in exact integer arithmetic: output slot `k` at
/// `T_k`, source frame `i` stamped `s_i = φ + i·P_src`, painted 2 ms later, selector "newest
/// paint with painted_at ≤ T_k − 1 ms". Returns what a receiver would decode.
fn model(
    num: u32,
    den: u32,
    src: (i128, i128),
    phi: (i128, i128),
    mutate: Option<&str>,
) -> Vec<Observed> {
    let (sn, sd) = src;
    let (pn, pd) = phi;
    let (lat, guard, g) = (2_000_000i128, 1_000_000i128, 1_000_000_000i128);
    let (warm, frames) = (120usize, 10_000usize);
    let mut rows: Vec<(i128, i128, i128)> = (0..=(warm + frames) as i128)
        .map(|k| {
            let t = k * i128::from(den) * g / i128::from(num) + g;
            let i = ((t - guard - lat) * sn * pd - pn * g * sd).div_euclid(g * sd * pd);
            let s_ns = (pn + i * pd) * g * sd / (pd * sn);
            (t, i, s_ns)
        })
        .collect();
    match mutate {
        Some("freeze") => {
            let base = rows[warm + 500].2;
            for r in &mut rows[warm + 500..warm + 510] {
                r.2 = base;
            }
        }
        Some("repeat") => {
            rows[warm + 500].1 = rows[warm + 499].1;
            rows[warm + 500].2 = rows[warm + 499].2;
        }
        // Two held slots then one dn 3 catch-up (run 3's 1668–1669).
        Some("hold2") => {
            for k in [500, 501] {
                rows[warm + k].1 = rows[warm + 499].1;
                rows[warm + k].2 = rows[warm + 499].2;
            }
        }
        // A UI-thread stall: the page paints nothing for two slots (the output holds twice),
        // then paints once with the stamp three periods on; the counter never increments for
        // the two missed paints. Δn 1 with Δs = 3P at the exit: a step error, not a skip.
        Some("stall-exit") => {
            for k in [500, 501] {
                rows[warm + k].1 = rows[warm + 499].1;
                rows[warm + k].2 = rows[warm + 499].2;
            }
            for r in &mut rows[warm + 502..] {
                r.1 -= 2;
            }
        }
        // D-044's counter-case: the same UI-thread stall (one counted event, its exit a step
        // error) plus one paint stamped 6 ms late far outside the event (two sub-period steps,
        // no hold: not an event). The event's own step error is the event; the late stamp's two
        // are not, so the row still fails `stepErrors` on the D-038 bar.
        Some("stall-exit+late-stamp") => {
            for k in [500, 501] {
                rows[warm + k].1 = rows[warm + 499].1;
                rows[warm + k].2 = rows[warm + 499].2;
            }
            for r in &mut rows[warm + 502..] {
                r.1 -= 2;
            }
            rows[warm + 3000].2 += 6_000_000;
        }
        // One held slot, then the output skips one frame more than it held (dn 3).
        Some("over") => {
            rows[warm + 500].1 = rows[warm + 499].1;
            rows[warm + 500].2 = rows[warm + 499].2;
            let (_, i, s) = rows[warm + 502];
            rows[warm + 501].1 = i;
            rows[warm + 501].2 = s;
            rows.remove(warm + 502);
        }
        // A frame dropped at the sender with the timecode continuous: dn 2 with no hold, and
        // the lag one period lower from there on.
        Some("drop") => {
            for k in (warm + 500)..rows.len() - 1 {
                let (_, i, s) = rows[k + 1];
                rows[k].1 = i;
                rows[k].2 = s;
            }
            rows.pop();
        }
        // One paint stamped 6 ms late with its frame on air on time: a sub-period step, not a
        // hold (the renderer's late begin-frame seen through the rAF stamp).
        Some("late-stamp") => {
            rows[warm + 500].2 += 6_000_000;
        }
        // A hold whose catch-up comes 6 frames later: outside the D-039 window.
        Some("late-catch-up") => {
            for k in (500..506).rev() {
                let (_, i, s) = rows[warm + k - 1];
                rows[warm + k].1 = i;
                rows[warm + k].2 = s;
            }
            // Frames 500..=505 now carry 499..=504's content: one hold at 500 and the lag a
            // period high until 506, where the original content resumes (dn 2 at 506).
        }
        // Trace row 2's 475/476/477 (D-042): the paint before the hold is stamped 9.4 ms late
        // (a Δn 1 frame, lag −9.4), it is held once (+P, the same late stamp), then a dn 2
        // catch-up to the next on-time paint (−P + 9.4). Per step the catch-up comes back 0
        // slots; across 499–501 the lag is back exactly.
        Some("split-lead") => {
            rows[warm + 499].2 += 9_400_000;
            rows[warm + 500].1 = rows[warm + 499].1;
            rows[warm + 500].2 = rows[warm + 499].2;
        }
        // The split on the other side: one hold, then a dn 2 catch-up to a paint stamped 9.4 ms
        // late (over-returns by 9.4), then the next on-time paint (+9.4): back at 502.
        Some("split-trail") => {
            rows[warm + 500].1 = rows[warm + 499].1;
            rows[warm + 500].2 = rows[warm + 499].2;
            rows[warm + 501].2 += 9_400_000;
        }
        // A hold whose dn 2 catch-up brings the lag back only `back` ms of the period and the
        // offset stays: no net return within the window. 8 ms (plainly half) and 12 ms (per
        // step this rounded to one slot under the first D-039 cut; the residual 4.68 ms is over
        // the P/4 tolerance).
        Some("half-return") | Some("short-return") => {
            let back = if mutate == Some("half-return") {
                8_000_000
            } else {
                12_000_000
            };
            rows[warm + 500].1 = rows[warm + 499].1;
            rows[warm + 500].2 = rows[warm + 499].2;
            let period_ns = 1_000_000_000i128 * i128::from(den) / i128::from(num);
            for r in &mut rows[warm + 501..] {
                r.2 -= period_ns - back;
            }
        }
        // A dropped frame directly before a hold: the lag is at its level again after the hold,
        // but the frame before the hold is a skip, not a late-stamped neighbour, so D-042's lead
        // does not apply: the skip is unpaired, the hold unmatched.
        Some("drop-then-hold") => {
            rows[warm + 499].1 = rows[warm + 500].1;
            rows[warm + 499].2 = rows[warm + 500].2;
        }
        _ => {}
    }
    rows.iter()
        .map(|&(t, i, s)| {
            let n = i as u32;
            let s_us = (s / 1000) as u64;
            Observed {
                tc_100ns: (t / 100) as i64,
                a: Some((n, s_us)),
                b: Some((n, s_us)),
                key: Some((Some(n), 0)),
            }
        })
        .collect()
}

/// The model rows are 1920 × 1080 (the geometry the first-air row needs, ADR 0110); the
/// detector tests keep `first_air: false`, so they are strict regardless.
fn spec(mode: Mode, num: u32, den: u32) -> Spec {
    Spec {
        mode,
        num,
        den,
        warmup: 120,
        first_air: false,
        width: Some(1920),
        height: Some(1080),
    }
}

const PHASES: [(i128, i128); 5] = [(0, 1), (1, 4), (1, 2), (3, 4), (999, 1000)];

#[test]
fn model_cases_pass_with_the_expected_skips() {
    // (mode, num, den, source rate, expected skips)
    let cases = [
        (Mode::A, 60000, 1001, (60000, 1001), 0),
        (Mode::B, 60000, 1001, (60, 1), 10),
        (Mode::B, 30000, 1001, (30, 1), 10),
        (Mode::B, 50, 1, (50, 1), 0),
        (Mode::B, 25, 1, (25, 1), 0),
    ];
    for (mode, num, den, src, skips) in cases {
        for phi in PHASES {
            let frames = model(num, den, src, phi, None);
            let tcs: Vec<i64> = frames.iter().map(|f| f.tc_100ns).collect();
            let r = analyze(&spec(mode, num, den), &frames, &tcs);
            let what = format!("{mode:?} {num}/{den} from {src:?} phase {phi:?}: {r:?}");
            assert!(r.pass, "{what}");
            assert_eq!(r.skips, skips, "{what}");
            assert_eq!((r.repeats, r.backwards, r.step_errors), (0, 0, 0), "{what}");
            assert!(r.src_period_ok, "{what}");
        }
    }
    // The B 59.94 band is one source period (16.67 ms, bound 20.8).
    let frames = model(60000, 1001, (60, 1), (1, 2), None);
    let r = analyze(&spec(Mode::B, 60000, 1001), &frames, &[]);
    assert!((r.lag_band_ms - 16.667).abs() < 0.01, "{}", r.lag_band_ms);
}

#[test]
fn model_mutations_fail() {
    let s = spec(Mode::B, 60000, 1001);
    let tcs = |f: &[Observed]| f.iter().map(|f| f.tc_100ns).collect::<Vec<_>>();

    let f = model(60000, 1001, (60, 1), (1, 2), Some("freeze"));
    let r = analyze(&s, &f, &tcs(&f));
    assert!(!r.pass);
    assert_eq!(r.step_errors, 10, "{r:?}");
    assert_eq!(r.ds_nonpositive, 9, "{r:?}");
    assert!(r.failures.contains(&"lagBand".to_owned()), "{r:?}");
    assert!((r.lag_band_ms - 165.8).abs() < 0.1, "{}", r.lag_band_ms);

    let f = model(60000, 1001, (60, 1), (1, 2), Some("repeat"));
    let r = analyze(&s, &f, &tcs(&f));
    assert!(!r.pass);
    assert_eq!(r.repeats, 1);
    assert_eq!(r.skips, 11);
    assert!(r.failures.contains(&"lagBand".to_owned()), "{r:?}");
    assert!((r.lag_band_ms - 32.33).abs() < 0.05, "{}", r.lag_band_ms);
}

/// D-038: the repeat cap is a named bar for mode A at 59.94 judged on macOS arm64 only, and
/// only when the row is judged for first air (`first_air`); the detector tests keep zero.
#[test]
fn d038_repeat_bar_selection() {
    use crate::analyze::{D038_REPEAT_CAP_PER_10_MIN, RepeatBar};
    let a5994 = Spec {
        first_air: true,
        ..spec(Mode::A, 60000, 1001)
    };
    assert_eq!(a5994.repeat_bar_on(true), RepeatBar::D038FirstAir);
    assert_eq!(a5994.repeat_bar_on(false), RepeatBar::Zero);
    assert_eq!(
        spec(Mode::A, 60000, 1001).repeat_bar_on(true),
        RepeatBar::Zero,
        "not a first-air judgment"
    );
    for s in [
        spec(Mode::B, 60000, 1001),
        spec(Mode::A, 50, 1),
        spec(Mode::A, 60, 1),
        spec(Mode::A, 30000, 1001),
    ] {
        let s = Spec {
            first_air: true,
            ..s
        };
        assert_eq!(s.repeat_bar_on(true), RepeatBar::Zero, "{s:?}");
    }
    assert_eq!(a5994.repeat_cap(RepeatBar::Zero, 35_964), 0);
    assert_eq!(
        a5994.repeat_cap(RepeatBar::D038FirstAir, 10_000),
        D038_REPEAT_CAP_PER_10_MIN
    );
    assert_eq!(a5994.repeat_cap(RepeatBar::D038FirstAir, 35_964), 3);
    // A 20-minute run gets 3 per started 10-minute block.
    assert_eq!(a5994.repeat_cap(RepeatBar::D038FirstAir, 71_928), 6);
    assert_eq!(a5994.repeat_cap(RepeatBar::D038FirstAir, 36_000), 6);
}

/// ADR 0110 §1 (post-merge review R4): the D-038 / D-040 / D-044 exceptions are bound to the
/// exact 1920 × 1080 59.94 mode-A first-air row through the one predicate
/// `Spec::first_air_row`. Every other identity is strict: UHD, unknown geometry, mode B, 50,
/// another judge host. The positive control is the 1080 row. Each case is checked on the
/// predicate, on the bar it selects and on the verdict of the pin's repeat shape (one hold,
/// one paired catch-up), which only the first-air row may pass.
#[test]
fn first_air_row_is_bound_to_1920x1080_a5994_on_macos_arm64() {
    use crate::analyze::RepeatBar;
    let tcs = |f: &[Observed]| f.iter().map(|f| f.tc_100ns).collect::<Vec<_>>();
    let row = |mode: Mode, num: u32, den: u32, size: Option<(u32, u32)>| Spec {
        first_air: true,
        width: size.map(|s| s.0),
        height: size.map(|s| s.1),
        ..spec(mode, num, den)
    };
    let hd = Some((1920, 1080));
    // Positive control: the authorised row on the macOS arm64 judge.
    let authorised = row(Mode::A, 60000, 1001, hd);
    assert!(authorised.first_air_row_on(true));
    assert_eq!(authorised.repeat_bar_on(true), RepeatBar::D038FirstAir);
    // Strict: UHD 3840 × 2160 at 59.94 mode A, first air (the reviewer's reproduction).
    let uhd = row(Mode::A, 60000, 1001, Some((3840, 2160)));
    assert!(!uhd.first_air_row_on(true), "{uhd:?}");
    assert_eq!(uhd.repeat_bar_on(true), RepeatBar::Zero);
    // Strict: unknown geometry.
    let unknown = row(Mode::A, 60000, 1001, None);
    assert!(!unknown.first_air_row_on(true), "{unknown:?}");
    assert_eq!(unknown.repeat_bar_on(true), RepeatBar::Zero);
    // Strict: half-known geometry, 1080 + mode B, 1080 + 50, 1080 + 60, 1080 + 29.97.
    for s in [
        Spec {
            height: None,
            ..authorised
        },
        Spec {
            width: None,
            ..authorised
        },
        row(Mode::B, 60000, 1001, hd),
        row(Mode::A, 50, 1, hd),
        row(Mode::A, 60, 1, hd),
        row(Mode::A, 30000, 1001, hd),
        Spec {
            first_air: false,
            ..authorised
        },
    ] {
        assert!(!s.first_air_row_on(true), "{s:?}");
        assert_eq!(s.repeat_bar_on(true), RepeatBar::Zero, "{s:?}");
    }
    // Strict: the authorised row judged off macOS arm64.
    assert!(!authorised.first_air_row_on(false));
    assert_eq!(authorised.repeat_bar_on(false), RepeatBar::Zero);

    // The verdicts follow the predicate: the pin's shape at 59.94 passes (partial) only on the
    // authorised row on the macOS arm64 judge; UHD and unknown geometry fail `repeats`,
    // `skips` and `lagBand` with the exception withheld.
    let f = model(60000, 1001, (60000, 1001), (1, 2), Some("repeat"));
    let on_macos_arm64 = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let r = analyze(&authorised, &f, &tcs(&f));
    assert_eq!(r.pass && r.partial, on_macos_arm64, "{r:?}");
    for s in [uhd, unknown] {
        let r = analyze(&s, &f, &tcs(&f));
        assert_eq!(r.repeat_bar, RepeatBar::Zero, "{s:?}");
        assert_eq!(r.repeat_cap, 0);
        assert_eq!(r.step_rule, StepRule::Written);
        assert_eq!(r.lag_band_rule, LagBandRule::WholeRow);
        for what in ["repeats", "skips", "lagBand"] {
            assert!(r.failures.contains(&what.to_owned()), "{what}: {s:?} {r:?}");
        }
        assert!(!r.pass && !r.partial);
    }
}

/// D-038 in the judge: on the macOS arm64 judge a first-air A 59.94 row with one repeat no
/// longer fails on `repeats`; the same data fails on `repeats` without `first_air`, at A 50
/// and in mode B. The model's repeat is the pin's shape (one held slot, then its dn 2
/// catch-up), so under D-039 the catch-up is a paired skip and under D-040 the held frame is
/// out of the judged band: the row passes as "partial". Off the macOS arm64 judge the same
/// data fails `repeats`, `skips` and `lagBand` (whole-row band = one period).
#[test]
fn d038_cap_applies_to_the_repeat_count_only() {
    let tcs = |f: &[Observed]| f.iter().map(|f| f.tc_100ns).collect::<Vec<_>>();
    let f = model(60000, 1001, (60000, 1001), (1, 2), Some("repeat"));
    let first_air = Spec {
        first_air: true,
        ..spec(Mode::A, 60000, 1001)
    };
    let r = analyze(&first_air, &f, &tcs(&f));
    assert_eq!(r.repeats, 1, "{r:?}");
    assert_eq!(r.repeat_at.len(), 1);
    assert_eq!(r.repeat_at[0].0, 500);
    assert_eq!(
        (r.skips, r.skips_paired, r.skips_unpaired),
        (1, 1, 0),
        "{r:?}"
    );
    assert!((r.lag_band_ms - 16.683).abs() < 0.05, "{}", r.lag_band_ms);
    assert!(r.lag_band_between_events_ms < 1.0, "{r:?}");
    let on_macos_arm64 = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    assert_eq!(r.repeat_cap, if on_macos_arm64 { 3 } else { 0 }, "{r:?}");
    if on_macos_arm64 {
        assert_eq!(r.lag_band_rule, LagBandRule::BetweenEvents);
        assert!(r.pass, "{r:?}");
        assert!(r.partial, "{r:?}");
        assert!((r.lag_band_judged_ms - r.lag_band_between_events_ms).abs() < 1e-9);
    } else {
        assert_eq!(r.lag_band_rule, LagBandRule::WholeRow);
        for what in ["repeats", "skips", "lagBand"] {
            assert!(r.failures.contains(&what.to_owned()), "{what}: {r:?}");
        }
        assert!(!r.partial);
    }

    let r0 = analyze(&spec(Mode::A, 60000, 1001), &f, &tcs(&f));
    assert_eq!((r0.repeats, r0.repeat_cap), (1, 0), "{r0:?}");
    assert_eq!(r0.lag_band_rule, LagBandRule::WholeRow);
    for what in ["repeats", "skips", "lagBand"] {
        assert!(r0.failures.contains(&what.to_owned()), "{what}: {r0:?}");
    }

    let f50 = model(50, 1, (50, 1), (1, 2), Some("repeat"));
    let r50 = analyze(
        &Spec {
            first_air: true,
            ..spec(Mode::A, 50, 1)
        },
        &f50,
        &tcs(&f50),
    );
    assert_eq!((r50.repeats, r50.repeat_cap), (1, 0), "{r50:?}");
    assert!(r50.failures.contains(&"repeats".to_owned()), "{r50:?}");
    assert!(r50.failures.contains(&"skips".to_owned()), "{r50:?}");
    assert!(r50.failures.contains(&"lagBand".to_owned()), "{r50:?}");
}

/// D-039 pairing is the same on every host and rate (only the bar that reads it is gated):
/// a hold and its catch-up within the window pair; two held slots and a dn 3 pair as one
/// event of two repeats; an over-catch-up, a drop with no hold and a catch-up outside the
/// window are unpaired skips.
#[test]
fn d039_pairs_holds_with_their_catch_up_skips() {
    use crate::analyze::D039_CATCH_UP_WINDOW;
    let tcs = |f: &[Observed]| f.iter().map(|f| f.tc_100ns).collect::<Vec<_>>();
    let s = spec(Mode::A, 60000, 1001);
    let run = |m: &str| {
        let f = model(60000, 1001, (60000, 1001), (1, 2), Some(m));
        analyze(&s, &f, &tcs(&f))
    };

    let r = run("repeat");
    assert_eq!(
        (r.repeats, r.skips, r.skips_paired, r.skips_unpaired),
        (1, 1, 1, 0),
        "{r:?}"
    );
    assert_eq!(r.events_total, 1);
    assert_eq!(
        r.events[0],
        Event {
            hold_at: 500,
            lead_at: None,
            held_slots: 1,
            catch_up_at: vec![(501, 2, 1)],
            matched: true,
        }
    );

    let r = run("hold2");
    assert_eq!(
        (r.repeats, r.skips, r.skips_paired, r.skips_unpaired),
        (2, 1, 1, 0),
        "{r:?}"
    );
    assert_eq!(r.events_total, 1);
    assert_eq!(
        r.events[0],
        Event {
            hold_at: 500,
            lead_at: None,
            held_slots: 2,
            catch_up_at: vec![(502, 3, 2)],
            matched: true,
        }
    );
    assert!(
        (r.lag_band_ms - 2.0 * 16.683).abs() < 0.1,
        "{}",
        r.lag_band_ms
    );
    assert!(r.lag_band_between_events_ms < 1.0, "{r:?}");
    assert_eq!((r.step_errors, r.step_errors_in_events), (0, 0), "{r:?}");

    // The UI-stall shape of run 3 (918, 1668–1669) and run 2 (1632–1634): the lag comes back
    // on a Δn 1 frame, so there is no skip to pair; the hold is still the event, matched by
    // the lag's return, and the exit stays a step error (counted as the event's own).
    let r = run("stall-exit");
    assert_eq!(
        (r.repeats, r.skips, r.skips_paired, r.skips_unpaired),
        (2, 0, 0, 0),
        "{r:?}"
    );
    assert_eq!(r.events_total, 1);
    assert_eq!(
        r.events[0],
        Event {
            hold_at: 500,
            lead_at: None,
            held_slots: 2,
            catch_up_at: vec![(502, 1, 2)],
            matched: true,
        }
    );
    assert_eq!((r.step_errors, r.step_errors_in_events), (1, 1), "{r:?}");
    assert!(r.lag_band_between_events_ms < 1.0, "{r:?}");

    let r = run("over");
    assert_eq!(
        (r.repeats, r.skips, r.skips_paired, r.skips_unpaired),
        (1, 1, 0, 1),
        "{r:?}"
    );
    assert_eq!(r.events_total, 1);
    assert!(!r.events[0].matched, "{r:?}");
    assert!(r.events[0].catch_up_at.is_empty(), "{r:?}");

    let r = run("drop");
    assert_eq!(
        (r.repeats, r.skips, r.skips_paired, r.skips_unpaired),
        (0, 1, 0, 1),
        "{r:?}"
    );
    assert_eq!(r.events_total, 0);
    assert!(
        (r.lag_band_between_events_ms - 16.683).abs() < 0.05,
        "{r:?}"
    );

    let r = run("late-catch-up");
    assert_eq!(
        (r.repeats, r.skips, r.skips_paired, r.skips_unpaired),
        (1, 1, 0, 1),
        "{r:?}"
    );
    assert_eq!(r.events_total, 1);
    assert!(!r.events[0].matched, "{r:?}");
    assert_eq!(r.events[0].hold_at, 500);
    // The catch-up at 506 is 6 frames after the hold, outside the window.
    const { assert!(506 - 500 > D039_CATCH_UP_WINDOW) };
    // The unmatched hold's frames stay in the between-events band (the ratchet shows).
    assert!(
        (r.lag_band_between_events_ms - 16.683).abs() < 0.05,
        "{r:?}"
    );
}

/// D-042 (Caleb, main db5ddd3): the pairing reads the net lag return across the event window.
/// Trace row 2's 475/476/477 shape — a late-stamped neighbour before the hold splits the
/// return — pairs as one event, with the lead frame in it; a split on the trailing side pairs
/// at the frame the lag is back on; a lone skip, a skip whose window never returns to the
/// pre-event level (8 ms of 16.7 back; 12 ms back, which the first cut's per-step rounding
/// paired) and a drop directly before a hold stay unpaired.
#[test]
fn d042_pairs_on_the_net_lag_return_across_the_event_window() {
    use crate::analyze::{D042_LEAD_FRAMES, D042_RETURN_TOLERANCE_PERIODS};
    let tcs = |f: &[Observed]| f.iter().map(|f| f.tc_100ns).collect::<Vec<_>>();
    let s = spec(Mode::A, 60000, 1001);
    let run = |m: &str| {
        let f = model(60000, 1001, (60000, 1001), (1, 2), Some(m));
        analyze(&s, &f, &tcs(&f))
    };
    const { assert!(D042_LEAD_FRAMES == 1) };
    assert!((D042_RETURN_TOLERANCE_PERIODS - 0.25).abs() < 1e-12);

    // 475/476/477: −9.4 (Δn 1), +P (hold), −P + 9.4 (Δn 2). Per step the catch-up came back 0
    // slots; the strict window (from the hold) is +9.4 ms off; with the lead frame it is 0.
    let r = run("split-lead");
    assert_eq!(
        (r.repeats, r.skips, r.skips_paired, r.skips_unpaired),
        (1, 1, 1, 0),
        "{r:?}"
    );
    assert_eq!(r.events_total, 1);
    assert_eq!(
        r.events[0],
        Event {
            hold_at: 500,
            lead_at: Some(499),
            held_slots: 1,
            catch_up_at: vec![(501, 2, 1)],
            matched: true,
        }
    );
    // The lead frame and the held slot are the event's frames: out of the between-events band.
    assert!((r.lag_band_ms - 16.683).abs() < 0.05, "{}", r.lag_band_ms);
    assert!(r.lag_band_between_events_ms < 1.0, "{r:?}");
    // The late stamp (499) and the catch-up (501) are both step errors, both the event's own:
    // the §5.5 step rule is not relaxed.
    assert_eq!((r.step_errors, r.step_errors_in_events), (2, 2), "{r:?}");

    // Trailing split: hold, dn 2 to a late-stamped paint (−P − 9.4), then on time (+9.4).
    let r = run("split-trail");
    assert_eq!(
        (r.repeats, r.skips, r.skips_paired, r.skips_unpaired),
        (1, 1, 1, 0),
        "{r:?}"
    );
    assert_eq!(
        r.events[0],
        Event {
            hold_at: 500,
            lead_at: None,
            held_slots: 1,
            catch_up_at: vec![(501, 2, 2), (502, 1, 1)],
            matched: true,
        }
    );
    assert!(r.lag_band_between_events_ms < 1.0, "{r:?}");
    assert_eq!((r.step_errors, r.step_errors_in_events), (2, 2), "{r:?}");

    // A lone skip (no hold in its window) stays unpaired.
    let r = run("drop");
    assert_eq!(
        (r.skips, r.skips_unpaired, r.events_total),
        (1, 1, 0),
        "{r:?}"
    );

    // A skip whose window never brings the lag back to its pre-event level stays unpaired and
    // the hold unmatched: half way back, and 12 ms back (round(12 / 16.7) = 1 slot per step,
    // which the first D-039 cut paired; the 4.68 ms residual is over the P/4 tolerance).
    for m in ["half-return", "short-return"] {
        let r = run(m);
        assert_eq!(
            (r.repeats, r.skips, r.skips_paired, r.skips_unpaired),
            (1, 1, 0, 1),
            "{m}: {r:?}"
        );
        assert_eq!(r.events_total, 1, "{m}");
        assert!(!r.events[0].matched, "{m}: {r:?}");
        assert!(r.events[0].catch_up_at.is_empty(), "{m}: {r:?}");
        // The offset persists (and the hold is in): the band shows it under both rules.
        assert!(
            (r.lag_band_between_events_ms - 16.683).abs() < 0.05,
            "{m}: {r:?}"
        );
        let left = if m == "half-return" { 8.683 } else { 4.683 };
        assert!((r.lag_band_p01_p99_ms - left).abs() < 0.05, "{m}: {r:?}");
    }

    // A drop directly before a hold: the lag is back at its level after the hold, but the frame
    // before the hold is a skip, not a late-stamped Δn 1 neighbour, so it is no lead; the skip
    // is unpaired and the hold has no catch-up.
    let r = run("drop-then-hold");
    assert_eq!(
        (r.repeats, r.skips, r.skips_paired, r.skips_unpaired),
        (1, 1, 0, 1),
        "{r:?}"
    );
    assert_eq!(r.events_total, 1);
    assert!(!r.events[0].matched, "{r:?}");
    assert_eq!(r.events[0].lead_at, None, "{r:?}");
    assert!(
        (r.lag_band_between_events_ms - 16.683).abs() < 0.05,
        "{r:?}"
    );
}

/// D-039/D-040 at the bar: on the macOS arm64 judge the D-038 first-air row passes with
/// paired catch-ups and the band between events; an unpaired skip of any kind still fails
/// `skips`, and a hold that never catches up, a dropped frame or a late paint stamp (no event)
/// still fails `lagBand`. Every other row is judged exactly as before.
#[test]
fn d039_d040_apply_to_the_d038_row_only() {
    let tcs = |f: &[Observed]| f.iter().map(|f| f.tc_100ns).collect::<Vec<_>>();
    let first_air = Spec {
        first_air: true,
        ..spec(Mode::A, 60000, 1001)
    };
    let run = |m: &str| {
        let f = model(60000, 1001, (60000, 1001), (1, 2), Some(m));
        analyze(&first_air, &f, &tcs(&f))
    };
    let on_macos_arm64 = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let has = |r: &crate::analyze::Report, what: &str| r.failures.contains(&what.to_owned());

    let r = run("hold2");
    assert_eq!(on_macos_arm64, r.pass && r.partial, "{r:?}");
    assert_eq!(on_macos_arm64, !has(&r, "skips"), "{r:?}");
    assert_eq!(on_macos_arm64, !has(&r, "lagBand"), "{r:?}");

    // A UI-stall event: repeats within the cap, no skip, band between events clean; the exit
    // is a step error on the event's own frame. D-044: on the D-038 bar that step error is the
    // event and is not counted again, so the row passes (partial); the §5.5 step rule itself
    // is unchanged (`step_errors` still 1), and off the bar it still fails `stepErrors`.
    let r = run("stall-exit");
    assert_eq!(on_macos_arm64, !has(&r, "repeats"), "{r:?}");
    assert!(!has(&r, "skips"), "{r:?}");
    assert_eq!(on_macos_arm64, !has(&r, "lagBand"), "{r:?}");
    assert_eq!((r.step_errors, r.step_errors_in_events), (1, 1), "{r:?}");
    if on_macos_arm64 {
        assert_eq!(r.step_rule, StepRule::OutsideEvents, "{r:?}");
        assert_eq!(r.step_errors_judged, 0, "{r:?}");
        assert!(!has(&r, "stepErrors"), "{r:?}");
        assert!(r.pass && r.partial, "{r:?}");
    } else {
        assert_eq!(r.step_rule, StepRule::Written, "{r:?}");
        assert_eq!(r.step_errors_judged, 1, "{r:?}");
        assert!(has(&r, "stepErrors"), "{r:?}");
        assert!(!r.pass, "{r:?}");
    }
    // D-044's limit: a step error outside every event still fails the row on either bar, with
    // the event's own one left out of the judged count on the D-038 bar only.
    let r = run("stall-exit+late-stamp");
    assert_eq!((r.step_errors, r.step_errors_in_events), (3, 1), "{r:?}");
    assert_eq!(
        r.step_errors_judged,
        if on_macos_arm64 { 2 } else { 3 },
        "{r:?}"
    );
    assert!(has(&r, "stepErrors"), "{r:?}");
    assert!(!r.pass, "{r:?}");

    // Unpaired skips fail `skips` under every bar.
    for m in [
        "over",
        "drop",
        "late-catch-up",
        "half-return",
        "short-return",
        "drop-then-hold",
    ] {
        let r = run(m);
        assert!(has(&r, "skips"), "{m}: {r:?}");
        assert!(!r.pass, "{m}: {r:?}");
    }
    // A persisting offset (unmatched hold, drop) fails the band under both rules.
    for m in [
        "drop",
        "late-catch-up",
        "half-return",
        "short-return",
        "drop-then-hold",
    ] {
        let r = run(m);
        assert!(has(&r, "lagBand"), "{m}: {r:?}");
        assert!(r.lag_band_judged_ms > r.lag_band_limit_ms, "{m}: {r:?}");
    }
    // D-042: the split returns are one event each: `repeats`, `skips` and `lagBand` clear on
    // the D-038 row (elsewhere the paired catch-up skip still counts: the pairing rule is the
    // D-038 row's); the late stamps are still step errors (the step rule is not relaxed), and
    // under D-044 both are the event's own, so the D-038 row passes (partial) on them and
    // every other judge still fails `stepErrors`.
    for m in ["split-lead", "split-trail"] {
        let r = run(m);
        assert_eq!(on_macos_arm64, !has(&r, "repeats"), "{m}: {r:?}");
        assert_eq!(on_macos_arm64, !has(&r, "skips"), "{m}: {r:?}");
        assert_eq!(r.skips_unpaired, 0, "{m}: {r:?}");
        assert_eq!(on_macos_arm64, !has(&r, "lagBand"), "{m}: {r:?}");
        assert_eq!(
            (r.step_errors, r.step_errors_in_events),
            (2, 2),
            "{m}: {r:?}"
        );
        assert_eq!(on_macos_arm64, !has(&r, "stepErrors"), "{m}: {r:?}");
        assert_eq!(on_macos_arm64, r.pass && r.partial, "{m}: {r:?}");
    }
    // A late paint stamp is not an event: it stays in the judged band on either rule, and its
    // step errors count on either rule (D-044 leaves out an event's own frames only).
    let r = run("late-stamp");
    assert_eq!((r.repeats, r.skips, r.events_total), (0, 0, 0), "{r:?}");
    assert!((r.lag_band_between_events_ms - 6.0).abs() < 0.6, "{r:?}");
    assert!(
        (r.lag_band_between_events_ms - r.lag_band_ms).abs() < 1e-9,
        "{r:?}"
    );
    assert!(has(&r, "lagBand"), "{r:?}");
    assert_eq!(r.step_errors_judged, r.step_errors, "{r:?}");
    assert!(r.step_errors > 0 && has(&r, "stepErrors"), "{r:?}");

    // Other rows: the whole-row band and literal skips, first_air or not.
    for s in [spec(Mode::A, 50, 1), spec(Mode::A, 60, 1)] {
        let f = model(
            s.num,
            s.den,
            (i128::from(s.num), i128::from(s.den)),
            (1, 2),
            Some("repeat"),
        );
        let r = analyze(
            &Spec {
                first_air: true,
                ..s
            },
            &f,
            &tcs(&f),
        );
        assert_eq!(r.lag_band_rule, LagBandRule::WholeRow, "{s:?}");
        assert_eq!(r.step_rule, StepRule::Written, "{s:?}");
        assert_eq!((r.skips_paired, r.skips_unpaired), (1, 0), "{s:?} {r:?}");
        for what in ["repeats", "skips", "lagBand"] {
            assert!(has(&r, what), "{s:?} {what}: {r:?}");
        }
        // D-044 is the D-038 row's: elsewhere a stall exit's step error counts as written.
        let f = model(
            s.num,
            s.den,
            (i128::from(s.num), i128::from(s.den)),
            (1, 2),
            Some("stall-exit"),
        );
        let r = analyze(
            &Spec {
                first_air: true,
                ..s
            },
            &f,
            &tcs(&f),
        );
        assert_eq!(
            (r.step_errors, r.step_errors_in_events),
            (1, 1),
            "{s:?} {r:?}"
        );
        assert_eq!(r.step_errors_judged, 1, "{s:?} {r:?}");
        assert!(has(&r, "stepErrors"), "{s:?} {r:?}");
    }
    // Mode B at 59.94 keeps its conversion-skip rule on `skips`; pairing is only reported.
    let f = model(60000, 1001, (60, 1), (1, 2), Some("repeat"));
    let r = analyze(
        &Spec {
            first_air: true,
            ..spec(Mode::B, 60000, 1001)
        },
        &f,
        &tcs(&f),
    );
    assert_eq!(r.lag_band_rule, LagBandRule::WholeRow, "{r:?}");
    assert_eq!(r.step_rule, StepRule::Written, "{r:?}");
    assert_eq!((r.skips, r.skips_paired), (11, 1), "{r:?}");
    assert!(has(&r, "repeats") && has(&r, "lagBand"), "{r:?}");
}

/// The per-frame sidecar: one CSV line per judged frame, the lag the band is made of, empty
/// columns for an unreadable frame. Writes to its own path through `write_frames_sidecar_to`;
/// the env-var resolution is checked only for "unset → nothing written" (no test sets
/// `ENV_FRAMES_OUT`: it is process-wide and setting it here raced with sibling tests).
#[test]
fn frames_sidecar_writes_one_line_per_judged_frame() {
    use crate::analyze::{write_frames_sidecar, write_frames_sidecar_to};
    let mut f = model(60000, 1001, (60000, 1001), (1, 2), Some("repeat"));
    f[130].a = None;
    let judged = &f[120..];
    assert_eq!(
        write_frames_sidecar(judged, None).unwrap(),
        None,
        "unset: nothing written"
    );
    let dir = std::env::temp_dir().join(format!("noplayout-oracle-sidecar-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("frames.csv");
    // Arrival times for the first three judged frames only: the column is per frame, empty
    // past the slice given (and on the whole dump path, which passes `None`).
    let arrivals: Vec<u64> = (0..3).map(|i| 5_000_000_000 + i * 16_683_000).collect();
    write_frames_sidecar_to(judged, Some(&arrivals), path.to_str().unwrap()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "frame,tcUs,n,sUs,lagUs,arrivalUs");
    assert_eq!(lines.len(), judged.len() + 1);
    let cols: Vec<&str> = lines[1].split(',').collect();
    assert_eq!(cols[0], "0");
    assert_eq!(cols[1], (judged[0].tc_100ns / 10).to_string());
    let (n, s) = judged[0].a.unwrap();
    assert_eq!(cols[2], n.to_string());
    assert_eq!(cols[3], s.to_string());
    assert_eq!(
        cols[4],
        ((judged[0].tc_100ns / 10) as f64 - s as f64).to_string()
    );
    assert_eq!(cols[5], "5000000", "arrival in µs");
    assert!(lines[2].ends_with(",5016683"), "{}", lines[2]);
    assert!(
        lines[4].ends_with(','),
        "no arrival past the slice: {}",
        lines[4]
    );
    assert!(lines[11].ends_with(",,,,"), "{}", lines[11]);
    // The held frame (500) reads one period of lag above its neighbours.
    let lag = |i: usize| {
        lines[i + 1]
            .split(',')
            .nth(4)
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert!(
        (lag(500) - lag(499) - 16683.0).abs() < 50.0,
        "{} {}",
        lag(499),
        lag(500)
    );
    assert!(
        (lag(501) - lag(499)).abs() < 50.0,
        "{} {}",
        lag(499),
        lag(501)
    );
}

#[test]
fn receiver_side_defects_are_caught() {
    let base = model(50, 1, (50, 1), (0, 1), None);
    let s = Spec {
        warmup: 0,
        first_air: false,
        ..spec(Mode::A, 50, 1)
    };
    let run = |f: &[Observed]| analyze(&s, f, &f.iter().map(|f| f.tc_100ns).collect::<Vec<_>>());
    assert!(run(&base[..300]).pass);

    let mut f = base[..300].to_vec();
    f[100].b = f[101].a; // tear
    f[150].key = Some((f[149].a.map(|a| a.0), 0)); // KEY from the previous paint
    f[200].tc_100ns += 1_000; // a wrong timecode
    f[250].a = None; // unreadable
    let r = run(&f);
    assert_eq!(
        (r.tears, r.key_mismatch, r.timecode_errors, r.unreadable),
        (1, 1, 2, 1),
        "{r:?}"
    );
}

#[test]
fn probe_patch_round_trip() {
    let (w, h) = (640, 360);
    let hash = decode::fnv1a(br#"{"label":"probe"}"#);
    for (counter, step) in [(0u16, None), (257, Some(0u8)), (65535, Some(3))] {
        let n = u32::from(counter) | (hash & 0xff) << 16;
        let s = u64::from(hash >> 8) | u64::from(step.map_or(0, |s| s + 1)) << 24;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        layout::paint(&mut buf, w, h, n, s, n);
        let (fill, _) = planes(&buf);
        let p = Plane {
            width: w,
            height: h,
            bpp: 4,
            data: &fill,
            crops: &[],
        };
        assert_eq!(
            decode::read_probe(&p),
            Some(decode::Probe {
                counter,
                hash,
                step
            })
        );
    }
    // The fixture's JS FNV-1a of "{}" (computed with node from the same code).
    assert_eq!(decode::fnv1a(b"{}"), 0x5465_b825);
}
