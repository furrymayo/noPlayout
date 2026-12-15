use crate::channelspec::{ChannelSpec, DEFAULT_LAYERS, FORMATS};
use noplayout_proto::{FillType, MonitorConfig, NdiConfig, NdiLayout, OutputConfig};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub const SCHEMA_VERSION: u64 = 1;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub schema_version: u64,
    pub server: Server,
    pub channels: Vec<Channel>,
    pub hotkeys: Hotkeys,
    pub ui: Ui,
    pub diagnostics: Diagnostics,
    pub rosstalk: RossTalk,
    pub source_connections: Map<String, Value>,
    /// Pinned-link images (ADR 0177 §5). Additive in v1: older documents omit it.
    #[serde(default)]
    pub media: Media,
}
/// LAN image hosts approved on this machine (ADR 0177 §5.1): `host:port`, lower-cased.
/// Approval lives here, per machine, never in a show.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Media {
    #[serde(default)]
    pub lan_image_hosts: Vec<String>,
}
/// At most this many approved hosts.
pub const MAX_LAN_IMAGE_HOSTS: usize = 64;
// Do not derive Debug: neither the document nor a listener step may print access tokens.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Server {
    pub port: u16,
    pub scope: Scope,
    pub access_token: Option<String>,
}
impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("port", &self.port)
            .field("scope", &self.scope)
            .field(
                "access_token",
                &self.access_token.as_ref().map(|_| "[redacted]"),
            )
            .finish()
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    Anyone,
    Lan,
    Localhost,
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub format: VideoFormat,
    pub layers: u32,
    pub web: Web,
    pub ndi: Ndi,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VideoFormat {
    pub width: u32,
    pub height: u32,
    pub rate_num: u32,
    pub rate_den: u32,
}
impl From<noplayout_proto::Format> for VideoFormat {
    fn from(f: noplayout_proto::Format) -> Self {
        Self {
            width: f.width,
            height: f.height,
            rate_num: f.rate_num,
            rate_den: f.rate_den,
        }
    }
}
impl From<VideoFormat> for noplayout_proto::Format {
    fn from(f: VideoFormat) -> Self {
        Self {
            width: f.width,
            height: f.height,
            rate_num: f.rate_num,
            rate_den: f.rate_den,
        }
    }
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Web {
    pub enabled: bool,
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ndi {
    pub enabled: bool,
    pub source_name: Option<String>,
    pub mode: NdiMode,
    pub fill_type: Option<NdiFillType>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NdiMode {
    FillAlpha,
    Separate,
}
impl NdiMode {
    pub fn layout(self) -> NdiLayout {
        match self {
            Self::FillAlpha => NdiLayout::FillAlpha,
            Self::Separate => NdiLayout::FillKey,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NdiFillType {
    Shaped,
    Unshaped,
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hotkeys {
    pub layout: KeyLayout,
    pub bindings: BTreeMap<String, Vec<String>>,
    pub in_edit_mode: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyLayout {
    Standard,
    Numpad,
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ui {
    /// None is automatic (D-056). Additive in v1; older documents omit it.
    #[serde(default)]
    pub preview_monitors: Option<bool>,
    pub clock24h: bool,
    pub ui_scale: f64,
    pub open_last_show: bool,
    pub after_take_select_next: bool,
    pub new_items_live_updates: bool,
    /// The show model's rule (one home, ADR 0117 §5); same camelCase wire names as before.
    pub new_item_take_id: crate::show::AssignmentRule,
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Diagnostics {
    pub log_level: String,
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RossTalk {
    pub enabled: bool,
    pub port: u16,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            server: Server {
                port: crate::DEFAULT_PORT,
                scope: Scope::Anyone,
                access_token: None,
            },
            channels: vec![Channel {
                id: "1".into(),
                name: "Main".into(),
                format: FORMATS[0].1.into(),
                layers: DEFAULT_LAYERS,
                web: Web { enabled: false },
                ndi: Ndi {
                    enabled: true,
                    source_name: None,
                    mode: NdiMode::FillAlpha,
                    fill_type: None,
                },
            }],
            hotkeys: Hotkeys {
                layout: KeyLayout::Standard,
                bindings: ACTIONS
                    .iter()
                    .map(|(action, _, key)| (action.to_string(), vec![key.to_string()]))
                    .collect(),
                in_edit_mode: false,
            },
            ui: Ui {
                preview_monitors: None,
                clock24h: true,
                ui_scale: 1.0,
                open_last_show: true,
                after_take_select_next: false,
                new_items_live_updates: true,
                new_item_take_id: crate::show::AssignmentRule::NextFreeAfterAbove,
            },
            diagnostics: Diagnostics {
                log_level: "info".into(),
            },
            rosstalk: RossTalk {
                enabled: false,
                port: 7788,
            },
            source_connections: Map::new(),
            media: Media::default(),
        }
    }
}
pub const ACTIONS: [(&str, &str, &str); 8] = [
    ("take", "TAKE", "Space"),
    ("takeAndAdvance", "TAKE & ADVANCE", "Shift+Space"),
    ("nextStep", "NEXT STEP", "ArrowRight"),
    ("out", "OUT", "Escape"),
    ("clearAll", "CLEAR ALL", "Shift+Escape"),
    ("selectPrevious", "select previous", "ArrowUp"),
    ("selectNext", "select next", "ArrowDown"),
    ("sendPending", "send pending changes", "Ctrl+Enter"),
];
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FieldError {
    pub path: String,
    pub message: String,
}
pub fn parse_document(value: Value) -> Result<Settings, Vec<FieldError>> {
    let mut errors = Vec::new();
    check_shape(
        &value,
        &serde_json::to_value(Settings::default()).expect("settings serialize"),
        "",
        &mut errors,
    );
    if !errors.is_empty() {
        return Err(errors);
    }
    let doc: Settings = serde_json::from_value(value).map_err(|_| {
        vec![FieldError {
            path: "/".into(),
            message: "Check this setting.".into(),
        }]
    })?;
    errors = validate(&doc);
    if errors.is_empty() {
        Ok(doc)
    } else {
        Err(errors)
    }
}
fn check_shape(value: &Value, template: &Value, path: &str, errors: &mut Vec<FieldError>) {
    if path == "/ui/previewMonitors" {
        if !value.is_null() && !value.is_boolean() {
            errors.push(field(path, "Check this setting."));
        }
        return;
    }
    if path == "/sourceConnections" {
        if !value.is_object() {
            errors.push(field(path, "Check this setting."));
        }
        return;
    }
    if path == "/media/lanImageHosts" {
        match value.as_array() {
            Some(hosts) => {
                for (i, host) in hosts.iter().enumerate() {
                    if !host.is_string() {
                        errors.push(field(&format!("{path}/{i}"), "Check this setting."));
                    }
                }
            }
            None => errors.push(field(path, "Check this setting.")),
        }
        return;
    }
    if path == "/hotkeys/bindings" {
        if let Some(bindings) = value.as_object() {
            for (action, keys) in bindings {
                check_shape(
                    keys,
                    &serde_json::json!(["Space"]),
                    &format!("{path}/{}", pointer_key(action)),
                    errors,
                );
            }
        } else {
            errors.push(field(path, "Check this setting."));
        }
        return;
    }
    let choices: Option<&[&str]> = match path.rsplit('/').next().unwrap_or("") {
        "scope" => Some(&["anyone", "lan", "localhost"]),
        "layout" => Some(&["standard", "numpad"]),
        "mode" => Some(&["fillAlpha", "separate"]),
        "fillType" if !value.is_null() => Some(&["shaped", "unshaped"]),
        "newItemTakeId" => Some(&["nextFreeAfterAbove", "highestPlusOne"]),
        _ => None,
    };
    if let Some(choices) = choices
        && !value.as_str().is_some_and(|s| choices.contains(&s))
    {
        errors.push(field(path, "Check this setting."));
        return;
    }
    if template.is_number() && path != "/ui/uiScale" {
        let max = if path.ends_with("/port") {
            u16::MAX as u64
        } else if path == "/schemaVersion" {
            u64::MAX
        } else {
            u32::MAX as u64
        };
        if !value.as_u64().is_some_and(|n| n <= max) {
            errors.push(field(path, "Check this setting."));
            return;
        }
    }
    match (value, template) {
        (Value::Object(values), Value::Object(fields)) => {
            for (key, v) in values {
                let p = format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"));
                if let Some(t) = fields.get(key) {
                    check_shape(v, t, &p, errors);
                } else {
                    errors.push(field(&p, "Check this setting."));
                }
            }
            for key in fields.keys() {
                // `media` is additive (ADR 0177): a document from before it is complete.
                let additive = path.is_empty() && key == "media";
                if !values.contains_key(key) && !fields[key].is_null() && !additive {
                    errors.push(field(&format!("{path}/{key}"), "Check this setting."));
                }
            }
        }
        (Value::Array(values), Value::Array(t)) => {
            if let Some(t) = t.first() {
                for (i, v) in values.iter().enumerate() {
                    check_shape(v, t, &format!("{path}/{i}"), errors);
                }
            }
        }
        (_, Value::Null) if value.is_null() || value.is_string() => (),
        (Value::String(_), Value::String(_))
        | (Value::Bool(_), Value::Bool(_))
        | (Value::Number(_), Value::Number(_)) => (),
        _ => errors.push(field(path, "Check this setting.")),
    }
}
fn pointer_key(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}
fn field(path: &str, message: &str) -> FieldError {
    FieldError {
        path: if path.is_empty() {
            "/".into()
        } else {
            path.into()
        },
        message: message.into(),
    }
}
/// All rules live here; API and startup run exactly the same validation.
pub fn validate(doc: &Settings) -> Vec<FieldError> {
    use crate::channelspec::{CHANNEL_IDS, MAX_CHANNELS, MAX_LAYERS};
    use std::collections::HashSet;
    let mut errors = Vec::new();
    let mut err = |path: &str, message: &str| errors.push(field(path, message));
    if doc.schema_version != SCHEMA_VERSION {
        err(
            "/schemaVersion",
            "These settings were written by a newer noPlayout.",
        );
    }
    if !(1..=MAX_CHANNELS).contains(&doc.channels.len()) {
        err("/channels", "Choose 1–4 channels.");
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut ndi_names = HashSet::new();
    for (i, c) in doc.channels.iter().enumerate() {
        let p = format!("/channels/{i}");
        if !CHANNEL_IDS.contains(&c.id.as_str()) || !ids.insert(&c.id) {
            err(&format!("{p}/id"), "Choose a different channel.");
        }
        if c.name.trim().is_empty() {
            err(&format!("{p}/name"), "Enter a name.");
        }
        if !names.insert(c.name.trim().to_lowercase()) {
            err(&format!("{p}/name"), "Names must be unique");
        }
        if !FORMATS.iter().any(|(_, f)| *f == c.format.into()) {
            err(&format!("{p}/format"), "Choose a format.");
        }
        if !(1..=MAX_LAYERS).contains(&c.layers) {
            err(&format!("{p}/layers"), "Choose 1–998 layers.");
        }
        if c.web.enabled {
            err(&format!("{p}/web/enabled"), "Check this setting.");
        }
        if c.ndi
            .source_name
            .as_ref()
            .is_some_and(|s| s.trim().is_empty())
        {
            err(&format!("{p}/ndi/sourceName"), "Enter a name.");
        }
        if c.ndi.enabled {
            let name = c
                .ndi
                .source_name
                .as_deref()
                .map(str::trim)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("NOPLAYOUT {}", c.name.trim()));
            let effective = match c.ndi.mode {
                NdiMode::FillAlpha => vec![name],
                NdiMode::Separate => vec![format!("{name} FILL"), format!("{name} KEY")],
            };
            for n in effective {
                if !ndi_names.insert(n.to_lowercase()) {
                    err(
                        &format!("{p}/ndi/sourceName"),
                        "Another channel already uses this name.",
                    );
                }
            }
        }
    }
    if doc.server.port < 1024 {
        err("/server/port", "Choose a port from 1024 to 65535.");
    }
    if doc.rosstalk.port < 1024 {
        err("/rosstalk/port", "Choose a port from 1024 to 65535.");
    }
    if doc.rosstalk.enabled && doc.rosstalk.port == doc.server.port {
        err("/server/port", "Choose another port.");
    }
    if let Some(token) = &doc.server.access_token
        && (!(16..=128).contains(&token.len())
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    {
        err(
            "/server/accessToken",
            "Use 16–128 letters, numbers, underscores or dashes.",
        );
    }
    if !doc.ui.ui_scale.is_finite() || doc.ui.ui_scale <= 0.0 {
        err("/ui/uiScale", "Choose a scale greater than zero.");
    }
    if !["trace", "debug", "info", "warn", "error", "off"]
        .contains(&doc.diagnostics.log_level.as_str())
    {
        err("/diagnostics/logLevel", "Choose a log level.");
    }
    let bound = BTreeMap::from([
        ("Ctrl+Space".to_owned(), "TAKE"),
        ("Ctrl+Shift+Space".to_owned(), "NEXT STEP"),
    ]);
    // Inspect in product action order, not lexical order, so conflict wording names the existing action.
    for (action, label, _) in ACTIONS {
        if let Some(keys) = doc.hotkeys.bindings.get(action) {
            for key in keys {
                let path = format!("/hotkeys/bindings/{action}");
                if !canonical_key(key) {
                    err(&path, "Choose a key.");
                    continue;
                }
                let base = key.rsplit('+').next().unwrap_or("");
                if base.starts_with("Digit")
                    || base
                        .strip_prefix("Numpad")
                        .is_some_and(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_digit())
                    || ["NumpadEnter", "Backspace"].contains(&base)
                    || key == "Enter"
                {
                    err(&path, "This key is used for Take ID entry.");
                }
                let previous = bound.get(key).copied().or_else(|| {
                    ACTIONS.iter().find_map(|(other, other_label, _)| {
                        (*other != action
                            && doc
                                .hotkeys
                                .bindings
                                .get(*other)
                                .is_some_and(|keys| keys.contains(key)))
                        .then_some(*other_label)
                    })
                });
                if let Some(previous) = previous {
                    err(
                        &path,
                        &format!("{} is already {previous}", key_display(key)),
                    );
                }
                let _ = label;
            }
        }
    }
    for action in doc.hotkeys.bindings.keys() {
        if !ACTIONS.iter().any(|(a, _, _)| a == action) {
            err(&format!("/hotkeys/bindings/{action}"), "Choose an action.");
        }
    }
    if doc.media.lan_image_hosts.len() > MAX_LAN_IMAGE_HOSTS {
        err(
            "/media/lanImageHosts",
            crate::playout::wording::media::LAN_HOSTS_TOO_MANY,
        );
    }
    let mut hosts = HashSet::new();
    for (i, host) in doc.media.lan_image_hosts.iter().enumerate() {
        // Stored normalised (lower-cased `host:port`), so a stored entry parses to itself; a
        // repeat in any case is a duplicate.
        let normalised =
            crate::media::address::parse_lan_host(host).as_deref() == Some(host.as_str());
        let duplicate = !hosts.insert(host.to_ascii_lowercase());
        if !normalised || duplicate {
            err(
                &format!("/media/lanImageHosts/{i}"),
                if duplicate {
                    crate::playout::wording::media::LAN_HOST_DUPLICATE
                } else {
                    crate::playout::wording::media::LAN_HOST_INVALID
                },
            );
        }
    }
    errors
}
fn key_display(key: &str) -> &str {
    match key {
        "ArrowRight" => "→",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        key => key,
    }
}
fn canonical_key(key: &str) -> bool {
    let mut tail = key;
    for modifier in ["Ctrl+", "Shift+", "Alt+", "Meta+"] {
        if let Some(t) = tail.strip_prefix(modifier) {
            tail = t;
        }
    }
    if tail.contains('+') {
        return false;
    }
    if let Some(n) = tail.strip_prefix('F').and_then(|s| s.parse::<u8>().ok()) {
        return (1..=24).contains(&n) && tail == format!("F{n}");
    }
    if let Some(s) = tail.strip_prefix("Key") {
        return s.len() == 1 && s.as_bytes()[0].is_ascii_uppercase();
    }
    if let Some(s) = tail
        .strip_prefix("Digit")
        .or_else(|| tail.strip_prefix("Numpad"))
        && s.len() == 1
        && s.as_bytes()[0].is_ascii_digit()
    {
        return true;
    }
    [
        "Space",
        "Escape",
        "Enter",
        "NumpadEnter",
        "Backspace",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
        "Tab",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "Insert",
        "Delete",
        "NumpadAdd",
        "NumpadSubtract",
        "NumpadMultiply",
        "NumpadDivide",
        "NumpadDecimal",
        "Backquote",
        "Minus",
        "Equal",
        "BracketLeft",
        "BracketRight",
        "Backslash",
        "Semicolon",
        "Quote",
        "Comma",
        "Period",
        "Slash",
        "Pause",
        "ScrollLock",
        "NumLock",
        "CapsLock",
        "ContextMenu",
        "PrintScreen",
    ]
    .contains(&tail)
}
/// The only document → engine mapping (ADR 0108).
pub fn to_channel_specs(doc: &Settings) -> Vec<ChannelSpec> {
    doc.channels
        .iter()
        .map(|c| ChannelSpec {
            id: c.id.clone(),
            name: c.name.trim().into(),
            format: c.format.into(),
            layers: c.layers,
            output: OutputConfig {
                monitor: MonitorConfig::default(),
                ndi: c.ndi.enabled.then(|| NdiConfig {
                    name: c
                        .ndi
                        .source_name
                        .as_deref()
                        .map(str::trim)
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("NOPLAYOUT {}", c.name.trim())),
                    layout: c.ndi.mode.layout(),
                    fill_type: c
                        .ndi
                        .fill_type
                        .map(|f| match f {
                            NdiFillType::Shaped => FillType::Shaped,
                            NdiFillType::Unshaped => FillType::Unshaped,
                        })
                        .unwrap_or_else(|| c.ndi.mode.layout().default_fill_type()),
                }),
            },
        })
        .collect()
}
