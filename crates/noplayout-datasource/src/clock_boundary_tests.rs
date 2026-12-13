use super::*;
use crate::format::LinkFormat;

fn formatted(clock: &Clock, format: LinkFormat, now: i64) -> String {
    let v = clock.value_us(now);
    match format {
        LinkFormat::MssTenths => display(v, clock.direction, true),
        LinkFormat::Mss => display(v, clock.direction, false),
        LinkFormat::Seconds => rounded_units(v, clock.direction, 1_000_000).to_string(),
        _ => decimal_tenths(rounded_units(v, clock.direction, 100_000)),
    }
}
#[test]
fn next_boundary_is_exact_in_both_regimes_seeded_property() {
    let mut seed = 174_u64;
    for direction in [ClockDirection::Down, ClockDirection::Up] {
        for format in [
            LinkFormat::MssTenths,
            LinkFormat::Mss,
            LinkFormat::Seconds,
            LinkFormat::SecondsTenths,
            LinkFormat::Tenths,
        ] {
            for i in 0..10_000 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let ms = match i % 5 {
                    0 => 59_900,
                    1 => 60_000,
                    _ => (seed % 1_300_000) as i64,
                };
                let mut clock = Clock::from_persisted(direction, false, ms, None, 0, -12_345);
                clock.start(-12_345, 0);
                let now = -12_345 + (seed % 1_100_000) as i64;
                let next = next_change_server_us(&clock, direction, format, now);
                if direction == ClockDirection::Down && clock.value_us(now) == 0 {
                    assert_eq!(next, None);
                    continue;
                }
                let next = next.expect("a running unsaturated clock still changes");
                assert!(next > now);
                let initial = formatted(&clock, format, now);
                for at in [now, now + (next - now) / 2, next - 1] {
                    assert_eq!(formatted(&clock, format, at), initial);
                }
                assert_ne!(
                    formatted(&clock, format, next),
                    initial,
                    "direction={direction:?} format={format:?} now={now} next={next}"
                );
            }
        }
    }
}
#[test]
fn regime_switch_zero_stopped_negative_up_and_saturation() {
    let mut c = Clock::from_persisted(ClockDirection::Down, false, 60_000, None, 0, 0);
    c.start(0, 0);
    assert_eq!(
        next_change_server_us(&c, c.direction, LinkFormat::MssTenths, 0),
        Some(100_000)
    );
    assert_eq!(
        next_change_server_us(&c, c.direction, LinkFormat::MssTenths, 60_000_000),
        None
    );
    c.stop(0);
    assert_eq!(
        next_change_server_us(&c, c.direction, LinkFormat::Mss, 0),
        None
    );
    let mut c = Clock::from_persisted(ClockDirection::Up, false, -1, None, 0, 0);
    c.start(0, 0);
    assert_eq!(
        next_change_server_us(&c, c.direction, LinkFormat::MssTenths, 0),
        Some(1_000)
    );
    c.set(i64::MAX, 0, 0);
    assert_eq!(
        next_change_server_us(&c, c.direction, LinkFormat::Mss, 0),
        None
    );
}
