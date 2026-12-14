//! The single item → OGraf data builder (ADR 0174, ADR 0177 §3). Pure: callers supply server
//! time and the media service's view; no network I/O can happen here.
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
    /// An OGraf Image field (ADR 0177 §1.1): string typed, `gddType` whose first segment is
    /// `file-path` and which ends in `image-path`.
    pub image: bool,
}
pub type FieldMap = BTreeMap<String, FieldSpec>;

/// Rule 1.1's `gddType` test; nested traversal is deliberately absent (ADR 0174).
fn is_image_gdd_type(gdd_type: Option<&str>) -> bool {
    gdd_type.is_some_and(|t| t.split('/').next() == Some("file-path") && t.ends_with("image-path"))
}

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
                    image: matches!(kind, Some(FieldKind::Text | FieldKind::Choice))
                        && is_image_gdd_type(spec["gddType"].as_str()),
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
        Some(Value::String(value)) => {
            let displayed = field
                .and_then(|f| f.choices.iter().find(|c| c.value == *value))
                .map_or_else(|| value.clone(), |c| c.label.clone());
            if crate::media::parse_link(&displayed).is_some() {
                crate::media::loggable(&displayed)
            } else {
                displayed
            }
        }
        Some(Value::Number(value)) => value.to_string(),
        Some(value) => value.to_string(),
    }
}
/// How a link in an image field is delivered (ADR 0177 §3.1); the media service decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaResolution {
    /// Pinned and the copy verified present: the root-relative `/media/<sha>.<ext>` path.
    Pinned(String),
    /// Blanked (§3.1, §5.4): the field becomes `""` with a red warning, because the address is
    /// refused or because the website's bytes were rejected and there is no saved copy.
    Blanked(BlankReason),
    /// No pin yet, a fetch running, or failed with no copy: the URL passes through unchanged.
    Passthrough,
}

/// Why a field is blanked; decides the warning's words, never its colour (always red).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlankReason {
    /// Loopback, link-local, an unapproved LAN host, …: the address itself (§5.4).
    Address,
    /// Not an image, too large or an unsafe SVG, and no saved copy to fall back on (§3.1).
    Rejected,
}

/// The media service's view of pinned links, as seen by the one builder.
pub trait MediaView {
    fn resolve(&self, url_key: &str) -> MediaResolution;
    fn inspect_images(&self) -> bool {
        true
    }
    fn failure_reason(&self, _url_key: &str) -> Option<String> {
        None
    }
}

/// No media service: every link passes through (tests, definition-only resolution).
pub struct NoMedia;
impl MediaView for NoMedia {
    fn resolve(&self, _: &str) -> MediaResolution {
        MediaResolution::Passthrough
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaWarningKind {
    /// Amber: the link has no saved copy yet, so the renderer fetches it itself.
    NotSaved,
    /// Red: the address is refused; the field was blanked.
    Refused,
    /// Red: the website's answer was rejected (wrong type, too large, unsafe SVG) and there is
    /// no saved copy; the field was blanked.
    Rejected,
}

/// A media warning is a separate list from link warnings (§3.1); it never makes a field
/// "refused" in the ADR 0174 sense. Its message names the field, never the address (§4.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaWarning {
    pub field_key: String,
    pub kind: MediaWarningKind,
    pub label: String,
    pub label_is_key: bool,
    /// The link's pin key, for the API; never part of `message()`.
    pub url: String,
    pub reason: Option<String>,
}

impl MediaWarning {
    pub fn tone(&self) -> &'static str {
        match self.kind {
            MediaWarningKind::NotSaved => "amber",
            MediaWarningKind::Refused | MediaWarningKind::Rejected => "red",
        }
    }
    pub fn message(&self) -> String {
        use super::error::wording::media;
        let label = if self.label_is_key {
            format!("“{}”", self.label)
        } else {
            self.label.clone()
        };
        let template = match self.kind {
            MediaWarningKind::NotSaved => media::NOT_SAVED,
            MediaWarningKind::Refused => media::REFUSED,
            MediaWarningKind::Rejected => media::REJECTED,
        };
        let reason = self.reason.clone().unwrap_or_else(|| {
            media::reason(
                if self.kind == MediaWarningKind::Rejected {
                    crate::media::ErrorCategory::NotAnImage
                } else {
                    crate::media::ErrorCategory::BlockedAddress
                },
                None,
            )
        });
        super::error::wording::fill(template, &[("field", &label), ("reason", &reason)])
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Effective {
    pub data: Map<String, Value>,
    pub warnings: Vec<LinkWarning>,
    pub media_warnings: Vec<MediaWarning>,
    /// Image fields whose (link-resolved) typed value is a link: key → the link's pin key,
    /// before substitution. `Origin` records these so an existing instance never swaps (§3.3).
    pub image_urls: BTreeMap<String, String>,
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
    media: &dyn MediaView,
) -> Effective {
    let mut result = Effective {
        data: item.data.clone(),
        warnings: vec![],
        media_warnings: vec![],
        image_urls: BTreeMap::new(),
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
    // Link warnings can change without any image key changing (e.g. a clock control).
    if !media.inspect_images() {
        return result;
    }
    // Linked fields resolved first (§3.2); a value that is a link is substituted the same way.
    for (key, spec) in fields.iter().filter(|(_, spec)| spec.image) {
        let Some(Value::String(value)) = result.data.get(key) else {
            continue;
        };
        let Some(url_key) = crate::media::link_key(value) else {
            continue;
        };
        result.image_urls.insert(key.clone(), url_key.clone());
        let warning = |kind| MediaWarning {
            field_key: key.clone(),
            kind,
            label: spec.label.clone(),
            label_is_key: spec.label_is_key,
            url: url_key.clone(),
            reason: media.failure_reason(&url_key),
        };
        match media.resolve(&url_key) {
            MediaResolution::Pinned(path) => {
                result.data.insert(key.clone(), Value::String(path));
            }
            MediaResolution::Blanked(reason) => {
                result
                    .data
                    .insert(key.clone(), Value::String(String::new()));
                result.media_warnings.push(warning(match reason {
                    BlankReason::Address => MediaWarningKind::Refused,
                    BlankReason::Rejected => MediaWarningKind::Rejected,
                }));
            }
            MediaResolution::Passthrough => {
                result
                    .media_warnings
                    .push(warning(MediaWarningKind::NotSaved));
            }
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
            "object": {"type": "object"}, "array": {"type": "array"}, "missing": {},
            "logo": {"type": "string", "gddType": "file-path/image-path"},
            "logoNullable": {"type": ["null", "string"], "gddType": "file-path/image-path"},
            "clip": {"type": "string", "gddType": "file-path/video-path"},
            "path": {"type": "string", "gddType": "file-path"},
            "notString": {"type": "integer", "gddType": "file-path/image-path"},
            "nested": {"type": "object", "properties": {"logo": {"type": "string", "gddType": "file-path/image-path"}}}
        }}));
        assert_eq!(fields["text"].field.as_ref().unwrap().kind, FieldKind::Text);
        // ADR 0177 §1.1: Image fields, top level only.
        assert!(fields["logo"].image && fields["logoNullable"].image);
        for key in [
            "text",
            "clip",
            "path",
            "notString",
            "nested",
            "choice",
            "int",
        ] {
            assert!(!fields[key].image, "{key}");
        }
        assert!(!fields.contains_key("nested.logo"));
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
        let resolved = effective_data(&item, &store, 0, &fields, &NoMedia);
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
        let resolved = effective_data(&item, &store, 0, &fields, &NoMedia);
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

    struct Pins(BTreeMap<String, MediaResolution>);
    impl MediaView for Pins {
        fn resolve(&self, url: &str) -> MediaResolution {
            self.0
                .get(url)
                .cloned()
                .unwrap_or(MediaResolution::Passthrough)
        }
    }

    /// ADR 0177 §3.1–3.2: pinned → `/media/…`, refused → `""` with a red warning, otherwise the
    /// URL passes through with an amber warning; links resolve first; nothing else is touched.
    #[test]
    fn image_links_are_substituted_after_links_resolve_with_separate_media_warnings() {
        let mut store = VariableStore::default();
        let logo_variable = store
            .create(
                serde_json::from_value::<VariableDraft>(
                    json!({"name": "Logo", "type": "text", "start": "HTTPS://CDN.test/linked.png"}),
                )
                .unwrap(),
                Uuid::now_v7(),
                0,
                0,
            )
            .unwrap()
            .id;
        let fields = fields_from_schema(&json!({"properties": {
            "logo": {"type": "string", "label": "Team logo", "gddType": "file-path/image-path"},
            "sponsor": {"type": "string", "gddType": "file-path/image-path"},
            "bad": {"type": "string", "gddType": "file-path/image-path"},
            "local": {"type": "string", "gddType": "file-path/image-path"},
            "data": {"type": "string", "gddType": "file-path/image-path"},
            "linked": {"type": "string", "gddType": "file-path/image-path"},
            "text": {"type": "string"}
        }}));
        let mut item = RundownItem { id: Uuid::now_v7(), take_id: 1, name: "Bug".into(), group_id: None,
            graphic: GraphicRef { id: Uuid::now_v7(), version_hash: "a".repeat(64) },
            data: json!({"logo": "https://img.test/home.png", "sponsor": "http://img.test/sponsor.png",
                "bad": "http://127.0.0.1:8686/api/v1/health", "local": "logos/home.png",
                "data": "data:image/png;base64,AAAA", "linked": "typed", "text": "https://img.test/home.png"})
                .as_object().unwrap().clone(),
            target: Target { channel_id: "1".into(), layer: 1 }, live_update: true, mappings: vec![], pinned_actions: vec![],
            links: BTreeMap::new(), hidden_actions: vec![] };
        item.links.insert(
            "linked".into(),
            ItemLink {
                variable_id: logo_variable,
                format: LinkFormat::Identity,
            },
        );
        let pins = Pins(
            [
                (
                    "https://img.test/home.png".to_owned(),
                    MediaResolution::Pinned(format!("/media/{}.png", "a".repeat(64))),
                ),
                (
                    "http://127.0.0.1:8686/api/v1/health".to_owned(),
                    MediaResolution::Blanked(BlankReason::Address),
                ),
                (
                    "https://cdn.test/linked.png".to_owned(),
                    MediaResolution::Pinned(format!("/media/{}.webp", "b".repeat(64))),
                ),
            ]
            .into(),
        );
        let resolved = effective_data(&item, &store, 0, &fields, &pins);
        assert_eq!(
            resolved.data["logo"],
            format!("/media/{}.png", "a".repeat(64))
        );
        assert_eq!(
            resolved.data["sponsor"], "http://img.test/sponsor.png",
            "no pin: passthrough"
        );
        assert_eq!(resolved.data["bad"], "", "refused: blanked");
        assert_eq!(resolved.data["local"], "logos/home.png");
        assert_eq!(resolved.data["data"], "data:image/png;base64,AAAA");
        assert_eq!(
            resolved.data["linked"],
            format!("/media/{}.webp", "b".repeat(64)),
            "the linked value is a link"
        );
        assert_eq!(
            resolved.data["text"], "https://img.test/home.png",
            "not an image field"
        );
        assert!(
            resolved.warnings.is_empty(),
            "media warnings never refuse a field"
        );
        assert!(!resolved.refuses("bad"));
        let kinds: Vec<(&str, MediaWarningKind)> = resolved
            .media_warnings
            .iter()
            .map(|w| (w.field_key.as_str(), w.kind))
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("bad", MediaWarningKind::Refused),
                ("sponsor", MediaWarningKind::NotSaved)
            ]
        );
        assert_eq!(
            resolved.image_urls,
            [
                (
                    "bad".to_owned(),
                    "http://127.0.0.1:8686/api/v1/health".to_owned()
                ),
                (
                    "linked".to_owned(),
                    "https://cdn.test/linked.png".to_owned()
                ),
                ("logo".to_owned(), "https://img.test/home.png".to_owned()),
                (
                    "sponsor".to_owned(),
                    "http://img.test/sponsor.png".to_owned()
                ),
            ]
            .into()
        );
        let refused = &resolved.media_warnings[0];
        assert_eq!(refused.tone(), "red");
        assert!(
            refused.message().starts_with("“bad” won't show on air:"),
            "{}",
            refused.message()
        );
        assert!(
            !refused.message().contains("127.0.0.1"),
            "never an address in a message"
        );
        let not_saved = &resolved.media_warnings[1];
        assert_eq!(not_saved.tone(), "amber");
        assert!(!not_saved.message().contains("img.test"));
        // The typed document is untouched.
        assert_eq!(item.data["logo"], "https://img.test/home.png");
        assert_eq!(item.data["bad"], "http://127.0.0.1:8686/api/v1/health");
    }
}
