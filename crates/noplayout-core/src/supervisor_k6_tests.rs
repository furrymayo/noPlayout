use super::*;

#[test]
fn t5_configure_deadline_exact_boundaries() {
    let sent = Instant::now();
    let at = |ms| sent + Duration::from_millis(ms);
    assert_eq!(
        output_pong_deadline(Some(sent), at(2499)),
        Duration::from_millis(2500)
    );
    assert_eq!(
        output_pong_deadline(Some(sent), at(2500)),
        Duration::from_millis(2500)
    );
    for ms in [2501, 2600] {
        assert!(
            Duration::from_millis(ms) > output_pong_deadline(Some(sent), at(ms)),
            "hung configure must fail at {ms} ms"
        );
    }
    assert!(!(Duration::from_millis(2499) > output_pong_deadline(Some(sent), at(2499))));
}

#[test]
fn t6_normal_deadline_and_absolute_configure_cap() {
    let sent = Instant::now();
    let at = |ms| sent + Duration::from_millis(ms);
    let normal = output_pong_deadline(None, sent);
    assert_eq!(normal, Duration::from_millis(500));
    assert!(Duration::from_millis(499) < normal);
    assert!(Duration::from_millis(501) > normal);
    // A recent Pong followed by silence, with a permanently missing configure ack.
    // Judge elapsed since send, NOT pong age: no rolling/unbounded grace.
    assert!(Duration::from_millis(600) < output_pong_deadline(Some(sent), at(2499)));
    assert!(Duration::from_millis(600) > output_pong_deadline(Some(sent), at(2501)));
    assert_eq!(
        output_pong_deadline(None, at(600)),
        normal,
        "ack clears the marker"
    );
}

#[test]
fn configure_deadline_tracks_output_rebuild_drain() {
    let source = include_str!("../../noplayout-output/src/ndi_sink.rs");
    let decl = source
        .lines()
        .find(|line| line.starts_with("pub const REBUILD_DRAIN:"))
        .unwrap();
    let ms: u64 = decl
        .split("Duration::from_millis(")
        .nth(1)
        .unwrap()
        .split(')')
        .next()
        .unwrap()
        .replace('_', "")
        .parse()
        .unwrap();
    assert_eq!(
        CONFIGURE_PONG_DEADLINE,
        Duration::from_millis(ms) + Duration::from_secs(1)
    );
}
