use crate::clock::{decimal_tenths, display, rounded_units};
use crate::{Variable, VariableData, VariableType, VariableValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LinkFormat {
    MssTenths,
    Mss,
    Seconds,
    SecondsTenths,
    Tenths,
    AsIs,
    Ordinal,
    UpperCase,
    Identity,
    MatchChoice,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    Text,
    Integer,
    Number,
    Boolean,
    Choice,
}
impl FieldKind {
    fn word(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Integer => "whole-number",
            Self::Number => "number",
            Self::Boolean => "Yes/No",
            Self::Choice => "choice",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Choice {
    pub value: String,
    pub label: String,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub kind: FieldKind,
    pub choices: Vec<Choice>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}
pub fn formats(variable: VariableType, field: FieldKind) -> &'static [LinkFormat] {
    use LinkFormat::*;
    match (variable, field) {
        (VariableType::Clock, FieldKind::Text) => &[MssTenths, Mss, Seconds, SecondsTenths],
        (VariableType::Clock, FieldKind::Integer) => &[Seconds],
        (VariableType::Clock, FieldKind::Number) => &[Seconds, Tenths],
        (VariableType::Number, FieldKind::Text) => &[AsIs, Ordinal, UpperCase],
        (VariableType::Number, FieldKind::Integer | FieldKind::Number) => &[Identity],
        (VariableType::Text, FieldKind::Text) => &[Identity, UpperCase],
        (VariableType::Text, FieldKind::Choice) => &[MatchChoice],
        (VariableType::YesNo, FieldKind::Boolean) => &[Identity],
        _ => &[],
    }
}
pub fn incompatible_reason(variable: VariableType, field: FieldKind) -> Option<String> {
    if !formats(variable, field).is_empty() {
        return None;
    }
    let subject = match variable {
        VariableType::Text => "Text".into(),
        _ => format!("A {}", variable.display_word().to_lowercase()),
    };
    // Preserve the Yes/No display word, rather than lowercasing its label.
    let subject = if variable == VariableType::YesNo {
        "Yes/No".into()
    } else {
        subject
    };
    Some(format!("{subject} can't feed a {} field.", field.word()))
}
#[derive(Debug, Clone, PartialEq)]
pub enum FormattedValue {
    Value(Value),
    NoValue,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub &'static str);
impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for ParseError {}
const TIME: ParseError = ParseError("Type a time like 7:43 or 42.3.");
const WHOLE: ParseError = ParseError("Type a whole number.");

/// Caller supplies the current exact clock value, not its persisted anchor value.
pub fn format_value(
    variable: &Variable,
    clock_us: Option<i128>,
    format: LinkFormat,
    field: &Field,
) -> Result<FormattedValue, ParseError> {
    if !formats(variable.data.variable_type(), field.kind).contains(&format) {
        return Err(ParseError("That format doesn't fit this field."));
    }
    let value = match &variable.data {
        VariableData::Clock {
            direction,
            value_ms,
            ..
        } => {
            let us = clock_us.unwrap_or(i128::from(*value_ms) * 1000);
            match format {
                LinkFormat::MssTenths => json!(display(us, *direction, true)),
                LinkFormat::Mss => json!(display(us, *direction, false)),
                LinkFormat::Seconds => {
                    let n = rounded_units(us, *direction, 1_000_000) as i64;
                    if field.kind == FieldKind::Text {
                        json!(n.to_string())
                    } else {
                        json!(n)
                    }
                }
                LinkFormat::SecondsTenths => {
                    json!(decimal_tenths(rounded_units(us, *direction, 100_000)))
                }
                LinkFormat::Tenths => json!(rounded_units(us, *direction, 100_000) as f64 / 10.0),
                _ => unreachable!(),
            }
        }
        VariableData::Number { value, .. } => match format {
            LinkFormat::Ordinal => json!(ordinal(*value)),
            LinkFormat::Identity => {
                // Keep i64 exact when no field bound clips it (JSON integers can exceed 2^53).
                let n = *value as f64;
                let clipped =
                    field.min.is_some_and(|min| n < min) || field.max.is_some_and(|max| n > max);
                if clipped {
                    json!(
                        n.max(field.min.unwrap_or(f64::NEG_INFINITY))
                            .min(field.max.unwrap_or(f64::INFINITY))
                    )
                } else {
                    json!(value)
                }
            }
            _ => json!(value.to_string()),
        },
        VariableData::Text { value, .. } => match format {
            LinkFormat::UpperCase => json!(value.to_uppercase()),
            LinkFormat::MatchChoice => match field.choices.iter().find(|c| {
                c.value.to_lowercase() == value.to_lowercase()
                    || c.label.to_lowercase() == value.to_lowercase()
            }) {
                Some(c) => json!(c.value),
                None => return Ok(FormattedValue::NoValue),
            },
            _ => json!(value),
        },
        VariableData::YesNo { value, .. } => json!(value),
    };
    Ok(FormattedValue::Value(value))
}
pub fn ordinal(n: i64) -> String {
    let a = n.unsigned_abs();
    let suffix = if (11..=13).contains(&(a % 100)) {
        "th"
    } else {
        match a % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{n}{suffix}")
}

/// Clock API and linked-field inverses share this parser. Numeric JSON means seconds;
/// the explicit `{ms: ...}` API shape avoids ambiguity for callers with milliseconds.
pub fn parse_clock(input: &Value) -> Result<i64, ParseError> {
    if let Some(obj) = input.as_object() {
        if obj.len() == 1 {
            return obj.get("ms").and_then(Value::as_i64).ok_or(TIME);
        }
        return Err(TIME);
    }
    if let Some(n) = input.as_number() {
        // Parsing the decimal representation avoids binary floating-point drift at .001.
        return numeric_seconds_ms(&n.to_string());
    }
    let s = input.as_str().ok_or(TIME)?.trim();
    if let Some((minutes, seconds)) = s.split_once(':') {
        let (negative, minutes) = minutes
            .strip_prefix('-')
            .map_or((false, minutes), |s| (true, s));
        if minutes.is_empty() || !minutes.bytes().all(|c| c.is_ascii_digit()) {
            return Err(TIME);
        }
        let min: i128 = minutes.parse().map_err(|_| TIME)?;
        let whole = seconds.split('.').next().ok_or(TIME)?;
        if whole.len() != 2 || !whole.bytes().all(|c| c.is_ascii_digit()) {
            return Err(TIME);
        }
        let sec = parse_seconds(seconds, 1)?;
        if !(0..60_000).contains(&sec) {
            return Err(TIME);
        }
        let ms = min
            .checked_mul(60_000)
            .and_then(|n| n.checked_add(i128::from(sec)))
            .ok_or(TIME)?;
        i64::try_from(if negative { -ms } else { ms }).map_err(|_| TIME)
    } else {
        parse_seconds(s, 1)
    }
}
// JSON numbers may use exponents or finer-than-ms precision. Convert the decimal spelling
// exactly, truncating toward zero to the whole-ms wire unit without an f64 multiply.
fn numeric_seconds_ms(s: &str) -> Result<i64, ParseError> {
    let (negative, s) = s.strip_prefix('-').map_or((false, s), |s| (true, s));
    let (mantissa, exponent) = s
        .split_once(['e', 'E'])
        .map_or((s, Ok(0)), |(m, e)| (m, e.parse::<i32>()));
    let exponent = exponent.map_err(|_| TIME)?;
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return Ok(0);
    }
    let scale = exponent - i32::try_from(fraction.len()).map_err(|_| TIME)? + 3;
    let ms = if scale >= 0 {
        if digits.len() + scale as usize > 19 {
            return Err(TIME);
        }
        format!("{digits}{}", "0".repeat(scale as usize))
    } else {
        digits[..digits.len().saturating_sub((-scale) as usize)].to_owned()
    };
    if ms.is_empty() {
        return Ok(0);
    }
    let n = ms.parse::<i128>().map_err(|_| TIME)?;
    i64::try_from(if negative { -n } else { n }).map_err(|_| TIME)
}
fn parse_seconds(s: &str, fractional_digits: usize) -> Result<i64, ParseError> {
    let (negative, s) = s.strip_prefix('-').map_or((false, s), |s| (true, s));
    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty()
        || !whole.bytes().all(|c| c.is_ascii_digit())
        || fraction.len() > fractional_digits
        || !fraction.bytes().all(|c| c.is_ascii_digit())
        || (s.contains('.') && fraction.is_empty())
    {
        return Err(TIME);
    }
    let whole: i128 = whole.parse().map_err(|_| TIME)?;
    let mut fraction = fraction.to_owned();
    while fraction.len() < 3 {
        fraction.push('0');
    }
    let fraction: i128 = fraction.parse().map_err(|_| TIME)?;
    let ms = whole
        .checked_mul(1000)
        .and_then(|w| w.checked_add(fraction))
        .ok_or(TIME)?;
    i64::try_from(if negative { -ms } else { ms }).map_err(|_| TIME)
}
pub fn parse_for_variable(
    input: &Value,
    format: LinkFormat,
    variable: &Variable,
) -> Result<VariableValue, ParseError> {
    match variable.data.variable_type() {
        VariableType::Clock => match format {
            LinkFormat::MssTenths
            | LinkFormat::Mss
            | LinkFormat::Seconds
            | LinkFormat::SecondsTenths
            | LinkFormat::Tenths => parse_clock(input).map(VariableValue::Clock),
            _ => Err(TIME),
        },
        VariableType::Number => {
            let n = if format == LinkFormat::Identity {
                input.as_i64().ok_or(WHOLE)?
            } else if let Some(s) = input.as_str() {
                let s = s.trim();
                let s = if format == LinkFormat::Ordinal {
                    let end = s
                        .char_indices()
                        .take_while(|(i, c)| {
                            c.is_ascii_digit() || (*i == 0 && matches!(c, '-' | '+'))
                        })
                        .map(|(i, c)| i + c.len_utf8())
                        .last()
                        .unwrap_or(0);
                    &s[..end]
                } else {
                    s
                };
                s.parse().map_err(|_| WHOLE)?
            } else {
                input.as_i64().ok_or(WHOLE)?
            };
            Ok(VariableValue::Number(n))
        }
        VariableType::Text => input
            .as_str()
            .map(|s| VariableValue::Text(s.into()))
            .ok_or(ParseError("Type some text.")),
        VariableType::YesNo => input
            .as_bool()
            .map(VariableValue::YesNo)
            .ok_or(ParseError("Choose Yes or No.")),
    }
}
