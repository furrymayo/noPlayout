//! A closed JSON wire model. Schema validates shape/ranges; the semantic pass validates
//! references, property compatibility and timing. No v0 migration exists; future migrations
//! are forward-only. Every field below is intentional; unknown keys are rejected.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

pub const SCHEMA: &str = include_str!("../../../../schemas/designed-graphic-v1.schema.json");
/// Admission/resource limits, not timing/pixel-test tolerances.
pub const MAX_DOCUMENT_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_TOTAL_KEYFRAMES: usize = 65536;
/// Parent edges from any element (Group or otherwise) to its root; a root has depth 0.
pub const MAX_PARENT_DEPTH: usize = 32;
pub const MAX_RASTER_PIXELS: u64 = 16_777_216;

struct BoundedBuffer(Vec<u8>);
impl std::io::Write for BoundedBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self
            .0
            .len()
            .checked_add(bytes.len())
            .is_none_or(|n| n > MAX_DOCUMENT_BYTES)
        {
            return Err(std::io::Error::other("Designed document exceeds 4 MiB"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn schema_value() -> &'static Value {
    static SCHEMA_VALUE: OnceLock<Value> = OnceLock::new();
    SCHEMA_VALUE
        .get_or_init(|| serde_json::from_str(SCHEMA).expect("embedded Designed schema is JSON"))
}
/// Cheap shape/count checks BEFORE schema recursion, deserialization and graph walking.
/// Per-collection/per-track caps are read from the schema, not a second rules table.
fn resource_limits(value: &Value) -> Result<()> {
    for (key, cap) in schema_value()["$defs"]["resourceLimits"]["properties"]
        .as_object()
        .expect("resource caps")
    {
        if let Some(candidate) = value.get(key) {
            let (length, limit) = match candidate {
                Value::Array(a) => (a.len(), cap["maxItems"].as_u64()),
                Value::Object(o) => (o.len(), cap["maxProperties"].as_u64()),
                _ => continue,
            };
            if let Some(limit) = limit {
                require(
                    length as u64 <= limit,
                    "Designed collection resource limit exceeded",
                )?;
            }
        }
    }
    let per_track = schema_value()["$defs"]["track"]["properties"]["keyframes"]["maxItems"]
        .as_u64()
        .expect("keyframe cap");
    let mut total = 0usize;
    for key in ["segments", "updateTransitions"] {
        for segment in value
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            for track in segment
                .get("tracks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(keys) = track.get("keyframes").and_then(Value::as_array) {
                    require(
                        keys.len() as u64 <= per_track,
                        "Too many keyframes in track",
                    )?;
                    total = total.saturating_add(keys.len());
                    require(
                        total <= MAX_TOTAL_KEYFRAMES,
                        "Total keyframe resource limit exceeded",
                    )?;
                }
            }
        }
    }
    if let (Some(width), Some(height)) = (
        value["raster"]["width"].as_u64(),
        value["raster"]["height"].as_u64(),
    ) {
        require(
            width
                .checked_mul(height)
                .is_some_and(|n| n <= MAX_RASTER_PIXELS),
            "Raster pixel resource limit exceeded",
        )?;
    }
    Ok(())
}
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ContractError {
    pub code: &'static str,
    pub message: String,
}
type Result<T> = std::result::Result<T, ContractError>;
fn invalid(message: impl Into<String>) -> ContractError {
    ContractError {
        code: "invalidDocument",
        message: message.into(),
    }
}
fn require(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(invalid(message))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Document {
    pub format_version: u32,
    pub id: String,
    pub name: String,
    pub raster: Raster,
    pub elements: Vec<Element>,
    pub fields: Vec<Field>,
    pub segments: Vec<Segment>,
    pub update_transitions: Vec<UpdateTransition>,
    pub actions: Vec<CustomAction>,
    pub assets: BTreeMap<String, Asset>,
    pub fonts: Vec<FontRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<EditorState>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub frame_rate: FrameRate,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameRate {
    pub numerator: u32,
    pub denominator: u32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Transform {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub opacity: f64,
    pub rotation: f64,
    /// Normalized anchor in [0,1], relative to local element bounds.
    pub anchor_x: f64,
    pub anchor_y: f64,
    pub blend: Blend,
}
macro_rules! string_enum {
    ($name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $wire)] $variant),+ }
    };
}
string_enum!(Blend { Normal => "normal", Multiply => "multiply", Screen => "screen", Overlay => "overlay", Darken => "darken", Lighten => "lighten" });
string_enum!(Align { Left => "left", Center => "center", Right => "right" });
string_enum!(Overflow { Clip => "clip", Ellipsis => "ellipsis", Wrap => "wrap" });
string_enum!(Fit { Contain => "contain", Cover => "cover", Stretch => "stretch" });
string_enum!(Mask { None => "none", Rectangle => "rectangle", Ellipse => "ellipse" });
string_enum!(Direction { Up => "up", Down => "down" });
string_enum!(ClockDisplay { MinutesSeconds => "m:ss", SecondsTenths => "ss.t" });
string_enum!(ClockSource { Internal => "internal", Data => "data" });
// D1 (2026-12-13): unit of a clock's bound `valueField`; absent means milliseconds.
string_enum!(ClockValueUnit { Ms => "ms", S => "s" });
string_enum!(SegmentKind { In => "in", Step => "step", Out => "out" });
string_enum!(EmbeddingVerdict { Allowed => "allowed", Forbidden => "forbidden", Unknown => "unknown" });
string_enum!(FontStyle { Normal => "normal", Italic => "italic", Oblique => "oblique" });
string_enum!(Property {
    X => "x", Y => "y", Width => "width", Height => "height", Opacity => "opacity", Rotation => "rotation", AnchorX => "anchorX", AnchorY => "anchorY", Blend => "blend",
    FillColour => "fillColour", BorderColour => "borderColour", BorderWidth => "borderWidth", Radius => "radius", Text => "text", Colour => "colour", FontSize => "fontSize", FontWeight => "fontWeight", Tracking => "tracking", Align => "align", ShrinkToFit => "shrinkToFit", Overflow => "overflow", AssetHash => "assetHash", Fit => "fit", Mask => "mask", ValueMs => "valueMs", Running => "running", Direction => "direction", Display => "display"
});
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Binding {
    pub field_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ElementData<P> {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub transform: Transform,
    pub bindings: BTreeMap<Property, Binding>,
    pub properties: P,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Element {
    Rectangle(ElementData<RectangleProperties>),
    Text(ElementData<TextProperties>),
    Image(ElementData<ImageProperties>),
    Clock(ElementData<ClockProperties>),
    Group(ElementData<GroupProperties>),
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Fill {
    Solid {
        colour: String,
    },
    Linear {
        angle: f64,
        stops: Vec<GradientStop>,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GradientStop {
    pub offset: f64,
    pub colour: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Border {
    pub colour: String,
    pub width: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RectangleProperties {
    pub fill: Fill,
    pub border: Border,
    pub radius: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FontRef {
    pub hash: String,
    pub family: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextStyle {
    pub font: FontRef,
    pub font_size: f64,
    pub font_weight: u16,
    pub tracking: f64,
    pub align: Align,
    pub shrink_to_fit: bool,
    pub overflow: Overflow,
    pub colour: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextProperties {
    pub text: String,
    pub style: TextStyle,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImageProperties {
    pub asset_hash: String,
    pub fit: Fit,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClockProperties {
    pub style: TextStyle,
    pub direction: Direction,
    pub display: ClockDisplay,
    pub source: ClockSource,
    pub initial_ms: f64,
    pub running: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_field: Option<String>,
    /// Unit of `value_field` (D1): `None` reads as milliseconds; requires `value_field`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_unit: Option<ClockValueUnit>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupProperties {
    pub mask: Mask,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub value: String,
    pub label: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ScalarSpec {
    Text {
        multiline: bool,
    },
    Number {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
    },
    Boolean {},
    Colour {},
    Image {},
    Choice {
        choices: Vec<Choice>,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ScalarValue {
    Text(String),
    Number(f64),
    Boolean(bool),
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DataValue {
    Scalar(ScalarValue),
    List(Vec<ScalarValue>),
}
pub type Data = BTreeMap<String, DataValue>;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Field {
    Text {
        id: String,
        label: String,
        required: bool,
        default: String,
        multiline: bool,
    },
    Number {
        id: String,
        label: String,
        required: bool,
        default: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
    },
    Boolean {
        id: String,
        label: String,
        required: bool,
        default: bool,
    },
    Colour {
        id: String,
        label: String,
        required: bool,
        default: String,
    },
    Image {
        id: String,
        label: String,
        required: bool,
        default: String,
    },
    Choice {
        id: String,
        label: String,
        required: bool,
        default: String,
        choices: Vec<Choice>,
    },
    List {
        id: String,
        label: String,
        required: bool,
        default: Vec<ScalarValue>,
        items: ScalarSpec,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Easing {
    Linear {},
    EaseOut {},
    EaseInOut {},
    Snap {},
    CubicBezier {
        #[serde(rename = "controlPoints")]
        control_points: [f64; 4],
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Keyframe {
    pub time_ms: f64,
    pub value: ScalarValue,
    pub easing: Easing,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Track {
    pub element_id: String,
    pub property: Property,
    pub keyframes: Vec<Keyframe>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Segment {
    pub kind: SegmentKind,
    pub id: String,
    pub duration_ms: f64,
    pub tracks: Vec<Track>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateTransition {
    pub field_id: String,
    pub segment_id: String,
    pub duration_ms: f64,
    pub tracks: Vec<Track>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum CustomAction {
    JumpToSegment {
        id: String,
        name: String,
        #[serde(rename = "segmentId")]
        segment_id: String,
    },
    SetField {
        id: String,
        name: String,
        #[serde(rename = "fieldId")]
        field_id: String,
        value: DataValue,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Asset {
    pub media_type: String,
    pub extension: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FontEmbedding {
    pub verdict: EmbeddingVerdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs_type: Option<u16>,
    pub source: EmbeddingSource,
    pub licence: LicenceVerdict,
    pub reason: String,
}
string_enum!(EmbeddingSource { Sfnt => "sfnt", Reviewed => "reviewed", Unknown => "unknown" });
string_enum!(LicenceVerdict { Verified => "verified", Attested => "attested", Unknown => "unknown" });
string_enum!(FontExtension { Ttf => "ttf", Otf => "otf", Woff2 => "woff2" });
string_enum!(FontMediaType { Ttf => "font/ttf", Otf => "font/otf", Woff2 => "font/woff2" });
/// Authoring metadata only. E independently verifies/overwrites byte, flag and licence claims.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FontRecord {
    pub hash: String,
    pub family: String,
    pub style: FontStyle,
    pub weight: u16,
    pub media_type: FontMediaType,
    pub extension: FontExtension,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence_hash: Option<String>,
    pub embedding: FontEmbedding,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditorElement {
    pub hidden: bool,
    pub locked: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReferenceImage {
    pub hash: String,
    pub media_type: String,
    pub extension: String,
    pub opacity: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditorState {
    pub elements: BTreeMap<String, EditorElement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_image: Option<ReferenceImage>,
}

fn validator() -> &'static jsonschema::Validator {
    static VALIDATOR: OnceLock<jsonschema::Validator> = OnceLock::new();
    VALIDATOR.get_or_init(|| {
        jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .build(schema_value())
            .expect("embedded Designed schema is valid and uses only local refs")
    })
}
fn check_version(value: &Value) -> Result<()> {
    match value.get("formatVersion").and_then(Value::as_u64) {
        Some(1) => Ok(()),
        Some(version) => Err(ContractError {
            code: "unsupportedVersion",
            message: format!(
                "Unsupported Designed formatVersion {version}; only 1 is supported (no v0 migration)"
            ),
        }),
        None => Err(invalid("formatVersion must be the integer 1")),
    }
}
pub fn parse_document(bytes: &[u8]) -> Result<Document> {
    require(
        bytes.len() <= MAX_DOCUMENT_BYTES,
        "Designed document exceeds 4 MiB",
    )?;
    let value: Value = serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))?;
    check_version(&value)?; // Before deserializing any future/obsolete shape.
    resource_limits(&value)?;
    validator()
        .validate(&value)
        .map_err(|e| invalid(format!("{}: {e}", e.instance_path())))?;
    let document: Document = serde_json::from_value(value).map_err(|e| invalid(e.to_string()))?;
    document.validate()?;
    Ok(document)
}
impl Element {
    pub fn id(&self) -> &str {
        match self {
            Self::Rectangle(e) => &e.id,
            Self::Text(e) => &e.id,
            Self::Image(e) => &e.id,
            Self::Clock(e) => &e.id,
            Self::Group(e) => &e.id,
        }
    }
    pub fn parent_id(&self) -> Option<&str> {
        match self {
            Self::Rectangle(e) => e.parent_id.as_deref(),
            Self::Text(e) => e.parent_id.as_deref(),
            Self::Image(e) => e.parent_id.as_deref(),
            Self::Clock(e) => e.parent_id.as_deref(),
            Self::Group(e) => e.parent_id.as_deref(),
        }
    }
    pub fn bindings(&self) -> &BTreeMap<Property, Binding> {
        match self {
            Self::Rectangle(e) => &e.bindings,
            Self::Text(e) => &e.bindings,
            Self::Image(e) => &e.bindings,
            Self::Clock(e) => &e.bindings,
            Self::Group(e) => &e.bindings,
        }
    }
    pub fn property_kind(&self, property: Property) -> Option<PropertyKind> {
        use Property as P;
        use PropertyKind as K;
        match property {
            P::X
            | P::Y
            | P::Width
            | P::Height
            | P::Opacity
            | P::Rotation
            | P::AnchorX
            | P::AnchorY => return Some(K::Number),
            P::Blend => {
                return Some(K::Enum(&[
                    "normal", "multiply", "screen", "overlay", "darken", "lighten",
                ]));
            }
            _ => {}
        }
        if matches!(self, Self::Text(_) | Self::Clock(_)) {
            match property {
                P::Colour => return Some(K::Colour),
                P::FontSize | P::FontWeight | P::Tracking => return Some(K::Number),
                P::Align => return Some(K::Enum(&["left", "center", "right"])),
                P::ShrinkToFit => return Some(K::Boolean),
                P::Overflow => return Some(K::Enum(&["clip", "ellipsis", "wrap"])),
                _ => {}
            }
        }
        match (self, property) {
            (Self::Rectangle(e), P::FillColour)
                if matches!(e.properties.fill, Fill::Solid { .. }) =>
            {
                Some(K::Colour)
            }
            (Self::Rectangle(_), P::BorderColour) => Some(K::Colour),
            (Self::Rectangle(_), P::BorderWidth | P::Radius) => Some(K::Number),
            (Self::Text(_), P::Text) => Some(K::Text),
            (Self::Image(_), P::AssetHash) => Some(K::Image),
            (Self::Image(_), P::Fit) => Some(K::Enum(&["contain", "cover", "stretch"])),
            (Self::Group(_), P::Mask) => Some(K::Enum(&["none", "rectangle", "ellipse"])),
            (Self::Clock(_), P::ValueMs) => Some(K::Number),
            (Self::Clock(_), P::Running) => Some(K::Boolean),
            (Self::Clock(_), P::Direction) => Some(K::Enum(&["up", "down"])),
            (Self::Clock(_), P::Display) => Some(K::Enum(&["m:ss", "ss.t"])),
            _ => None,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyKind {
    Number,
    Boolean,
    Text,
    Colour,
    Image,
    Enum(&'static [&'static str]),
}
impl Field {
    pub fn id(&self) -> &str {
        match self {
            Self::Text { id, .. }
            | Self::Number { id, .. }
            | Self::Boolean { id, .. }
            | Self::Colour { id, .. }
            | Self::Image { id, .. }
            | Self::Choice { id, .. }
            | Self::List { id, .. } => id,
        }
    }
    pub fn spec(&self) -> ScalarSpec {
        match self {
            Self::Text { multiline, .. } => ScalarSpec::Text {
                multiline: *multiline,
            },
            Self::Number { min, max, .. } => ScalarSpec::Number {
                min: *min,
                max: *max,
            },
            Self::Boolean { .. } => ScalarSpec::Boolean {},
            Self::Colour { .. } => ScalarSpec::Colour {},
            Self::Image { .. } => ScalarSpec::Image {},
            Self::Choice { choices, .. } => ScalarSpec::Choice {
                choices: choices.clone(),
            },
            Self::List { items, .. } => items.clone(),
        }
    }
    pub fn default_value(&self) -> DataValue {
        DataValue::Scalar(match self {
            Self::Text { default, .. }
            | Self::Colour { default, .. }
            | Self::Image { default, .. }
            | Self::Choice { default, .. } => ScalarValue::Text(default.clone()),
            Self::Number { default, .. } => ScalarValue::Number(*default),
            Self::Boolean { default, .. } => ScalarValue::Boolean(*default),
            Self::List { default, .. } => return DataValue::List(default.clone()),
        })
    }
    pub fn validate_value(
        &self,
        value: &DataValue,
        assets: &BTreeMap<String, Asset>,
    ) -> Result<()> {
        let spec = self.spec();
        match (self, value) {
            (Self::List { .. }, DataValue::List(values)) => {
                for v in values {
                    spec.validate_value(v, assets)?;
                }
                Ok(())
            }
            (Self::List { .. }, _) | (_, DataValue::List(_)) => {
                Err(invalid("Field scalar/list type mismatch"))
            }
            (_, DataValue::Scalar(value)) => spec.validate_value(value, assets),
        }
    }
}
impl ScalarSpec {
    fn validate_value(&self, value: &ScalarValue, assets: &BTreeMap<String, Asset>) -> Result<()> {
        let valid = match (self, value) {
            (Self::Text { .. }, ScalarValue::Text(_))
            | (Self::Boolean {}, ScalarValue::Boolean(_)) => true,
            (Self::Number { min, max }, ScalarValue::Number(n)) => {
                n.is_finite() && min.is_none_or(|m| *n >= m) && max.is_none_or(|m| *n <= m)
            }
            (Self::Colour {}, ScalarValue::Text(s)) => colour(s),
            (Self::Image {}, ScalarValue::Text(s)) => image_asset(s, assets),
            (Self::Choice { choices }, ScalarValue::Text(s)) => {
                choices.iter().any(|c| c.value == *s)
            }
            _ => false,
        };
        require(
            valid,
            "Field value/default does not match its declared kind, bounds or choices",
        )
    }
    fn validate_spec(&self) -> Result<()> {
        match self {
            Self::Number {
                min: Some(min),
                max: Some(max),
            } => require(min <= max, "Field min exceeds max"),
            Self::Choice { choices } => {
                unique(
                    choices.iter().map(|c| c.value.as_str()),
                    "Duplicate choice value",
                )?;
                require(!choices.is_empty(), "Choice requires an option")
            }
            _ => Ok(()),
        }
    }
    fn compatible(&self, kind: PropertyKind) -> bool {
        match (self, kind) {
            (Self::Number { .. }, PropertyKind::Number)
            | (Self::Boolean {}, PropertyKind::Boolean)
            | (Self::Text { .. } | Self::Choice { .. }, PropertyKind::Text)
            | (Self::Colour {}, PropertyKind::Colour)
            | (Self::Image {}, PropertyKind::Image) => true,
            (Self::Choice { choices }, PropertyKind::Enum(options)) => {
                choices.iter().all(|c| options.contains(&c.value.as_str()))
            }
            _ => false,
        }
    }
}
fn colour(s: &str) -> bool {
    s.len() == 7
        && s.starts_with('#')
        && s.as_bytes()[1..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
}
fn hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn image_asset(s: &str, assets: &BTreeMap<String, Asset>) -> bool {
    hash(s)
        && assets
            .get(s)
            .is_some_and(|a| a.media_type.starts_with("image/"))
}
fn unique<'a>(ids: impl Iterator<Item = &'a str>, message: &str) -> Result<()> {
    let mut seen = BTreeSet::new();
    for id in ids {
        require(seen.insert(id), message)?;
    }
    Ok(())
}
fn property_value(
    property: Property,
    kind: PropertyKind,
    value: &ScalarValue,
    assets: &BTreeMap<String, Asset>,
) -> Result<()> {
    let valid = match (kind, value) {
        (PropertyKind::Number, ScalarValue::Number(n)) => {
            n.is_finite()
                && match property {
                    Property::Width
                    | Property::Height
                    | Property::BorderWidth
                    | Property::Radius
                    | Property::ValueMs => *n >= 0.0,
                    Property::Opacity | Property::AnchorX | Property::AnchorY => {
                        (0.0..=1.0).contains(n)
                    }
                    Property::FontSize => *n > 0.0,
                    Property::FontWeight => (1.0..=1000.0).contains(n) && n.fract() == 0.0,
                    _ => true,
                }
        }
        (PropertyKind::Boolean, ScalarValue::Boolean(_))
        | (PropertyKind::Text, ScalarValue::Text(_)) => true,
        (PropertyKind::Colour, ScalarValue::Text(s)) => colour(s),
        (PropertyKind::Image, ScalarValue::Text(s)) => image_asset(s, assets),
        (PropertyKind::Enum(options), ScalarValue::Text(s)) => options.contains(&s.as_str()),
        _ => false,
    };
    require(
        valid,
        "Property value has an incompatible type, range or asset reference",
    )
}
impl Document {
    pub fn step_count(&self) -> usize {
        1 + self
            .segments
            .iter()
            .filter(|s| s.kind == SegmentKind::Step)
            .count()
    }
    /// Pure runtime projection, not export/package construction. Reference bytes have their own
    /// editor resource; they are never a member of the runtime asset table by this reference.
    pub fn for_runtime(&self) -> Self {
        let mut doc = self.clone();
        doc.editor = None;
        doc
    }
    pub fn validate(&self) -> Result<()> {
        let mut buffer = BoundedBuffer(Vec::new());
        serde_json::to_writer(&mut buffer, self).map_err(|e| invalid(e.to_string()))?;
        let value: Value = serde_json::from_slice(&buffer.0).map_err(|e| invalid(e.to_string()))?;
        check_version(&value)?;
        resource_limits(&value)?;
        // serde serializes NaN/Infinity as null; the schema rejects null for every numeric slot.
        validator()
            .validate(&value)
            .map_err(|e| invalid(format!("{}: {e}", e.instance_path())))?;
        unique(
            self.elements.iter().map(Element::id),
            "Duplicate element id",
        )?;
        unique(self.fields.iter().map(Field::id), "Duplicate field id")?;
        unique(
            self.segments.iter().map(|s| s.id.as_str()),
            "Duplicate segment id",
        )?;
        unique(
            self.fonts.iter().map(|f| f.hash.as_str()),
            "Duplicate font hash",
        )?;
        unique(
            self.actions.iter().map(|a| match a {
                CustomAction::JumpToSegment { id, .. } | CustomAction::SetField { id, .. } => {
                    id.as_str()
                }
            }),
            "Duplicate action id",
        )?;
        let elements: BTreeMap<_, _> = self.elements.iter().map(|e| (e.id(), e)).collect();
        let fields: BTreeMap<_, _> = self.fields.iter().map(|f| (f.id(), f)).collect();
        let segments: BTreeSet<_> = self.segments.iter().map(|s| s.id.as_str()).collect();
        for field in &self.fields {
            field.spec().validate_spec()?;
            field.validate_value(&field.default_value(), &self.assets)?;
        }
        for font in &self.fonts {
            require(
                matches!(
                    (font.extension, font.media_type),
                    (FontExtension::Ttf, FontMediaType::Ttf)
                        | (FontExtension::Otf, FontMediaType::Otf)
                        | (FontExtension::Woff2, FontMediaType::Woff2)
                ),
                "Font extension/mediaType mismatch",
            )?;
        }
        for element in &self.elements {
            let mut seen = BTreeSet::from([element.id()]);
            let mut parent = element.parent_id();
            while let Some(id) = parent {
                require(seen.len() <= MAX_PARENT_DEPTH, "Parent depth exceeds 32")?;
                require(seen.insert(id), "Cyclic element parent chain")?;
                let target = elements
                    .get(id)
                    .ok_or_else(|| invalid("Dangling parentId"))?;
                require(
                    matches!(target, Element::Group(_)),
                    "parentId must name a Group",
                )?;
                parent = target.parent_id();
            }
            let style = match element {
                Element::Text(e) => Some(&e.properties.style),
                Element::Clock(e) => Some(&e.properties.style),
                _ => None,
            };
            if let Some(style) = style {
                require(
                    self.fonts
                        .iter()
                        .any(|f| f.hash == style.font.hash && f.family == style.font.family),
                    "Dangling/mismatched font reference",
                )?;
            }
            if let Element::Image(e) = element {
                require(
                    image_asset(&e.properties.asset_hash, &self.assets),
                    "Image must reference a known image asset",
                )?;
            }
            if let Element::Rectangle(e) = element
                && let Fill::Linear { stops, .. } = &e.properties.fill
            {
                require(
                    stops.windows(2).all(|w| w[0].offset <= w[1].offset),
                    "Gradient stops must be ordered",
                )?;
            }
            for (property, binding) in element.bindings() {
                let kind = element
                    .property_kind(*property)
                    .ok_or_else(|| invalid("Binding property is not available on this element"))?;
                let field = fields
                    .get(binding.field_id.as_str())
                    .ok_or_else(|| invalid("Dangling binding fieldId"))?;
                require(
                    field.spec().compatible(kind),
                    "Binding field/item type is incompatible with property",
                )?;
                let default = match (field.default_value(), binding.index) {
                    (DataValue::List(values), Some(index)) => {
                        values.get(index as usize).cloned().ok_or_else(|| {
                            invalid("List selector index must exist in field default")
                        })?
                    }
                    (DataValue::Scalar(value), None) => value,
                    _ => {
                        return Err(invalid(
                            "List binding requires index; scalar binding forbids index",
                        ));
                    }
                };
                property_value(*property, kind, &default, &self.assets)?;
            }
            if let Element::Clock(e) = element {
                let p = &e.properties;
                require(
                    p.source != ClockSource::Data
                        || p.value_field.is_some()
                        || e.bindings.contains_key(&Property::ValueMs),
                    "Data clock needs a Number value field/binding in milliseconds",
                )?;
                require(
                    p.value_unit.is_none() || p.value_field.is_some(),
                    "Clock valueUnit needs a value field",
                )?;
                for (id, property, expected) in [
                    (&p.value_field, Property::ValueMs, PropertyKind::Number),
                    (&p.running_field, Property::Running, PropertyKind::Boolean),
                ] {
                    if let Some(id) = id {
                        require(
                            !e.bindings.contains_key(&property),
                            "Clock field and binding cannot both control one property",
                        )?;
                        let field = fields
                            .get(id.as_str())
                            .ok_or_else(|| invalid("Dangling clock field"))?;
                        require(
                            !matches!(field, Field::List { .. })
                                && field.spec().compatible(expected),
                            "Clock field has wrong kind",
                        )?;
                        if let DataValue::Scalar(value) = field.default_value() {
                            property_value(property, expected, &value, &self.assets)?;
                        }
                    }
                }
            }
        }
        let last = self.segments.len() - 1; // schema guarantees >= 2
        for (index, segment) in self.segments.iter().enumerate() {
            let expected = if index == 0 {
                SegmentKind::In
            } else if index == last {
                SegmentKind::Out
            } else {
                SegmentKind::Step
            };
            require(
                segment.kind == expected,
                "Exactly one In first, one Out last; only Step in between",
            )?;
            self.validate_tracks(&segment.tracks, segment.duration_ms, &elements)?;
        }
        let mut triggers = BTreeSet::new();
        for update in &self.update_transitions {
            require(
                fields.contains_key(update.field_id.as_str())
                    && segments.contains(update.segment_id.as_str()),
                "Dangling update transition trigger",
            )?;
            require(
                triggers.insert((&update.field_id, &update.segment_id)),
                "Duplicate update transition trigger",
            )?;
            self.validate_tracks(&update.tracks, update.duration_ms, &elements)?;
        }
        for action in &self.actions {
            match action {
                CustomAction::JumpToSegment { segment_id, .. } => require(
                    segments.contains(segment_id.as_str()),
                    "Dangling action segment",
                )?,
                CustomAction::SetField {
                    field_id, value, ..
                } => fields
                    .get(field_id.as_str())
                    .ok_or_else(|| invalid("Dangling action field"))?
                    .validate_value(value, &self.assets)?,
            }
        }
        if let Some(editor) = &self.editor {
            for id in editor.elements.keys() {
                require(
                    elements.contains_key(id.as_str()),
                    "Dangling editor element state",
                )?;
            }
            if let Some(reference) = &editor.reference_image {
                require(
                    reference.media_type.starts_with("image/"),
                    "Reference must be an image/still",
                )?;
            }
        }
        Ok(())
    }
    fn validate_tracks(
        &self,
        tracks: &[Track],
        duration: f64,
        elements: &BTreeMap<&str, &Element>,
    ) -> Result<()> {
        let mut seen = BTreeSet::new();
        for track in tracks {
            require(
                seen.insert((&track.element_id, track.property)),
                "Duplicate track for element/property",
            )?;
            let element = elements
                .get(track.element_id.as_str())
                .ok_or_else(|| invalid("Dangling track element"))?;
            let kind = element
                .property_kind(track.property)
                .ok_or_else(|| invalid("Track property is not available on this element"))?;
            let mut previous = None;
            for key in &track.keyframes {
                require(
                    key.time_ms >= 0.0
                        && key.time_ms <= duration
                        && previous.is_none_or(|p| key.time_ms > p),
                    "Keyframes must be unique/increasing and inside segment duration",
                )?;
                previous = Some(key.time_ms);
                property_value(track.property, kind, &key.value, &self.assets)?;
                require(
                    matches!(kind, PropertyKind::Number | PropertyKind::Colour)
                        || matches!(key.easing, Easing::Snap {}),
                    "Discrete keyframes require snap easing",
                )?;
            }
        }
        Ok(())
    }
    /// Pure contract mapping only. Call validate() first. No manifest/export body is generated.
    pub fn gdd_schema(&self) -> Value {
        let image_path = |value: &ScalarValue| match value {
            ScalarValue::Text(hash) if self.assets.contains_key(hash) => {
                json!(format!("assets/{hash}.{}", self.assets[hash].extension))
            }
            _ => serde_json::to_value(value).expect("ScalarValue serializes"),
        };
        let mut properties = serde_json::Map::new();
        let mut required_fields = Vec::new();
        for field in &self.fields {
            let (label, required) = match field {
                Field::Text {
                    label, required, ..
                }
                | Field::Number {
                    label, required, ..
                }
                | Field::Boolean {
                    label, required, ..
                }
                | Field::Colour {
                    label, required, ..
                }
                | Field::Image {
                    label, required, ..
                }
                | Field::Choice {
                    label, required, ..
                }
                | Field::List {
                    label, required, ..
                } => (label, required),
            };
            let mut node = if matches!(field, Field::List { .. }) {
                json!({"type":"array","items":scalar_gdd(&field.spec())})
            } else {
                scalar_gdd(&field.spec())
            };
            node["title"] = json!(label);
            node["default"] = match field.default_value() {
                DataValue::Scalar(value) if matches!(field, Field::Image { .. }) => {
                    image_path(&value)
                }
                DataValue::List(values) if matches!(field.spec(), ScalarSpec::Image {}) => {
                    Value::Array(values.iter().map(image_path).collect())
                }
                value => serde_json::to_value(value).expect("DataValue serializes"),
            };
            properties.insert(field.id().into(), node);
            if *required {
                required_fields.push(field.id());
            }
        }
        json!({"type":"object","properties":properties,"required":required_fields,"additionalProperties":false})
    }
}
fn scalar_gdd(spec: &ScalarSpec) -> Value {
    match spec {
        ScalarSpec::Text { multiline } => {
            json!({"type":"string","gddType":if *multiline { "multi-line" } else { "single-line" }})
        }
        ScalarSpec::Number { min, max } => {
            let mut v = json!({"type":"number"});
            if let Some(n) = min {
                v["minimum"] = json!(n);
            }
            if let Some(n) = max {
                v["maximum"] = json!(n);
            }
            v
        }
        ScalarSpec::Boolean {} => json!({"type":"boolean"}),
        ScalarSpec::Colour {} => {
            json!({"type":"string","gddType":"color-rrggbb","pattern":"^#[0-9a-f]{6}$"})
        }
        ScalarSpec::Image {} => json!({"type":"string","gddType":"file-path/image-path"}),
        ScalarSpec::Choice { choices } => {
            json!({"type":"string","gddType":"select","enum":choices.iter().map(|c| &c.value).collect::<Vec<_>>(),"gddOptions":{"labels":choices.iter().map(|c| (c.value.clone(), json!(c.label))).collect::<serde_json::Map<_,_>>()}})
        }
    }
}
