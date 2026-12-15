use noplayout_oracle::m5::{self, Patch, Pixels};

fn patch() -> Patch {
    Patch {
        fixture: 6,
        revision: 2,
        action: 3,
        segment: 1,
        time_us: 500_000,
    }
}
fn frame(patch: Patch, offset: u8) -> Vec<u8> {
    let mut pixels = vec![0; 640 * 64 * 4];
    for px in pixels.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[40 + offset, 80, 120, 255]);
    }
    m5::paint_patch(&mut pixels, 640, 64, patch).unwrap();
    pixels
}
fn pixels(bytes: &[u8]) -> Pixels<'_> {
    Pixels {
        bgra: bytes,
        width: 640,
        height: 64,
    }
}
#[test]
fn m5_patch_roundtrip_and_corruption_rejected() {
    let mut bytes = frame(patch(), 0);
    assert_eq!(m5::decode_patch(pixels(&bytes)).unwrap(), patch());
    for y in 0..8 {
        for x in 0..8 {
            let i = (y * 640 + x) * 4;
            bytes[i..i + 3].fill(0);
        }
    }
    assert!(m5::decode_patch(pixels(&bytes)).is_err());
}
#[test]
fn m5_literal_two_lsb_on_every_pixel_including_alpha() {
    let expected = frame(patch(), 0);
    let mut actual = frame(patch(), 2);
    assert!(
        m5::compare(pixels(&expected), pixels(&actual))
            .unwrap()
            .passed
    );
    actual[(640 * 63 + 639) * 4 + 3] = 252;
    let report = m5::compare(pixels(&expected), pixels(&actual)).unwrap();
    assert!(!report.passed);
    assert_eq!(report.max_error, 3);
    assert_eq!(report.failed_components, 1);
}
#[test]
fn m5_absolute_and_differential_remain_separate() {
    let editor = frame(patch(), 0);
    let received = frame(patch(), 5);
    let reference_sender = frame(patch(), 4);
    let report = m5::judge(
        pixels(&editor),
        pixels(&received),
        Some(pixels(&reference_sender)),
        patch(),
        patch().action,
        500_000,
        60_000,
        1001,
    )
    .unwrap();
    assert!(!report.absolute.passed);
    assert!(report.differential.unwrap().passed);
    assert!(report.identity_matches);
    assert!(report.time_matches);
}
#[test]
fn m5_wrong_revision_action_fixture_and_frozen_time_fail() {
    let editor = frame(patch(), 0);
    for bad in [
        Patch {
            revision: 1,
            ..patch()
        },
        Patch {
            action: 1,
            ..patch()
        },
        Patch {
            fixture: 1,
            ..patch()
        },
        Patch {
            time_us: 0,
            ..patch()
        },
    ] {
        let received = frame(bad, 0);
        let report = m5::judge(
            pixels(&editor),
            pixels(&received),
            None,
            patch(),
            patch().action,
            500_000,
            60_000,
            1001,
        )
        .unwrap();
        assert!(!report.identity_matches || !report.time_matches);
    }
}
#[test]
fn m5_named_target_bound_is_one_rational_frame_not_rounded_ms() {
    let p = patch();
    let reference = frame(p, 0);
    assert!(
        m5::judge(
            pixels(&reference),
            pixels(&reference),
            None,
            p,
            p.action,
            483_317,
            60_000,
            1001
        )
        .unwrap()
        .time_matches
    );
    assert!(
        !m5::judge(
            pixels(&reference),
            pixels(&reference),
            None,
            p,
            p.action,
            483_316,
            60_000,
            1001
        )
        .unwrap()
        .time_matches
    );
    assert!(
        m5::judge(
            pixels(&reference),
            pixels(&reference),
            None,
            p,
            p.action,
            500_000,
            0,
            1001
        )
        .is_err()
    );
}
#[test]
fn m5_empty_truncated_and_geometry_mismatch_are_errors_not_passes() {
    let good = frame(patch(), 0);
    assert!(m5::compare(pixels(&good), pixels(&[])).is_err());
    assert!(
        m5::compare(
            pixels(&good),
            Pixels {
                bgra: &good,
                width: 320,
                height: 128
            }
        )
        .is_err()
    );
}
#[test]
fn m5_missing_key_and_unpaired_timecode_fail() {
    let bytes = frame(patch(), 0);
    assert!(m5::normalize(pixels(&bytes), None, true, true, 123, None).is_err());
    assert!(
        m5::normalize(
            pixels(&bytes),
            Some(pixels(&bytes)),
            true,
            true,
            123,
            Some(124)
        )
        .is_err()
    );
}
#[test]
fn m5_straight_to_premul_and_shaped_key_use_same_declared_representation() {
    let fill = [100, 200, 255, 128];
    let out = m5::normalize(
        Pixels {
            bgra: &fill,
            width: 1,
            height: 1,
        },
        None,
        false,
        false,
        1,
        None,
    )
    .unwrap();
    assert_eq!(out, [50, 100, 128, 128]);
    let key = [128, 128, 128, 255];
    assert_eq!(
        m5::normalize(
            Pixels {
                bgra: &fill,
                width: 1,
                height: 1
            },
            Some(Pixels {
                bgra: &key,
                width: 1,
                height: 1
            }),
            true,
            true,
            1,
            Some(1)
        )
        .unwrap(),
        [100, 200, 255, 128]
    );
}
