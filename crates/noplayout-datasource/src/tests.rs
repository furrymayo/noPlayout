use crate::*;
use serde_json::json;
use std::collections::HashSet;
use uuid::Uuid;
fn id(n: u128) -> Uuid {
    Uuid::from_u128(0x01900000000070008000000000000000 + n)
}
fn draft(v: serde_json::Value) -> VariableDraft {
    serde_json::from_value(v).unwrap()
}
fn number() -> VariableDraft {
    draft(json!({"name":"Home score","type":"number","start":0,"min":0,"max":999}))
}
fn clock(name: &str, ms: i64, follows: Option<Uuid>) -> VariableDraft {
    draft(
        json!({"name":name,"type":"clock","direction":"down","resetValuesMs":[ms,20000],"follows":follows}),
    )
}
#[test]
fn all_ops_and_atomic_limits() {
    let mut s = VariableStore::default();
    s.create(number(), id(1), 0, 0).unwrap();
    assert_eq!(s.add("home-score", 1001).unwrap().value, 999);
    assert!(s.add("home-score", 1).unwrap().clamped);
    let before = s.to_persisted();
    assert_eq!(
        s.set("home-score", json!(1000), 0, 0)
            .unwrap_err()
            .to_string(),
        "Highest is 999"
    );
    assert_eq!(before, s.to_persisted());
    assert_eq!(
        s.set("home-score", json!(-1), 0, 0)
            .unwrap_err()
            .to_string(),
        "Lowest is 0"
    );
    s.update(
        "home-score",
        serde_json::from_value(json!({"name":"HOME SCORE","max":50})).unwrap(),
        &|_| false,
        0,
        0,
    )
    .unwrap();
    assert_eq!(s.display(id(1), 0).unwrap(), "50");
    assert_eq!(s.get("home-score").unwrap().name, "HOME SCORE");
    assert_eq!(
        s.create(number(), id(2), 0, 0).unwrap_err().to_string(),
        "Show variables already has Home score."
    );
    assert!(
        s.update(
            "home-score",
            serde_json::from_value(json!({"min":1})).unwrap(),
            &|_| false,
            0,
            0
        )
        .is_err()
    );
    assert_eq!(
        s.update(
            "home-score",
            serde_json::from_value(json!({"type":"text","start":"hi"})).unwrap(),
            &|_| true,
            0,
            0
        )
        .unwrap_err()
        .to_string(),
        "Fields are linked to this variable, so its type can't change. Make a new variable instead."
    );
    s.update(
        "home-score",
        serde_json::from_value(json!({"type":"text","start":"hi"})).unwrap(),
        &|_| false,
        0,
        0,
    )
    .unwrap();
    assert_eq!(s.display(id(1), 0).unwrap(), "hi");
    assert_eq!(
        s.add("home-score", 1).unwrap_err().to_string(),
        "Add works on numbers only."
    );
    assert_eq!(
        s.start("home-score", 0, 0).unwrap_err().to_string(),
        "Start works on clocks only."
    );
    assert_eq!(
        s.stop("home-score", 0).unwrap_err().to_string(),
        "Stop works on clocks only."
    );
    assert_eq!(
        s.reset("home-score", 0, 0, 0).unwrap_err().to_string(),
        "Reset works on clocks only."
    );
    s.set("home-score", json!("other"), 0, 0).unwrap();
    s.reset_all(0, 0);
    assert_eq!(s.display(id(1), 0).unwrap(), "hi");
    s.delete("home-score").unwrap();
    assert_eq!(
        s.get("home-score").unwrap_err().to_string(),
        "No show variable “home-score” in the open show."
    );
}
#[test]
fn followers_exact_timestamps_and_independent_zero() {
    let mut s = VariableStore::default();
    s.create(clock("Game", 1_200_000, None), id(1), 0, 0)
        .unwrap();
    s.create(clock("Shot", 30_000, Some(id(1))), id(2), 0, 0)
        .unwrap();
    assert_eq!(
        s.start("game", 123, 100).unwrap().changed,
        vec![id(1), id(2)]
    );
    assert_eq!(
        s.clock(id(1)).unwrap().anchor_server_us,
        s.clock(id(2)).unwrap().anchor_server_us
    );
    assert!(s.start("game", 999, 100).unwrap().changed.is_empty());
    s.reset("shot", 1, 1_000_123, 1100).unwrap();
    assert!(s.clock(id(2)).unwrap().running);
    let zero = s.clock(id(2)).unwrap().next_zero_server_us().unwrap();
    assert_eq!(s.reach_zero(zero + 500), vec![id(2)]);
    assert!(!s.clock(id(2)).unwrap().running);
    assert!(s.clock(id(1)).unwrap().running);
    assert_eq!(s.clock(id(2)).unwrap().anchor_server_us, zero);
    s.reset("shot", 0, zero, 0).unwrap();
    s.start("game", zero, 0).unwrap();
    s.stop("game", zero + 777).unwrap();
    assert_eq!(
        s.clock(id(1)).unwrap().anchor_server_us,
        s.clock(id(2)).unwrap().anchor_server_us
    );
    assert!(s.stop("game", zero + 900).unwrap().changed.is_empty());
    s.delete("game").unwrap();
    assert!(matches!(
        s.get("shot").unwrap().data,
        VariableData::Clock { follows: None, .. }
    ));
}
#[test]
fn follower_structure_refusals() {
    let mut s = VariableStore::default();
    s.create(clock("Game", 1000, None), id(1), 0, 0).unwrap();
    s.create(clock("Shot", 1000, Some(id(1))), id(2), 0, 0)
        .unwrap();
    for (name, target) in [("game", id(2)), ("shot", id(2)), ("shot", id(9))] {
        let p = serde_json::from_value(json!({"follows":target})).unwrap();
        assert_eq!(
            s.update(name, p, &|_| false, 0, 0).unwrap_err().to_string(),
            "Pick a clock that runs on its own. A clock that others start and stop with can't follow one itself."
        );
    }
    assert!(
        s.create(clock("Third", 1000, Some(id(2))), id(3), 0, 0)
            .is_err()
    );
}
#[test]
fn clock_carry_on_and_microseconds() {
    let c = Clock::from_persisted(ClockDirection::Down, true, 10000, Some(1000), 4000, 100);
    assert_eq!(c.value_ms(100), 7000);
    assert_eq!(c.next_zero_server_us(), Some(7000100));
    assert!(
        !Clock::from_persisted(ClockDirection::Down, true, 1000, Some(1000), 4000, 100).running
    );
    let c = Clock::from_persisted(ClockDirection::Up, true, 10000, Some(1000), 4000, 100);
    assert_eq!(c.value_ms(100), 13000);
    let mut c = Clock::from_persisted(ClockDirection::Down, true, 10000, Some(1000), 500, 100);
    assert_eq!(c.value_ms(100), 10000);
    c.stop(101);
    c.start(200, 1000);
    c.stop(201);
    assert_eq!(c.value_us(201), 9_999_998);
    c.start(300, 0);
    c.set(0, 301, 0);
    assert!(!c.running);
    assert!(!c.start(302, 0));
}
#[test]
fn display_examples_and_inverse_failures() {
    use clock::display;
    for (ms, want) in [
        (59950, "1:00"),
        (463200, "7:44"),
        (42310, "42.4"),
        (1, "0.1"),
        (0, "0.0"),
    ] {
        assert_eq!(
            display(i128::from(ms) * 1000, ClockDirection::Down, true),
            want
        );
    }
    assert_eq!(display(0, ClockDirection::Down, false), "0:00");
    assert_eq!(display(7_500_000_000, ClockDirection::Up, false), "125:00");
    for (input, ms) in [
        (json!("7:43"), 463000),
        (json!(" 42.3 "), 42300),
        (json!({"ms":463000}), 463000),
        (json!(42.3), 42300),
        (json!(0.001), 1),
    ] {
        assert_eq!(format::parse_clock(&input).unwrap(), ms);
    }
    for input in [
        json!("7:60"),
        json!("1:3"),
        json!("42.31"),
        json!(true),
        json!({"ms":1,"bad":2}),
    ] {
        assert_eq!(
            format::parse_clock(&input).unwrap_err().to_string(),
            "Type a time like 7:43 or 42.3."
        );
    }
    for (n, want) in [
        (1, "1st"),
        (2, "2nd"),
        (3, "3rd"),
        (4, "4th"),
        (11, "11th"),
        (12, "12th"),
        (13, "13th"),
        (21, "21st"),
        (22, "22nd"),
        (101, "101st"),
        (111, "111th"),
        (-3, "-3rd"),
    ] {
        assert_eq!(format::ordinal(n), want);
    }
}
fn next(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    *seed
}
#[test]
fn seeded_properties_rounding_formats_idempotence_carry_on_and_slugs() {
    use format::*;
    let mut seed = 0x5173;
    let mut used = HashSet::new();
    let field = Field {
        kind: FieldKind::Text,
        choices: vec![],
        min: None,
        max: None,
    };
    let mut s = VariableStore::default();
    s.create(clock("Game", 120000, None), id(1), 0, 0).unwrap();
    s.create(clock("Shot", 30000, Some(id(1))), id(2), 0, 0)
        .unwrap();
    for i in 0..5000 {
        let n = next(&mut seed);
        let us = i128::from(n % 10_000_000_000);
        for d in [ClockDirection::Down, ClockDirection::Up] {
            let text = clock::display(us, d, true);
            let shown = i128::from(parse_clock(&json!(text)).unwrap()) * 1000;
            let unit = if (d == ClockDirection::Down && us <= 59_900_000)
                || (d == ClockDirection::Up && us < 60_000_000)
            {
                100_000
            } else {
                1_000_000
            };
            assert!((shown - us).abs() < unit);
            assert!(if d == ClockDirection::Down {
                shown >= us
            } else {
                shown <= us
            });
            let ms = ((n % 1_000_000) * 100) as i64;
            let mut v = s.get("game").unwrap().clone();
            if let VariableData::Clock {
                direction,
                value_ms,
                ..
            } = &mut v.data
            {
                *direction = d;
                *value_ms = ms;
            }
            for fmt in [
                LinkFormat::MssTenths,
                LinkFormat::Mss,
                LinkFormat::Seconds,
                LinkFormat::SecondsTenths,
                LinkFormat::Tenths,
            ] {
                let field = if fmt == LinkFormat::Tenths {
                    Field {
                        kind: FieldKind::Number,
                        ..field.clone()
                    }
                } else {
                    field.clone()
                };
                let FormattedValue::Value(first) =
                    format_value(&v, Some(i128::from(ms) * 1000), fmt, &field).unwrap()
                else {
                    panic!()
                };
                let VariableValue::Clock(parsed) = parse_for_variable(&first, fmt, &v).unwrap()
                else {
                    panic!()
                };
                assert_eq!(
                    format_value(&v, Some(i128::from(parsed) * 1000), fmt, &field).unwrap(),
                    FormattedValue::Value(first)
                );
            }
            let c = Clock::from_persisted(
                d,
                true,
                (n % 100_000) as i64,
                Some(0),
                (n % 200_000) as i64,
                0,
            );
            if d == ClockDirection::Down {
                assert!(c.value_ms(0) >= 0);
            }
        }
        let time = i * 1_000_123;
        match n % 4 {
            0 => {
                s.start("game", time, time / 1000).unwrap();
                let before = s.to_persisted();
                s.start("game", time + 1, time / 1000).unwrap();
                assert_eq!(before, s.to_persisted());
            }
            1 => {
                s.stop("game", time).unwrap();
                let before = s.to_persisted();
                s.stop("game", time + 1).unwrap();
                assert_eq!(before, s.to_persisted());
            }
            2 => {
                s.reset("shot", 0, time, time / 1000).unwrap();
            }
            _ => {
                s.reach_zero(time);
            }
        }
        assert!(validate_variables(s.variables()).is_empty());
        let name = if i % 2 == 0 {
            format!("É {}! #LONG---value", n % 9)
        } else {
            "reset-all".into()
        };
        let remote = remote_name(&name, &used);
        assert!(valid_remote_name(&remote));
        assert!(used.insert(remote));
    }
}
#[test]
fn strict_file_and_draft_shapes_nullable_patch() {
    let mut s = VariableStore::default();
    s.create(number(), id(1), 0, 0).unwrap();
    let v = serde_json::to_value(&s.variables()[0]).unwrap();
    assert_eq!(
        serde_json::from_value::<Variable>(v.clone()).unwrap(),
        s.variables()[0]
    );
    let mut bad = v;
    bad["order"] = json!(1);
    assert!(serde_json::from_value::<Variable>(bad).is_err());
    assert!(
        serde_json::from_value::<VariableDraft>(
            json!({"name":"A","type":"number","start":0,"unknown":1})
        )
        .is_err()
    );
    let p: VariablePatch =
        serde_json::from_value(json!({"min":null,"subLabel":null,"follows":null})).unwrap();
    assert_eq!(p.min, Some(None));
    assert_eq!(p.sub_label, Some(None));
    assert_eq!(p.follows, Some(None));
}
