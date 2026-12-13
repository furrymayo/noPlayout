use noplayout_datasource::format::{
    Field, FieldKind, FormattedValue, format_value, formats, incompatible_reason,
};
use noplayout_datasource::{ClockDirection, Variable, VariableData, VariableType, clock};
use serde_json::{Value, json};
use std::path::PathBuf;
use uuid::Uuid;

fn variable(data: VariableData) -> Variable {
    Variable {
        id: Uuid::from_u128(1),
        name: "Example".into(),
        sub_label: None,
        remote_name: "example".into(),
        in_playout: true,
        data,
    }
}
fn view(v: &Variable) -> Value {
    let mut out = serde_json::to_value(v).unwrap();
    out.as_object_mut().unwrap().remove("anchorUtcMs");
    if matches!(v.data, VariableData::Clock { .. }) {
        out["anchorServerUs"] = Value::Null;
    }
    out["display"] = json!("");
    out
}
#[test]
fn client_format_vectors_match_rust() {
    use FieldKind::*;
    let types = [
        VariableType::Number,
        VariableType::Text,
        VariableType::YesNo,
        VariableType::Clock,
    ];
    let kinds = [Text, Integer, Number, Boolean, Choice];
    let mut pairs = vec![];
    for t in types {
        for k in kinds {
            pairs.push(
                json!({"type":t,"kind":k,"formats":formats(t,k),"reason":incompatible_reason(t,k)}),
            );
        }
    }
    let mut variables = vec![];
    for n in [0, 11, 12, 13, 21, 22, 101, -21] {
        variables.push(variable(VariableData::Number {
            start: 0,
            value: n,
            min: None,
            max: None,
            steps: vec![-1, 1],
        }));
    }
    for text in ["Hello straße", "Double BONUS", "DOUBLE", "unknown"] {
        variables.push(variable(VariableData::Text {
            start: "".into(),
            value: text.into(),
            quick_values: vec![],
        }));
    }
    variables.push(variable(VariableData::YesNo {
        start: false,
        value: true,
    }));
    let mut clocks = vec![];
    for direction in [ClockDirection::Down, ClockDirection::Up] {
        for ms in [463200, 59950, 60000, 59900, 42310, 1, 0] {
            for tenths in [true, false] {
                clocks.push(json!({"valueMs":ms,"direction":direction,"tenths":tenths,
                    "expected":clock::display(i128::from(ms)*1000,direction,tenths)}));
            }
            variables.push(variable(VariableData::Clock {
                direction,
                reset_values_ms: vec![1200000],
                tenths_under_minute: true,
                follows: None,
                running: false,
                value_ms: ms,
                anchor_utc_ms: None,
            }));
        }
    }
    let mut values = vec![];
    for v in &variables {
        for kind in kinds {
            let field = Field {
                kind,
                choices: vec![noplayout_datasource::format::Choice {
                    value: "double".into(),
                    label: "Double bonus".into(),
                }],
                min: Some(0.0),
                max: Some(99.0),
            };
            for format in formats(v.data.variable_type(), kind) {
                let expected = match format_value(v, None, *format, &field).unwrap() {
                    FormattedValue::Value(value) => value,
                    FormattedValue::NoValue => Value::Null,
                };
                values.push(json!({"view":view(v),"format":format,"nowUs":0,
                "field":{"kind":kind,"min":field.min,"max":field.max,"choices":field.choices},"expected":expected}));
            }
        }
    }
    // Running anchors use the same exact clock arithmetic as the runtime store.
    let running = variable(VariableData::Clock {
        direction: ClockDirection::Down,
        reset_values_ms: vec![1200000],
        tenths_under_minute: true,
        follows: None,
        running: true,
        value_ms: 464000,
        anchor_utc_ms: Some(0),
    });
    let field = Field {
        kind: Text,
        choices: Vec::new(),
        min: None,
        max: None,
    };
    for format in formats(VariableType::Clock, Text) {
        let expected = match format_value(&running, Some(463200000), *format, &field).unwrap() {
            FormattedValue::Value(v) => v,
            _ => unreachable!(),
        };
        let mut wire = view(&running);
        wire["anchorServerUs"] = json!(1000000);
        values.push(json!({"view":wire,"format":format,"nowUs":1800000,"field":{"kind":"text"},"expected":expected}));
    }
    let output = format!(
        "{}\n",
        serde_json::to_string_pretty(&json!({"pairs":pairs,"values":values,"clocks":clocks}))
            .unwrap()
    );
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/ui/lib/__fixtures__/format-vectors.json");
    if std::env::var("NOPLAYOUT_WRITE_FORMAT_VECTORS").as_deref() == Ok("1") {
        std::fs::write(&path, &output).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        output,
        "regenerate with NOPLAYOUT_WRITE_FORMAT_VECTORS=1"
    );
}
