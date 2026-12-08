//! The single item → OGraf data builder (ADR 0174). Pure: callers supply server time.
use crate::show::RundownItem;
use noplayout_datasource::format::{self, Choice, Field, FieldKind, FormattedValue};
use noplayout_datasource::{VariableData, VariableStore};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Keep non-scalars too, to distinguish a missing property from a non-linkable one.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldSpec {
    pub label: String,
    pub field: Option<Field>,
}
pub type FieldMap = BTreeMap<String, FieldSpec>;

pub fn fields_from_schema(schema: &Value) -> FieldMap {
    schema["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, spec)| {
            let kind = spec["type"].as_str().or_else(|| {
                spec["type"]
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .find(|s| *s != "null")
            });
            let kind = match kind {
                Some("string") if spec["enum"].is_array() => Some(FieldKind::Choice),
                Some("string") => Some(FieldKind::Text),
                Some("integer") => Some(FieldKind::Integer),
                Some("number") => Some(FieldKind::Number),
                Some("boolean") => Some(FieldKind::Boolean),
                _ => None,
            };
            (
                key.clone(),
                FieldSpec {
                    label: spec["label"].as_str().unwrap_or(key).into(),
                    field: kind.map(|kind| Field {
                        kind,
                        choices: spec["enum"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(|value| Choice {
                                value: value.into(),
                                label: spec["gddOptions"]["labels"][value]
                                    .as_str()
                                    .unwrap_or(value)
                                    .into(),
                            })
                            .collect(),
                        min: spec["minimum"].as_f64(),
                        max: spec["maximum"].as_f64(),
                    }),
                },
            )
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkWarning {
    pub field_key: String,
    pub message: String,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Effective {
    pub data: Map<String, Value>,
    pub warnings: Vec<LinkWarning>,
}

pub fn effective_data(
    item: &RundownItem,
    store: &VariableStore,
    server_us: i64,
    fields: &FieldMap,
) -> Effective {
    let mut result = Effective {
        data: item.data.clone(),
        warnings: vec![],
    };
    for (key, link) in &item.links {
        let label = fields.get(key).map_or(key.as_str(), |s| s.label.as_str());
        let resolved = (|| {
            let variable = store.by_id(link.variable_id).ok_or_else(|| {
                format!("{label}: its variable is missing, so it keeps its value.")
            })?;
            let field = fields
                .get(key)
                .and_then(|s| s.field.as_ref())
                .ok_or_else(|| format!("{label} can't be linked in this graphic any more."))?;
            if !format::formats(variable.data.variable_type(), field.kind).contains(&link.format) {
                return Err(format!("{} can't feed {label} any more.", variable.name));
            }
            match format::format_value(
                variable,
                store.clock(variable.id).map(|c| c.value_us(server_us)),
                link.format,
                field,
            ) {
                Ok(FormattedValue::Value(value)) => Ok(value),
                Ok(FormattedValue::NoValue) => {
                    let value = match &variable.data {
                        VariableData::Text { value, .. } => value.as_str(),
                        _ => "",
                    };
                    Err(format!(
                        "{label}: no choice matches “{value}”, so it keeps its value."
                    ))
                }
                Err(_) => Err(format!("{} can't feed {label} any more.", variable.name)),
            }
        })();
        match resolved {
            Ok(value) => {
                result.data.insert(key.clone(), value);
            }
            Err(message) => result.warnings.push(LinkWarning {
                field_key: key.clone(),
                message,
            }),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::show::{GraphicRef, ItemLink, Target};
    use noplayout_datasource::{LinkFormat, VariableDraft};
    use serde_json::json;
    use uuid::Uuid;

    #[test]
    fn schema_top_level_scalars_nullable_choices_bounds_and_hidden() {
        let fields = fields_from_schema(&json!({"properties": {
            "text": {"type": ["null", "string"], "hidden": true},
            "int": {"type": "integer", "minimum": 0, "maximum": 99},
            "number": {"type": "number"}, "bool": {"type": "boolean"},
            "choice": {"type": "string", "enum": ["a", "b"], "gddOptions": {"labels": {"a": "Alpha"}}},
            "object": {"type": "object"}, "array": {"type": "array"}, "missing": {}
        }}));
        assert_eq!(fields["text"].field.as_ref().unwrap().kind, FieldKind::Text);
        assert_eq!(fields["int"].field.as_ref().unwrap().max, Some(99.0));
        assert_eq!(
            fields["choice"].field.as_ref().unwrap().choices[0].label,
            "Alpha"
        );
        assert_eq!(
            fields["choice"].field.as_ref().unwrap().choices[1].label,
            "b"
        );
        for key in ["object", "array", "missing"] {
            assert!(fields[key].field.is_none());
        }
    }

    #[test]
    fn overlays_clock_number_choice_and_keeps_typed_on_every_refusal() {
        let mut store = VariableStore::default();
        let mut make = |draft: Value| {
            store
                .create(
                    serde_json::from_value::<VariableDraft>(draft).unwrap(),
                    Uuid::now_v7(),
                    0,
                    0,
                )
                .unwrap()
                .id
        };
        let clock = make(
            json!({"name": "Game clock", "type": "clock", "direction": "down", "resetValuesMs": [42310], "tenthsUnderMinute": true}),
        );
        let score = make(json!({"name": "Score", "type": "number", "start": 120}));
        let period = make(json!({"name": "Period", "type": "text", "start": "HOME"}));
        let fields = fields_from_schema(&json!({"properties": {
            "time": {"type": "string"}, "score": {"type": "integer", "maximum": 99},
            "possession": {"type": "string", "label": "Possession", "enum": ["home", "away"]},
            "bool": {"type": "boolean"}, "object": {"type": "object"}
        }}));
        let mut item = RundownItem { id: Uuid::now_v7(), take_id: 1, name: "Bug".into(), group_id: None,
            graphic: GraphicRef { id: Uuid::now_v7(), version_hash: "a".repeat(64) },
            data: json!({"time": "old", "score": 0, "possession": "away", "bool": false, "object": {}, "gone": "kept"}).as_object().unwrap().clone(),
            target: Target { channel_id: "1".into(), layer: 1 }, live_update: true, mappings: vec![], pinned_actions: vec![], links: BTreeMap::new(), hidden_actions: vec![] };
        for (key, id, format) in [
            ("time", clock, LinkFormat::MssTenths),
            ("score", score, LinkFormat::Identity),
            ("possession", period, LinkFormat::MatchChoice),
        ] {
            item.links.insert(
                key.into(),
                ItemLink {
                    variable_id: id,
                    format,
                },
            );
        }
        let resolved = effective_data(&item, &store, 0, &fields);
        assert!(resolved.warnings.is_empty());
        assert_eq!(resolved.data["time"], "42.4");
        assert_eq!(resolved.data["score"], json!(99.0));
        assert_eq!(resolved.data["possession"], "home");
        store.set("period", json!("5TH"), 0, 0).unwrap();
        for (key, id) in [
            ("bool", clock),
            ("object", clock),
            ("gone", clock),
            ("missing", Uuid::now_v7()),
        ] {
            item.links.insert(
                key.into(),
                ItemLink {
                    variable_id: id,
                    format: LinkFormat::Mss,
                },
            );
        }
        item.links.get_mut("score").unwrap().format = LinkFormat::Ordinal;
        let resolved = effective_data(&item, &store, 0, &fields);
        assert_eq!(resolved.warnings.len(), 6);
        assert_eq!(resolved.data["possession"], "away");
        assert_eq!(resolved.data["score"], 0);
        assert_eq!(
            resolved
                .warnings
                .iter()
                .find(|w| w.field_key == "possession")
                .unwrap()
                .message,
            "Possession: no choice matches “5TH”, so it keeps its value."
        );
        assert_eq!(item.data["time"], "old");
    }
}
