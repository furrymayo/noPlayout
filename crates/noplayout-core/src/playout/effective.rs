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
    pub label_is_key: bool,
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
                    label_is_key: spec["label"].as_str().is_none(),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkWarningKind {
    MissingVariable,
    UnlinkableField,
    Incompatible,
    UnmatchedChoice,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkWarning {
    pub field_key: String,
    pub kind: LinkWarningKind,
    pub label: String,
    pub label_is_key: bool,
    pub variable_name: Option<String>,
    pub refused_value: Option<Value>,
    pub typed_value: Option<Value>,
}

impl LinkWarning {
    /// Health knows the held instance value; the pure builder does not.
    pub fn message(&self, held: Option<&Value>, fields: &FieldMap) -> String {
        let label = if self.label_is_key {
            format!("“{}”", self.label)
        } else {
            self.label.clone()
        };
        let subject = match self.kind {
            LinkWarningKind::MissingVariable => format!("{label}: its variable is gone."),
            LinkWarningKind::UnlinkableField => {
                format!("{label}: this graphic can't link it anymore.")
            }
            LinkWarningKind::Incompatible => format!(
                "{label}: {} can't feed it anymore.",
                self.variable_name.as_deref().unwrap_or_default()
            ),
            LinkWarningKind::UnmatchedChoice => format!(
                "{label}: no choice matches “{}”.",
                display_value(self.refused_value.as_ref(), None)
            ),
        };
        let field = fields.get(&self.field_key).and_then(|s| s.field.as_ref());
        let typed = display_value(self.typed_value.as_ref(), field);
        let consequence = if held.is_none()
            || held == self.typed_value.as_ref()
            || (held == Some(&Value::Null) && self.typed_value.is_none())
        {
            format!(" It shows its typed value, {typed}.")
        } else {
            let last = display_value(held, field);
            format!(" On air it keeps {last}. The next TAKE shows its typed value, {typed}.")
        };
        subject + &consequence
    }
}

fn display_value(value: Option<&Value>, field: Option<&Field>) -> String {
    match value {
        None | Some(Value::Null) => "(empty)".into(),
        Some(Value::Bool(true)) => "Yes".into(),
        Some(Value::Bool(false)) => "No".into(),
        Some(Value::String(value)) => field
            .and_then(|f| f.choices.iter().find(|c| c.value == *value))
            .map_or_else(|| value.clone(), |c| c.label.clone()),
        Some(Value::Number(value)) => value.to_string(),
        Some(value) => value.to_string(),
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct Effective {
    pub data: Map<String, Value>,
    pub warnings: Vec<LinkWarning>,
}
impl Effective {
    pub fn refuses(&self, key: &str) -> bool {
        self.warnings.iter().any(|w| w.field_key == key)
    }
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
        let spec = fields.get(key);
        let variable = store.by_id(link.variable_id);
        let resolved = (|| {
            let variable = variable.ok_or(LinkWarningKind::MissingVariable)?;
            let field = spec
                .and_then(|s| s.field.as_ref())
                .ok_or(LinkWarningKind::UnlinkableField)?;
            if !format::formats(variable.data.variable_type(), field.kind).contains(&link.format) {
                return Err(LinkWarningKind::Incompatible);
            }
            match format::format_value(
                variable,
                store.clock(variable.id).map(|c| c.value_us(server_us)),
                link.format,
                field,
            ) {
                Ok(FormattedValue::Value(value)) => Ok(value),
                Ok(FormattedValue::NoValue) => Err(LinkWarningKind::UnmatchedChoice),
                Err(_) => Err(LinkWarningKind::Incompatible),
            }
        })();
        match resolved {
            Ok(value) => {
                result.data.insert(key.clone(), value);
            }
            Err(kind) => result.warnings.push(LinkWarning {
                field_key: key.clone(),
                kind,
                label: spec.map_or_else(|| key.clone(), |s| s.label.clone()),
                label_is_key: spec.is_none_or(|s| s.label_is_key),
                variable_name: variable.map(|v| v.name.clone()),
                refused_value: variable.map(|v| match &v.data {
                    VariableData::Text { value, .. } => Value::String(value.clone()),
                    VariableData::Number { value, .. } => Value::from(*value),
                    VariableData::YesNo { value, .. } => Value::Bool(*value),
                    VariableData::Clock { value_ms, .. } => Value::from(
                        store
                            .clock(v.id)
                            .map_or(*value_ms, |c| c.value_ms(server_us)),
                    ),
                }),
                typed_value: item.data.get(key).cloned(),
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
    fn warnings_render_subjects_values_and_instance_consequences() {
        let fields = fields_from_schema(&json!({"properties": {
            "choice": {"type": "string", "enum": ["home", "away"], "gddOptions": {"labels": {"home": "HOME", "away": "AWAY"}}}
        }}));
        let mut warning = LinkWarning {
            field_key: "choice".into(),
            kind: LinkWarningKind::MissingVariable,
            label: "Possession".into(),
            label_is_key: false,
            variable_name: Some("Period".into()),
            refused_value: Some(json!("5TH")),
            typed_value: Some(json!("away")),
        };
        for (kind, subject) in [
            (
                LinkWarningKind::MissingVariable,
                "Possession: its variable is gone.",
            ),
            (
                LinkWarningKind::UnlinkableField,
                "Possession: this graphic can't link it anymore.",
            ),
            (
                LinkWarningKind::Incompatible,
                "Possession: Period can't feed it anymore.",
            ),
            (
                LinkWarningKind::UnmatchedChoice,
                "Possession: no choice matches “5TH”.",
            ),
        ] {
            warning.kind = kind;
            assert_eq!(
                warning.message(None, &fields),
                format!("{subject} It shows its typed value, AWAY.")
            );
            assert_eq!(
                warning.message(Some(&json!("away")), &fields),
                format!("{subject} It shows its typed value, AWAY.")
            );
            assert_eq!(
                warning.message(Some(&json!("home")), &fields),
                format!(
                    "{subject} On air it keeps HOME. The next TAKE shows its typed value, AWAY."
                )
            );
        }
        warning.kind = LinkWarningKind::UnlinkableField;
        warning.label = "homeScore".into();
        warning.label_is_key = true;
        warning.typed_value = None;
        assert_eq!(
            warning.message(None, &fields),
            "“homeScore”: this graphic can't link it anymore. It shows its typed value, (empty)."
        );
        for (value, expected) in [
            (json!(true), "Yes"),
            (json!(false), "No"),
            (json!(44), "44"),
            (json!("raw text"), "raw text"),
            (Value::Null, "(empty)"),
        ] {
            assert_eq!(display_value(Some(&value), None), expected);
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
                .message(None, &fields),
            "Possession: no choice matches “5TH”. It shows its typed value, away."
        );
        assert_eq!(item.data["time"], "old");
    }
}
