use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ClockDirection {
    Down,
    Up,
}

/// Exact microseconds internally, even between stop/start operations. File/wire anchors
/// truncate toward zero to whole milliseconds; display rounding never mutates state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clock {
    pub direction: ClockDirection,
    pub running: bool,
    pub anchor_server_us: i64,
    pub anchor_utc_ms: Option<i64>,
    value_us: i128,
}
const MAX_US: i128 = i64::MAX as i128 * 1000;
const MIN_US: i128 = i64::MIN as i128 * 1000;
impl Clock {
    pub fn from_persisted(
        direction: ClockDirection,
        running: bool,
        value_ms: i64,
        anchor_utc_ms: Option<i64>,
        wall_utc_ms: i64,
        server_us: i64,
    ) -> Self {
        let elapsed = if running {
            (i128::from(wall_utc_ms) - i128::from(anchor_utc_ms.unwrap_or(wall_utc_ms))).max(0)
                * 1000
        } else {
            0
        };
        let value_us = i128::from(value_ms) * 1000;
        let value_us = match direction {
            ClockDirection::Down => (value_us - elapsed).max(0),
            ClockDirection::Up => (value_us + elapsed).clamp(MIN_US, MAX_US),
        };
        let running = running && !(direction == ClockDirection::Down && value_us == 0);
        Self {
            direction,
            running,
            value_us,
            anchor_server_us: server_us,
            anchor_utc_ms: running.then_some(wall_utc_ms),
        }
    }
    pub fn value_us(&self, server_us: i64) -> i128 {
        let elapsed = if self.running {
            (i128::from(server_us) - i128::from(self.anchor_server_us)).max(0)
        } else {
            0
        };
        match self.direction {
            ClockDirection::Down => (self.value_us - elapsed).max(0),
            ClockDirection::Up => (self.value_us + elapsed).clamp(MIN_US, MAX_US),
        }
    }
    pub fn value_ms(&self, server_us: i64) -> i64 {
        (self.value_us(server_us) / 1000) as i64
    }
    pub fn anchor_value_ms(&self) -> i64 {
        (self.value_us / 1000) as i64
    }
    pub fn start(&mut self, server_us: i64, wall_ms: i64) -> bool {
        if self.running || (self.direction == ClockDirection::Down && self.value_us == 0) {
            return false;
        }
        self.running = true;
        self.anchor_server_us = server_us;
        self.anchor_utc_ms = Some(wall_ms);
        true
    }
    pub fn stop(&mut self, server_us: i64) -> bool {
        if !self.running {
            return false;
        }
        self.value_us = self.value_us(server_us);
        self.running = false;
        self.anchor_server_us = server_us;
        self.anchor_utc_ms = None;
        true
    }
    pub fn set(&mut self, value_ms: i64, server_us: i64, wall_ms: i64) {
        self.value_us = i128::from(value_ms) * 1000;
        self.anchor_server_us = server_us;
        if self.direction == ClockDirection::Down && value_ms == 0 {
            self.running = false;
        }
        self.anchor_utc_ms = self.running.then_some(wall_ms);
    }
    pub fn next_zero_server_us(&self) -> Option<i64> {
        if !self.running || self.direction != ClockDirection::Down {
            return None;
        }
        i64::try_from(i128::from(self.anchor_server_us) + self.value_us).ok()
    }
    pub fn reach_zero(&mut self, at_server_us: i64) -> bool {
        if !self
            .next_zero_server_us()
            .is_some_and(|at| at <= at_server_us)
        {
            return false;
        }
        let exact = self.next_zero_server_us().unwrap();
        self.value_us = 0;
        self.running = false;
        self.anchor_server_us = exact;
        self.anchor_utc_ms = None;
        true
    }
}

/// Earliest representable server instant strictly after `now_server_us` when a clock's
/// linked display changes. No sampling loop: align to the anchor and rounding boundary.
/// `None` means stopped, expired, saturated, non-clock format, or beyond server i64 time.
pub fn next_change_server_us(
    clock: &Clock,
    direction: ClockDirection,
    format: crate::format::LinkFormat,
    now_server_us: i64,
) -> Option<i64> {
    use crate::format::LinkFormat;
    if !clock.running {
        return None;
    }
    let now = now_server_us.max(clock.anchor_server_us);
    let value = clock.value_us(now);
    if direction == ClockDirection::Down && value == 0 {
        return None;
    }
    if direction == ClockDirection::Up && value == MAX_US {
        return None;
    }
    let unit = match format {
        LinkFormat::Mss | LinkFormat::Seconds => 1_000_000,
        LinkFormat::SecondsTenths | LinkFormat::Tenths => 100_000,
        LinkFormat::MssTenths => match direction {
            ClockDirection::Down if value <= 59_900_000 => 100_000,
            ClockDirection::Up if value < 60_000_000 => 100_000,
            _ => 1_000_000,
        },
        _ => return None,
    };
    let delta = match direction {
        ClockDirection::Down => {
            let next_value = (value - 1).div_euclid(unit) * unit;
            let mut delta = value - next_value;
            if format == LinkFormat::MssTenths && value > 59_900_000 {
                delta = delta.min(value - 59_900_000);
            }
            delta
        }
        ClockDirection::Up => {
            let next_value = (value.div_euclid(unit) + 1) * unit;
            if next_value > MAX_US {
                return None;
            }
            next_value - value
        }
    };
    i64::try_from(i128::from(now) + delta).ok()
}

#[cfg(test)]
mod boundary_tests {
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
}

pub fn rounded_units(value_us: i128, direction: ClockDirection, unit_us: i128) -> i128 {
    match direction {
        ClockDirection::Down => -(-value_us).div_euclid(unit_us),
        ClockDirection::Up => value_us.div_euclid(unit_us),
    }
}
pub fn display(value_us: i128, direction: ClockDirection, tenths_under_minute: bool) -> String {
    let tenths = tenths_under_minute
        && match direction {
            ClockDirection::Down => value_us <= 59_900_000,
            ClockDirection::Up => value_us < 60_000_000,
        };
    if tenths {
        decimal_tenths(rounded_units(value_us, direction, 100_000))
    } else {
        let seconds = rounded_units(value_us, direction, 1_000_000);
        let sign = if seconds < 0 { "-" } else { "" };
        let seconds = seconds.abs();
        format!("{sign}{}:{:02}", seconds / 60, seconds % 60)
    }
}
pub fn decimal_tenths(tenths: i128) -> String {
    let sign = if tenths < 0 { "-" } else { "" };
    let n = tenths.abs();
    format!("{sign}{}.{:01}", n / 10, n % 10)
}
