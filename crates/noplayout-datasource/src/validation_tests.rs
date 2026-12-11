use crate::format::*;
use crate::*;
use serde_json::{Value, json};
use uuid::Uuid;
fn make(input: Value) -> Variable {
    let mut s = VariableStore::default();
    s.create(
        serde_json::from_value(input).unwrap(),
        Uuid::from_u128(0x01900000000070008000000000000001),
        0,
        0,
    )
    .unwrap();
    s.to_persisted().remove(0)
}
#[test]
fn every_limit_and_boundary() {
    for (seconds, ms) in [
        (json!(1.001), 1001),
        (json!(42.34567), 42345),
        (json!(-42.34567), -42345),
        (json!(1e-7), 0),
        (json!(1e6), 1_000_000_000),
    ] {
        assert_eq!(parse_clock(&seconds).unwrap(), ms);
    }
    assert!(parse_clock(&json!(1e30)).is_err());
    assert!(
        parse_clock(&json!("42.34")).is_err(),
        "strings still allow only one fractional digit"
    );
    let n = make(json!({"name":"N","type":"number","start":0}));
    let t = make(json!({"name":"T","type":"text","start":""}));
    let c = make(json!({"name":"C","type":"clock","direction":"down","resetValuesMs":[0]}));
    for (base, key, value, message) in [
        (
            &n,
            "name",
            json!(" "),
            "Use a name from 1 to 60 characters.",
        ),
        (
            &n,
            "name",
            json!("x".repeat(61)),
            "Use a name from 1 to 60 characters.",
        ),
        (
            &n,
            "subLabel",
            json!("x".repeat(61)),
            "Use at most 60 characters.",
        ),
        (
            &n,
            "remoteName",
            json!("reset-all"),
            "That remote name is reserved.",
        ),
        (
            &n,
            "remoteName",
            json!("A"),
            "Use 1 to 40 lowercase letters, digits or hyphens, starting with a letter or digit.",
        ),
        (
            &n,
            "steps",
            json!([0]),
            "Use at most 8 buttons, none of them 0.",
        ),
        (
            &n,
            "steps",
            json!([1, 1, 1, 1, 1, 1, 1, 1, 1]),
            "Use at most 8 buttons, none of them 0.",
        ),
        (
            &t,
            "start",
            json!("x".repeat(1025)),
            "That text is too long: 1024 bytes at most (fewer letters with accents or emoji).",
        ),
        (
            &t,
            "value",
            json!("é".repeat(513)),
            "That text is too long: 1024 bytes at most (fewer letters with accents or emoji).",
        ),
        (
            &t,
            "quickValues",
            json!(vec!["x"; 13]),
            "Use at most 12 quick values.",
        ),
        (
            &t,
            "quickValues",
            json!(["x".repeat(1025)]),
            "That text is too long: 1024 bytes at most (fewer letters with accents or emoji).",
        ),
        (
            &c,
            "resetValuesMs",
            json!([]),
            "Use 1 to 8 reset values, each from 0:00 to 99:59:59.",
        ),
        (
            &c,
            "resetValuesMs",
            json!([-1]),
            "Use 1 to 8 reset values, each from 0:00 to 99:59:59.",
        ),
        (
            &c,
            "resetValuesMs",
            json!([359999001]),
            "Use 1 to 8 reset values, each from 0:00 to 99:59:59.",
        ),
        (&c, "valueMs", json!(-1), "Lowest is 0"),
        (
            &c,
            "running",
            json!(true),
            "A running clock needs anchorUtcMs; a stopped clock has none.",
        ),
    ] {
        let mut wire = serde_json::to_value(base).unwrap();
        wire[key] = value;
        let v: Variable = serde_json::from_value(wire).unwrap();
        assert!(
            validate_variables(&[v])
                .iter()
                .any(|e| e.to_string() == message),
            "{key}: {message}"
        );
    }
    let mut many = vec![];
    for i in 0..201 {
        let mut v = n.clone();
        v.id = Uuid::from_u128(n.id.as_u128() + i);
        v.name = format!("N{i}");
        v.remote_name = format!("n{i}");
        many.push(v);
    }
    assert_eq!(
        validate_variables(&many)[0].to_string(),
        "Use at most 200 show variables."
    );
    many.pop();
    assert!(validate_variables(&many).is_empty());
    let mut s = VariableStore::from_persisted(vec![n], 0, 0).unwrap();
    s.set("n", json!(i64::MAX), 0, 0).unwrap();
    assert!(s.add("n", 1).unwrap().clamped);
    assert_eq!(s.add("n", 1).unwrap().value, i64::MAX);
    s.set("n", json!(i64::MIN), 0, 0).unwrap();
    assert!(s.add("n", -1).unwrap().clamped);
}
#[test]
fn format_table_values_inverses_and_no_match() {
    let mut t = make(json!({"name":"T","type":"text","start":"Straße"}));
    let text = Field {
        kind: FieldKind::Text,
        choices: vec![],
        min: None,
        max: None,
    };
    assert_eq!(
        format_value(&t, None, LinkFormat::UpperCase, &text).unwrap(),
        FormattedValue::Value(json!("STRASSE"))
    );
    assert_eq!(
        parse_for_variable(&json!("typed"), LinkFormat::UpperCase, &t).unwrap(),
        VariableValue::Text("typed".into())
    );
    let choice = Field {
        kind: FieldKind::Choice,
        choices: vec![Choice {
            value: "double".into(),
            label: "Double bonus".into(),
        }],
        ..text.clone()
    };
    assert_eq!(
        format_value(&t, None, LinkFormat::MatchChoice, &choice).unwrap(),
        FormattedValue::NoValue
    );
    if let VariableData::Text { value, .. } = &mut t.data {
        *value = "DOUBLE BONUS".into();
    }
    assert_eq!(
        format_value(&t, None, LinkFormat::MatchChoice, &choice).unwrap(),
        FormattedValue::Value(json!("double"))
    );
    let n = make(json!({"name":"N","type":"number","start":999}));
    let integer = Field {
        kind: FieldKind::Integer,
        min: Some(0.0),
        max: Some(100.0),
        ..text.clone()
    };
    assert_eq!(
        format_value(&n, None, LinkFormat::Identity, &integer).unwrap(),
        FormattedValue::Value(json!(100.0))
    );
    assert_eq!(
        parse_for_variable(&json!("-3rd"), LinkFormat::Ordinal, &n).unwrap(),
        VariableValue::Number(-3)
    );
    assert_eq!(
        parse_for_variable(&json!("bad"), LinkFormat::UpperCase, &n)
            .unwrap_err()
            .to_string(),
        "Type a whole number."
    );
    assert!(parse_for_variable(&json!("3"), LinkFormat::Identity, &n).is_err());
    let b = make(json!({"name":"B","type":"yesNo","start":true}));
    let boolean = Field {
        kind: FieldKind::Boolean,
        ..text
    };
    assert_eq!(
        format_value(&b, None, LinkFormat::Identity, &boolean).unwrap(),
        FormattedValue::Value(json!(true))
    );
    assert!(parse_for_variable(&json!(1), LinkFormat::Identity, &b).is_err());
    assert_eq!(
        incompatible_reason(VariableType::Clock, FieldKind::Boolean).unwrap(),
        "A clock can't feed a Yes/No field."
    );
    assert_eq!(
        incompatible_reason(VariableType::Number, FieldKind::Boolean).unwrap(),
        "A number can't feed a Yes/No field."
    );
    assert_eq!(
        incompatible_reason(VariableType::Text, FieldKind::Number).unwrap(),
        "Text can't feed a number field."
    );
    for v in [
        VariableType::Clock,
        VariableType::Number,
        VariableType::Text,
        VariableType::YesNo,
    ] {
        for f in [
            FieldKind::Text,
            FieldKind::Integer,
            FieldKind::Number,
            FieldKind::Boolean,
            FieldKind::Choice,
        ] {
            assert_eq!(
                formats(v, f).is_empty(),
                incompatible_reason(v, f).is_some()
            );
        }
    }
}
