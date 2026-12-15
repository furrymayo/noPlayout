use noplayout_oracle::m5::{self, Patch, Pixels};
fn patch() -> Patch {
    Patch {
        fixture: 6,
        segment: 13,
        revision: 3,
        action: 102,
        time_us: 250_000,
    }
}
fn frame(patch: Patch) -> Vec<u8> {
    let mut out = vec![40; 640 * 64 * 4];
    m5::paint_patch(&mut out, 640, 64, patch).unwrap();
    out
}
fn pixels(bgra: &[u8]) -> Pixels<'_> {
    Pixels {
        bgra,
        width: 640,
        height: 64,
    }
}
#[test]
fn editor_action_is_independent_and_patch_region_is_excluded_from_pixel_comparison() {
    let editor = frame(Patch {
        action: 11,
        ..patch()
    });
    let program = frame(patch());
    let result = m5::judge(
        pixels(&editor),
        pixels(&program),
        Some(pixels(&program)),
        patch(),
        11,
        250_000,
        60_000,
        1001,
    )
    .unwrap();
    assert!(result.lossless_passed());
    assert_eq!(result.ndi_verdict, "PASS");
    assert_eq!(result.absolute.max_error, 0);
}
#[test]
fn editor_matching_program_action_but_not_its_receipt_fails() {
    let bytes = frame(patch());
    assert!(
        !m5::judge(
            pixels(&bytes),
            pixels(&bytes),
            None,
            patch(),
            11,
            250_000,
            60_000,
            1001
        )
        .unwrap()
        .identity_matches
    );
}
#[test]
fn editor_wrong_fixture_segment_revision_time_or_action_fails() {
    let editor = Patch {
        action: 11,
        ..patch()
    };
    let program = frame(patch());
    for bad in [
        Patch {
            fixture: 7,
            ..editor
        },
        Patch {
            segment: 14,
            ..editor
        },
        Patch {
            revision: 4,
            ..editor
        },
        Patch {
            time_us: 250_001,
            ..editor
        },
        Patch {
            action: 12,
            ..editor
        },
    ] {
        let bytes = frame(bad);
        assert!(
            !m5::judge(
                pixels(&bytes),
                pixels(&program),
                None,
                patch(),
                11,
                250_000,
                60_000,
                1001
            )
            .unwrap()
            .identity_matches,
            "{bad:?}"
        );
    }
}
#[test]
fn program_and_reference_action_mismatches_still_fail() {
    let editor = frame(Patch {
        action: 11,
        ..patch()
    });
    let bad = frame(Patch {
        action: 103,
        ..patch()
    });
    let good = frame(patch());
    assert!(
        !m5::judge(
            pixels(&editor),
            pixels(&bad),
            None,
            patch(),
            11,
            250_000,
            60_000,
            1001
        )
        .unwrap()
        .identity_matches
    );
    assert!(
        m5::judge(
            pixels(&editor),
            pixels(&good),
            Some(pixels(&bad)),
            patch(),
            11,
            250_000,
            60_000,
            1001
        )
        .is_err()
    );
}
