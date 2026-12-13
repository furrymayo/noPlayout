use crate::ClockDirection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum VariableType {
    Number,
    Text,
    YesNo,
    Clock,
}
impl VariableType {
    pub fn display_word(self) -> &'static str {
        match self {
            Self::Number => "Number",
            Self::Text => "Text",
            Self::YesNo => "Yes/No",
            Self::Clock => "Clock",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum VariableData {
    Number {
        start: i64,
        value: i64,
        #[schema(required = true)]
        min: Option<i64>,
        #[schema(required = true)]
        max: Option<i64>,
        steps: Vec<i64>,
    },
    Text {
        start: String,
        value: String,
        #[serde(rename = "quickValues")]
        quick_values: Vec<String>,
    },
    YesNo {
        start: bool,
        value: bool,
    },
    Clock {
        direction: ClockDirection,
        #[serde(rename = "resetValuesMs")]
        reset_values_ms: Vec<i64>,
        #[serde(rename = "tenthsUnderMinute")]
        tenths_under_minute: bool,
        #[schema(required = true)]
        follows: Option<Uuid>,
        running: bool,
        #[serde(rename = "valueMs")]
        value_ms: i64,
        #[serde(rename = "anchorUtcMs")]
        #[schema(required = true)]
        anchor_utc_ms: Option<i64>,
    },
}
impl VariableData {
    pub fn variable_type(&self) -> VariableType {
        match self {
            Self::Number { .. } => VariableType::Number,
            Self::Text { .. } => VariableType::Text,
            Self::YesNo { .. } => VariableType::YesNo,
            Self::Clock { .. } => VariableType::Clock,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Variable {
    pub id: Uuid,
    pub name: String,
    #[schema(required = true)]
    pub sub_label: Option<String>,
    pub remote_name: String,
    pub in_playout: bool,
    #[serde(flatten)]
    pub data: VariableData,
}
// Splitting the common fields explicitly makes the flattened tagged union strict, including
// type-specific keys. serde's flatten + deny_unknown_fields combination cannot do that.
impl<'de> Deserialize<'de> for Variable {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut map = serde_json::Map::<String, Value>::deserialize(d)?;
        let mut common = serde_json::Map::new();
        for k in ["id", "name", "subLabel", "remoteName", "inPlayout"] {
            let v = map
                .remove(k)
                .ok_or_else(|| serde::de::Error::custom(format!("Missing field {k}.")))?;
            common.insert(k.into(), v);
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Common {
            id: Uuid,
            name: String,
            sub_label: Option<String>,
            remote_name: String,
            in_playout: bool,
        }
        let c: Common =
            serde_json::from_value(Value::Object(common)).map_err(serde::de::Error::custom)?;
        let required: &[&str] = match map.get("type").and_then(Value::as_str) {
            Some("number") => &["start", "value", "min", "max", "steps"],
            Some("text") => &["start", "value", "quickValues"],
            Some("yesNo") => &["start", "value"],
            Some("clock") => &[
                "direction",
                "resetValuesMs",
                "tenthsUnderMinute",
                "follows",
                "running",
                "valueMs",
                "anchorUtcMs",
            ],
            _ => &["type"],
        };
        for key in required {
            if !map.contains_key(*key) {
                return Err(serde::de::Error::custom(format!("Missing field {key}.")));
            }
        }
        let data = serde_json::from_value(Value::Object(map)).map_err(serde::de::Error::custom)?;
        Ok(Self {
            id: c.id,
            name: c.name,
            sub_label: c.sub_label,
            remote_name: c.remote_name,
            in_playout: c.in_playout,
            data,
        })
    }
}

/// Create settings; the optional current value is for undo. Runtime state is never accepted here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum VariableSettings {
    Number {
        start: i64,
        #[serde(default)]
        min: Option<i64>,
        #[serde(default)]
        max: Option<i64>,
        #[serde(default = "default_steps")]
        steps: Vec<i64>,
    },
    Text {
        start: String,
        #[serde(default, rename = "quickValues")]
        quick_values: Vec<String>,
    },
    YesNo {
        start: bool,
    },
    Clock {
        direction: ClockDirection,
        #[serde(rename = "resetValuesMs")]
        reset_values_ms: Vec<i64>,
        #[serde(default = "yes", rename = "tenthsUnderMinute")]
        tenths_under_minute: bool,
        #[serde(default)]
        follows: Option<Uuid>,
    },
}
fn yes() -> bool {
    true
}
fn default_steps() -> Vec<i64> {
    vec![-1, 1, 2, 3]
}
impl VariableSettings {
    pub fn into_data(self) -> VariableData {
        match self {
            Self::Number {
                start,
                min,
                max,
                steps,
            } => VariableData::Number {
                start,
                value: start,
                min,
                max,
                steps,
            },
            Self::Text {
                start,
                quick_values,
            } => VariableData::Text {
                value: start.clone(),
                start,
                quick_values,
            },
            Self::YesNo { start } => VariableData::YesNo {
                start,
                value: start,
            },
            Self::Clock {
                direction,
                reset_values_ms,
                tenths_under_minute,
                follows,
            } => VariableData::Clock {
                value_ms: reset_values_ms.first().copied().unwrap_or(0),
                direction,
                reset_values_ms,
                tenths_under_minute,
                follows,
                running: false,
                anchor_utc_ms: None,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VariableDraft {
    pub id: Option<Uuid>,
    pub name: String,
    pub sub_label: Option<String>,
    pub remote_name: Option<String>,
    #[schema(default = true, required = false)]
    pub in_playout: bool,
    pub value: Option<Value>,
    #[serde(flatten)]
    pub settings: VariableSettings,
}
impl<'de> Deserialize<'de> for VariableDraft {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut map = serde_json::Map::<String, Value>::deserialize(d)?;
        let id = map
            .remove("id")
            .map(serde_json::from_value)
            .transpose()
            .map_err(serde::de::Error::custom)?;
        let name = map
            .remove("name")
            .ok_or_else(|| serde::de::Error::missing_field("name"))?;
        let name = serde_json::from_value(name).map_err(serde::de::Error::custom)?;
        let sub_label = map
            .remove("subLabel")
            .map(serde_json::from_value)
            .transpose()
            .map_err(serde::de::Error::custom)?
            .flatten();
        let remote_name = map
            .remove("remoteName")
            .map(serde_json::from_value)
            .transpose()
            .map_err(serde::de::Error::custom)?
            .flatten();
        let in_playout = map
            .remove("inPlayout")
            .map(serde_json::from_value)
            .transpose()
            .map_err(serde::de::Error::custom)?
            .unwrap_or(true);
        let value = map.remove("value");
        let settings =
            serde_json::from_value(Value::Object(map)).map_err(serde::de::Error::custom)?;
        Ok(Self {
            id,
            name,
            sub_label,
            remote_name,
            in_playout,
            value,
            settings,
        })
    }
}

/// Null clears nullable settings; omission leaves them alone. Current values use `/set`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VariablePatch {
    pub name: Option<String>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub sub_label: Option<Option<String>>,
    pub remote_name: Option<String>,
    pub in_playout: Option<bool>,
    pub order: Option<usize>,
    #[serde(rename = "type")]
    pub variable_type: Option<VariableType>,
    pub start: Option<Value>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub min: Option<Option<i64>>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub max: Option<Option<i64>>,
    pub steps: Option<Vec<i64>>,
    pub quick_values: Option<Vec<String>>,
    pub direction: Option<ClockDirection>,
    pub reset_values_ms: Option<Vec<i64>>,
    pub tenths_under_minute: Option<bool>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub follows: Option<Option<Uuid>>,
}
fn nullable<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableValue {
    Number(i64),
    Text(String),
    YesNo(bool),
    Clock(i64),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableError {
    NotFound(String),
    Conflict(String),
    Invalid { field: String, message: String },
}
impl VariableError {
    pub fn invalid(field: &str, message: impl Into<String>) -> Self {
        Self::Invalid {
            field: field.into(),
            message: message.into(),
        }
    }
}
impl std::fmt::Display for VariableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(n) => write!(f, "No show variable “{n}” in the open show."),
            Self::Conflict(m) | Self::Invalid { message: m, .. } => f.write_str(m),
        }
    }
}
impl std::error::Error for VariableError {}

pub fn is_v7(id: Uuid) -> bool {
    id.get_version() == Some(uuid::Version::SortRand) && id.get_variant() == uuid::Variant::RFC4122
}
pub fn valid_remote_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.as_bytes()[0].is_ascii_lowercase_or_digit()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
trait AsciiName {
    fn is_ascii_lowercase_or_digit(&self) -> bool;
}
impl AsciiName for u8 {
    fn is_ascii_lowercase_or_digit(&self) -> bool {
        self.is_ascii_lowercase() || self.is_ascii_digit()
    }
}
pub fn remote_name(name: &str, used: &HashSet<String>) -> String {
    let mut slug = String::new();
    let mut gap = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            if gap && !slug.is_empty() {
                slug.push('-');
            }
            slug.push(c.to_ascii_lowercase());
            gap = false;
        } else {
            gap = true;
        }
    }
    slug.truncate(40);
    let base = slug.trim_end_matches('-');
    let base = if base.is_empty() { "variable" } else { base };
    if base != "reset-all" && !used.contains(base) {
        return base.into();
    }
    for n in 2_u64.. {
        let suffix = format!("-{n}");
        let candidate = format!("{}{}", &base[..base.len().min(40 - suffix.len())], suffix);
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

/// The one validation home, reused for file ingress and staged runtime transactions.
pub fn validate_variables(vars: &[Variable]) -> Vec<VariableError> {
    let mut errors = Vec::new();
    let mut add = |i: usize, field: &str, msg: String| {
        errors.push(VariableError::invalid(
            &format!("variables[{i}].{field}"),
            msg,
        ))
    };
    if vars.len() > 200 {
        errors.push(VariableError::invalid(
            "variables",
            "Use at most 200 show variables.",
        ));
        return errors;
    }
    let mut names = HashSet::new();
    let mut remotes = HashSet::new();
    let mut ids = HashSet::new();
    for (i, v) in vars.iter().enumerate() {
        if !is_v7(v.id) {
            add(i, "id", "Expected a UUIDv7.".into());
        }
        if !ids.insert(v.id) {
            add(i, "id", "That variable id is already used.".into());
        }
        if !(1..=60).contains(&v.name.trim().chars().count()) {
            add(i, "name", "Use a name from 1 to 60 characters.".into());
        }
        if !names.insert(v.name.trim().to_lowercase()) {
            add(
                i,
                "name",
                format!("Show variables already has {}.", v.name.trim()),
            );
        }
        if v.sub_label.as_ref().is_some_and(|s| s.chars().count() > 60) {
            add(i, "subLabel", "Use at most 60 characters.".into());
        }
        if v.remote_name == "reset-all" {
            add(i, "remoteName", "That remote name is reserved.".into());
        }
        if !valid_remote_name(&v.remote_name) {
            add(i, "remoteName", "Use 1 to 40 lowercase letters, digits or hyphens, starting with a letter or digit.".into());
        }
        if !remotes.insert(&v.remote_name) {
            add(i, "remoteName", "That remote name is already used.".into());
        }
        match &v.data {
            VariableData::Number {
                start,
                value,
                min,
                max,
                steps,
            } => {
                if min.zip(*max).is_some_and(|(a, b)| a > b) {
                    add(i, "min", "Lowest can't be more than Highest.".into());
                }
                for (field, n) in [("start", start), ("value", value)] {
                    if let Some(min) = min
                        && n < min
                    {
                        add(i, field, format!("Lowest is {min}"));
                    }
                    if let Some(max) = max
                        && n > max
                    {
                        add(i, field, format!("Highest is {max}"));
                    }
                }
                if steps.len() > 8 || steps.contains(&0) {
                    add(i, "steps", "Use at most 8 buttons, none of them 0.".into());
                }
            }
            VariableData::Text {
                start,
                value,
                quick_values,
            } => {
                for (field, s) in [("start", start), ("value", value)] {
                    if s.len() > 1024 {
                        add(i, field, "That text is too long: 1024 bytes at most (fewer letters with accents or emoji).".into());
                    }
                }
                if quick_values.len() > 12 {
                    add(i, "quickValues", "Use at most 12 quick values.".into());
                }
                for (j, s) in quick_values.iter().enumerate() {
                    if s.len() > 1024 {
                        add(
                            i,
                            &format!("quickValues[{j}]"),
                            "That text is too long: 1024 bytes at most (fewer letters with accents or emoji).".into(),
                        );
                    }
                }
            }
            VariableData::YesNo { .. } => {}
            VariableData::Clock {
                direction,
                reset_values_ms,
                follows,
                running,
                value_ms,
                anchor_utc_ms,
                ..
            } => {
                if !(1..=8).contains(&reset_values_ms.len())
                    || reset_values_ms
                        .iter()
                        .any(|v| !(0..=359_999_000).contains(v))
                {
                    add(
                        i,
                        "resetValuesMs",
                        "Use 1 to 8 reset values, each from 0:00 to 99:59:59.".into(),
                    );
                }
                if *direction == ClockDirection::Down && *value_ms < 0 {
                    add(i, "valueMs", "Lowest is 0".into());
                }
                if *running != anchor_utc_ms.is_some() {
                    add(
                        i,
                        "anchorUtcMs",
                        "A running clock needs anchorUtcMs; a stopped clock has none.".into(),
                    );
                }
                if let Some(id) = follows {
                    let valid = *id != v.id && vars.iter().any(|leader| leader.id == *id && matches!(leader.data, VariableData::Clock {follows: None, ..}))
                        && !vars.iter().any(|f| matches!(f.data, VariableData::Clock {follows: Some(target), ..} if target == v.id));
                    if !valid {
                        add(
                            i,
                            "follows",
                            "Pick a clock that runs on its own. A clock that others start and stop with can't follow one itself.".into(),
                        );
                    }
                }
            }
        }
    }
    errors
}
