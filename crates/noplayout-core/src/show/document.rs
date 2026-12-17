use noplayout_datasource::{LinkFormat, Variable, validate_variables};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use uuid::Uuid;

/// Schema 3 (ADR 0177 §2.1): `mediaPins` after `variables`. A v1 or v2 file gets the newer
/// fields added on open; a newer file is refused with [`NEWER_SHOW`].
pub const SCHEMA_VERSION: u32 = 3;
pub const NEWER_SHOW: &str =
    "This show was saved by a newer noPlayout. Update noPlayout to open it.";
pub const MAX_TAKE_ID: u16 = 9999;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Show {
    pub schema_version: u32,
    pub id: Uuid,
    pub name: String,
    pub groups: Vec<Group>,
    /// Items are shared by pointer between the document and undo snapshots (ADR 0118 §2):
    /// an edit replaces only the `Arc`s it touched. The JSON shape is a plain array.
    #[serde(with = "arc_items")]
    pub items: Vec<Arc<RundownItem>>,
    /// Opaque until M4.5 (STATUS.md); preserve without interpretation.
    pub data_sources: Vec<Value>,
    pub take_id_keys: Vec<TakeIdKey>,
    pub variables: Vec<Variable>,
    /// Web-linked images pinned to a content-hashed local copy (ADR 0177 §2), keyed by the
    /// link's WHATWG serialization and shared by every item that uses the URL. Owned by the
    /// media service, outside the edit journal like `onAir` (§2.3).
    pub media_pins: BTreeMap<String, MediaPin>,
    /// Opaque restore data owned by the playout service, not the edit journal.
    pub on_air: Option<Map<String, Value>>,
}

/// One pinned link (ADR 0177 §2.1). The bytes live in the engine's store under `sha256`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaPin {
    pub sha256: String,
    pub media_type: crate::media::MediaType,
    pub bytes: u64,
    /// `0` when the document does not say (an SVG without a size).
    pub width: u32,
    pub height: u32,
    /// UTC milliseconds of the fetch that produced these bytes.
    pub fetched_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
    /// The pin this one replaced, one level deep, for "Use previous image" (§2.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<PreviousPin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviousPin {
    pub sha256: String,
    pub media_type: crate::media::MediaType,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub fetched_at: i64,
}

impl MediaPin {
    /// The copy this pin would fall back to: itself, trimmed to the `previous` shape.
    pub fn as_previous(&self) -> PreviousPin {
        PreviousPin {
            sha256: self.sha256.clone(),
            media_type: self.media_type,
            bytes: self.bytes,
            width: self.width,
            height: self.height,
            fetched_at: self.fetched_at,
        }
    }
    /// "Use previous image" (§2.3): the previous copy becomes current and the current one
    /// becomes previous, so the action is reversible the same way. `None` without a previous.
    pub fn swapped(&self) -> Option<MediaPin> {
        let previous = self.previous.as_ref()?;
        Some(MediaPin {
            sha256: previous.sha256.clone(),
            media_type: previous.media_type,
            bytes: previous.bytes,
            width: previous.width,
            height: previous.height,
            fetched_at: previous.fetched_at,
            etag: None,
            last_modified: None,
            previous: Some(self.as_previous()),
        })
    }
}

/// `Vec<Arc<RundownItem>>` on the wire is the same array of items as before.
mod arc_items {
    use super::RundownItem;
    use serde::{Deserialize, Deserializer, Serializer};
    use std::sync::Arc;
    pub fn serialize<S: Serializer>(items: &[Arc<RundownItem>], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(items.iter().map(|i| &**i))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Arc<RundownItem>>, D::Error> {
        Vec::<RundownItem>::deserialize(d).map(|v| v.into_iter().map(Arc::new).collect())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Group {
    pub id: Uuid,
    pub name: String,
    pub collapsed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RundownItem {
    pub id: Uuid,
    pub take_id: u16,
    pub name: String,
    pub group_id: Option<Uuid>,
    pub graphic: GraphicRef,
    pub data: Map<String, Value>,
    pub target: Target,
    pub live_update: bool,
    /// Opaque M4.5 mapping entries (STATUS.md).
    pub mappings: Vec<Value>,
    pub pinned_actions: Vec<String>,
    pub links: BTreeMap<String, ItemLink>,
    pub hidden_actions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemLink {
    pub variable_id: Uuid,
    pub format: LinkFormat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GraphicRef {
    pub id: Uuid,
    pub version_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    pub channel_id: String,
    pub layer: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TakeIdKey {
    pub key: String,
    pub take_id: u16,
    pub action: KeyAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyAction {
    Cue,
    CueAndTake,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationError {
    pub path: String,
    pub message: String,
}

impl Show {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            id: Uuid::now_v7(),
            name: name.into(),
            groups: vec![],
            items: vec![],
            data_sources: vec![],
            take_id_keys: vec![],
            variables: vec![],
            media_pins: BTreeMap::new(),
            on_air: None,
        }
    }

    pub fn from_json(json: &str) -> Result<Self, Vec<ValidationError>> {
        let mut root: Value = serde_json::from_str(json).map_err(|e| {
            vec![ValidationError {
                path: "$".into(),
                message: e.to_string(),
            }]
        })?;
        if root
            .get("schemaVersion")
            .and_then(Value::as_u64)
            .is_some_and(|n| n > u64::from(SCHEMA_VERSION))
        {
            return Err(vec![ValidationError {
                path: "schemaVersion".into(),
                message: NEWER_SHOW.into(),
            }]);
        }
        let version = root.get("schemaVersion").and_then(Value::as_u64);
        if version == Some(1) {
            // Add only v2 fields. Malformed v1 fields and unknown fields still fail preflight.
            if let Some(object) = root.as_object_mut() {
                object
                    .entry("variables")
                    .or_insert_with(|| Value::Array(vec![]));
            }
            if let Some(items) = root.get_mut("items").and_then(Value::as_array_mut) {
                for item in items {
                    if let Some(object) = item.as_object_mut() {
                        object
                            .entry("links")
                            .or_insert_with(|| Value::Object(Map::new()));
                        object
                            .entry("hiddenActions")
                            .or_insert_with(|| Value::Array(vec![]));
                    }
                }
            }
        }
        if matches!(version, Some(1 | 2)) {
            // v2 → v3 (ADR 0177 §2.2, the ADR 0171 pattern): add only `mediaPins`.
            root["schemaVersion"] = Value::from(SCHEMA_VERSION);
            if let Some(object) = root.as_object_mut() {
                object
                    .entry("mediaPins")
                    .or_insert_with(|| Value::Object(Map::new()));
            }
        }
        let mut errors = vec![];
        check_shape(&root, "", Shape::Show, &mut errors);
        if !errors.is_empty() {
            return Err(errors);
        }
        let show: Self = serde_json::from_value(root).map_err(|e| {
            vec![ValidationError {
                path: "$".into(),
                message: e.to_string(),
            }]
        })?;
        let errors = show.validate();
        if errors.is_empty() {
            Ok(show)
        } else {
            Err(errors)
        }
    }

    /// All semantic errors, in document order. Missing key targets are deliberately valid.
    /// Items form ascending group blocks (`groups` order), then one ungrouped tail.
    pub fn validate(&self) -> Vec<ValidationError> {
        use std::collections::{HashMap, HashSet};
        let mut errors = vec![];
        let mut error = |path: String, message: &str| {
            errors.push(ValidationError {
                path,
                message: message.into(),
            })
        };
        if self.schema_version != SCHEMA_VERSION {
            error(
                "schemaVersion".into(),
                if self.schema_version > SCHEMA_VERSION {
                    NEWER_SHOW
                } else {
                    "Unsupported show version."
                },
            );
        }
        if !is_v7(self.id) {
            error("id".into(), "Expected a UUIDv7.");
        }
        let mut ids = HashSet::from([self.id]);
        let mut groups = HashMap::new();
        for (i, group) in self.groups.iter().enumerate() {
            if !is_v7(group.id) {
                error(format!("groups[{i}].id"), "Expected a UUIDv7.");
            }
            if !ids.insert(group.id) {
                error(format!("groups[{i}].id"), "Duplicate id.");
            }
            groups.entry(group.id).or_insert(i);
        }
        let mut numbers = HashSet::new();
        let mut last_rank = 0;
        for (i, item) in self.items.iter().enumerate() {
            let p = format!("items[{i}]");
            if !is_v7(item.id) {
                error(format!("{p}.id"), "Expected a UUIDv7.");
            }
            if !ids.insert(item.id) {
                error(format!("{p}.id"), "Duplicate id.");
            }
            if !(1..=MAX_TAKE_ID).contains(&item.take_id) {
                error(format!("{p}.takeId"), "Use a whole number from 1 to 9999.");
            }
            if !numbers.insert(item.take_id) {
                error(format!("{p}.takeId"), "Duplicate Take ID.");
            }
            let rank = match item.group_id {
                None => self.groups.len(),
                Some(id) => match groups.get(&id) {
                    Some(rank) => *rank,
                    None => {
                        error(format!("{p}.groupId"), "Unknown group.");
                        self.groups.len()
                    }
                },
            };
            if rank < last_rank {
                error(
                    format!("{p}.groupId"),
                    "Keep each group's items together in group order.",
                );
            }
            last_rank = last_rank.max(rank);
            // References may repeat across items; they are not owned document identities.
            if !is_v7(item.graphic.id) {
                error(format!("{p}.graphic.id"), "Expected a UUIDv7.");
            }
            if item.graphic.version_hash.is_empty() {
                error(
                    format!("{p}.graphic.versionHash"),
                    "A graphic version is required.",
                );
            }
            if !crate::channelspec::CHANNEL_IDS.contains(&item.target.channel_id.as_str()) {
                error(format!("{p}.target.channelId"), "Use channel 1, 2, 3 or 4.");
            }
            if !(1..=crate::channelspec::MAX_LAYERS).contains(&item.target.layer) {
                error(format!("{p}.target.layer"), "Use a layer from 1 to 998.");
            }
            let mut pins = HashSet::new();
            if item
                .pinned_actions
                .iter()
                .any(|p| p.is_empty() || !pins.insert(p))
            {
                error(
                    format!("{p}.pinnedActions"),
                    "Pinned actions must be nonempty and unique.",
                );
            }
        }
        for (i, item) in self.items.iter().enumerate() {
            for (key, link) in &item.links {
                if key.is_empty() {
                    error(
                        format!("items[{i}].links"),
                        "A linked field key must not be empty.",
                    );
                }
                if !self.variables.iter().any(|v| v.id == link.variable_id) {
                    error(
                        format!("items[{i}].links.{key}.variableId"),
                        "Linked variable not found.",
                    );
                }
            }
            let mut hidden = HashSet::new();
            if item
                .hidden_actions
                .iter()
                .any(|id| id.is_empty() || !hidden.insert(id))
            {
                error(
                    format!("items[{i}].hiddenActions"),
                    "Hidden actions must be nonempty and unique.",
                );
            }
        }
        let mut keys = HashSet::new();
        for (i, key) in self.take_id_keys.iter().enumerate() {
            if key.key.trim().is_empty() || !keys.insert(&key.key) {
                error(
                    format!("takeIdKeys[{i}].key"),
                    "Keys must be nonempty and unique.",
                );
            }
            if !(1..=MAX_TAKE_ID).contains(&key.take_id) {
                error(
                    format!("takeIdKeys[{i}].takeId"),
                    "Use a whole number from 1 to 9999.",
                );
            }
        }
        for (url, pin) in &self.media_pins {
            let p = format!("mediaPins.{url}");
            if crate::media::link_key(url).as_deref() != Some(url.as_str()) {
                error(p.clone(), "Use the http or https link as the pin key.");
            }
            if !crate::media::is_sha256_hex(&pin.sha256) {
                error(format!("{p}.sha256"), "Expected a lowercase hex SHA-256.");
            }
            if pin.bytes == 0 {
                error(format!("{p}.bytes"), "A pinned image has bytes.");
            }
            if let Some(previous) = &pin.previous {
                if !crate::media::is_sha256_hex(&previous.sha256) {
                    error(
                        format!("{p}.previous.sha256"),
                        "Expected a lowercase hex SHA-256.",
                    );
                }
                if previous.bytes == 0 {
                    error(format!("{p}.previous.bytes"), "A pinned image has bytes.");
                }
            }
        }
        for e in validate_variables(&self.variables) {
            if let noplayout_datasource::VariableError::Invalid { field, message } = e {
                errors.push(ValidationError {
                    path: field,
                    message,
                });
            }
        }
        errors
    }
}

fn is_v7(id: Uuid) -> bool {
    id.get_version() == Some(uuid::Version::SortRand) && id.get_variant() == uuid::Variant::RFC4122
}

#[derive(Clone, Copy)]
enum Shape {
    Show,
    Group,
    Item,
    Graphic,
    Target,
    Key,
    String,
    UuidString,
    U16,
    U32,
    Action,
    StringArray,
    Bool,
    Object,
    OpaqueArray,
    NullableObject,
    NullableId,
    Variables,
    Links,
    Pins,
}

/// Structural preflight supplies field paths without a new dependency. The opaque fields
/// deliberately stop recursion; serde is a second strict type/required-field check.
fn check_shape(value: &Value, path: &str, shape: Shape, errors: &mut Vec<ValidationError>) {
    use Shape::*;
    let fields: &[(&str, Shape)] = match shape {
        Show => &[
            ("schemaVersion", U32),
            ("id", UuidString),
            ("name", String),
            ("groups", Group),
            ("items", Item),
            ("dataSources", OpaqueArray),
            ("takeIdKeys", Key),
            ("variables", Variables),
            ("mediaPins", Pins),
            ("onAir", NullableObject),
        ],
        Group => &[("id", UuidString), ("name", String), ("collapsed", Bool)],
        Item => &[
            ("id", UuidString),
            ("takeId", U16),
            ("name", String),
            ("groupId", NullableId),
            ("graphic", Graphic),
            ("data", Object),
            ("target", Target),
            ("liveUpdate", Bool),
            ("mappings", OpaqueArray),
            ("pinnedActions", StringArray),
            ("links", Links),
            ("hiddenActions", StringArray),
        ],
        Graphic => &[("id", UuidString), ("versionHash", String)],
        Target => &[("channelId", String), ("layer", U32)],
        Key => &[("key", String), ("takeId", U16), ("action", Action)],
        _ => &[],
    };
    if !fields.is_empty() {
        if let Some(object) = value.as_object() {
            for key in object.keys() {
                if !fields.iter().any(|(name, _)| key == name) {
                    errors.push(ValidationError {
                        path: join(path, key),
                        message: "Unknown field.".into(),
                    });
                }
            }
            for (name, child) in fields {
                let p = join(path, name);
                match object.get(*name) {
                    None => errors.push(ValidationError {
                        path: p,
                        message: "Missing field.".into(),
                    }),
                    Some(value)
                        if matches!((shape, *name), (Show, "groups" | "items" | "takeIdKeys")) =>
                    {
                        if let Some(array) = value.as_array() {
                            for (i, entry) in array.iter().enumerate() {
                                check_shape(entry, &format!("{p}[{i}]"), *child, errors);
                            }
                        } else {
                            errors.push(ValidationError {
                                path: p,
                                message: "Expected an array.".into(),
                            });
                        }
                    }
                    Some(value) => check_shape(value, &p, *child, errors),
                }
            }
            return;
        }
    } else {
        let valid = match shape {
            String => value.is_string(),
            UuidString => value
                .as_str()
                .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok()),
            U16 => value.as_u64().is_some_and(|n| u16::try_from(n).is_ok()),
            U32 => value.as_u64().is_some_and(|n| u32::try_from(n).is_ok()),
            Action => matches!(value.as_str(), Some("cue" | "cueAndTake")),
            StringArray => {
                if let Some(array) = value.as_array() {
                    for (i, entry) in array.iter().enumerate() {
                        check_shape(entry, &format!("{path}[{i}]"), String, errors);
                    }
                    true
                } else {
                    false
                }
            }
            Variables => {
                if let Some(array) = value.as_array() {
                    for (i, entry) in array.iter().enumerate() {
                        if let Err(e) = serde_json::from_value::<Variable>(entry.clone()) {
                            errors.push(ValidationError {
                                path: format!("{path}[{i}]"),
                                message: format!("Invalid variable structure: {e}"),
                            });
                        }
                    }
                    true
                } else {
                    false
                }
            }
            Links => {
                if let Some(object) = value.as_object() {
                    for (key, entry) in object {
                        if serde_json::from_value::<ItemLink>(entry.clone()).is_err() {
                            errors.push(ValidationError {
                                path: join(path, key),
                                message: "Use a variable id and a known link format.".into(),
                            });
                        }
                    }
                    true
                } else {
                    false
                }
            }
            Pins => {
                if let Some(object) = value.as_object() {
                    for (key, entry) in object {
                        if serde_json::from_value::<MediaPin>(entry.clone()).is_err() {
                            errors.push(ValidationError {
                                path: join(path, key),
                                message: "Invalid pinned image structure.".into(),
                            });
                        }
                    }
                    true
                } else {
                    false
                }
            }
            Bool => value.is_boolean(),
            Object => value.is_object(),
            OpaqueArray => value.is_array(),
            NullableObject => value.is_null() || value.is_object(),
            NullableId => {
                value.is_null()
                    || value
                        .as_str()
                        .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok())
            }
            _ => false,
        };
        if valid {
            return;
        }
    }
    errors.push(ValidationError {
        path: if path.is_empty() {
            "$".into()
        } else {
            path.into()
        },
        message: "Invalid value type.".into(),
    });
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.into()
    } else {
        format!("{path}.{key}")
    }
}
