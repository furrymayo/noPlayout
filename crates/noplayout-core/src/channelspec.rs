//! What the engine runs for one channel (M4, ADR 0108): the shared description that the
//! settings store (PLAN §2.11) produces and the channel manager consumes. It carries engine
//! terms only (`Format`, `OutputConfig`); the settings document's JSON shape lives in
//! `settings` and maps onto this type.
//!
//! Channel ids are slot strings `"1"`…`"4"` (ADR 0108 §1): the OGraf Server API's `rendererId`,
//! the `/ws/host/<id>` and `/ws/monitor/<id>/…` routes and RossTalk framebuffers
//! (framebuffer `n` = channel `n + 1`) all use them. Names are display text only.

use noplayout_proto::{Format, NdiLayout, OutputConfig};

/// Most channels one engine runs (UI.md §1.2 "up to 4"; D-041 plans 2 on the 8 GB mini).
pub const MAX_CHANNELS: usize = 4;

/// Default layer count per channel (PLAN §2.6 `layers=10`).
pub const DEFAULT_LAYERS: u32 = 10;

/// Highest layer count a channel may have. Layer 999 stays reserved for the test pattern
/// (`testpattern::LAYER`), so rundown items never target it.
pub const MAX_LAYERS: u32 = 998;

/// The slot ids, in order. A new channel takes the lowest id not in use (ADR 0108 §1).
pub const CHANNEL_IDS: [&str; MAX_CHANNELS] = ["1", "2", "3", "4"];

/// The eight formats the product offers (UI.md §1.1, IDEA §4; D-015 Q4), wizard order.
pub const FORMATS: [(&str, Format); 8] = [
    ("1080p59.94", fmt(1920, 1080, 60000, 1001)),
    ("1080p50", fmt(1920, 1080, 50, 1)),
    ("1080p29.97", fmt(1920, 1080, 30000, 1001)),
    ("1080p25", fmt(1920, 1080, 25, 1)),
    ("720p59.94", fmt(1280, 720, 60000, 1001)),
    ("720p50", fmt(1280, 720, 50, 1)),
    ("2160p29.97", fmt(3840, 2160, 30000, 1001)),
    ("2160p25", fmt(3840, 2160, 25, 1)),
];

const fn fmt(width: u32, height: u32, rate_num: u32, rate_den: u32) -> Format {
    Format {
        width,
        height,
        rate_num,
        rate_den,
    }
}

/// The product label of a format (`"1080p59.94"`), or `None` if it isn't one of [`FORMATS`].
pub fn format_label(f: &Format) -> Option<&'static str> {
    FORMATS.iter().find(|(_, g)| g == f).map(|(l, _)| *l)
}

/// One channel as the engine runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelSpec {
    /// Slot id, `"1"`…`"4"`.
    pub id: String,
    /// Display name ("Main", "Video Board"); unique among channels (case-insensitive).
    pub name: String,
    pub format: Format,
    /// Layers `1..=layers` are usable by rundown items and the OGraf Server API.
    pub layers: u32,
    /// NDI and monitor settings sent to the channel's output process.
    pub output: OutputConfig,
}

/// How a change between two specs of the same channel must be carried out (PLAN §2.11 plan
/// step, UI.md §4 restart confirm).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelChange {
    /// Nothing the engine runs changes (identical, or only the display name).
    None,
    /// The output process takes a new `ConfigureOutput` (NDI on/off, source name, fill type);
    /// renderers and graphics are untouched.
    ReconfigureOutput,
    /// Format, layer count or NDI mode changed: the channel's output process and renderers
    /// restart and graphics come back through the cold path (§2.13.3). Needs the operator's
    /// confirmation when graphics are on air.
    Restart,
}

impl ChannelSpec {
    /// Classify the change from `self` (running) to `new` (candidate) for the same id.
    pub fn change_to(&self, new: &ChannelSpec) -> ChannelChange {
        // Turning NDI on or off is not a mode change; switching a running sender set between
        // Fill + Alpha and Separate Fill & Key is.
        let layout_change =
            matches!((self.ndi_layout(), new.ndi_layout()), (Some(a), Some(b)) if a != b);
        if self.format != new.format || self.layers != new.layers || layout_change {
            return ChannelChange::Restart;
        }
        if self.output != new.output {
            ChannelChange::ReconfigureOutput
        } else {
            ChannelChange::None
        }
    }

    /// The NDI layout, if NDI output is on.
    pub fn ndi_layout(&self) -> Option<NdiLayout> {
        self.output.ndi.as_ref().map(|n| n.layout)
    }
}

/// The lowest slot id not in `used`, or `None` when all four are taken.
pub fn next_free_id<'a>(used: impl IntoIterator<Item = &'a str>) -> Option<&'static str> {
    let used: Vec<&str> = used.into_iter().collect();
    CHANNEL_IDS.into_iter().find(|id| !used.contains(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use noplayout_proto::{FillType, MonitorConfig, NdiConfig};

    fn spec(layout: Option<NdiLayout>) -> ChannelSpec {
        ChannelSpec {
            id: "1".into(),
            name: "Main".into(),
            format: FORMATS[0].1,
            layers: DEFAULT_LAYERS,
            output: OutputConfig {
                ndi: layout.map(|layout| NdiConfig {
                    name: "NOPLAYOUT Main".into(),
                    layout,
                    fill_type: layout.default_fill_type(),
                }),
                monitor: MonitorConfig::default(),
            },
        }
    }

    #[test]
    fn rename_only_is_no_change() {
        let a = spec(Some(NdiLayout::FillAlpha));
        let mut b = a.clone();
        b.name = "Video Board".into();
        assert_eq!(a.change_to(&b), ChannelChange::None);
    }

    #[test]
    fn source_name_fill_type_and_ndi_on_off_reconfigure_the_output() {
        let a = spec(Some(NdiLayout::FillAlpha));
        let mut b = a.clone();
        b.output.ndi.as_mut().unwrap().name = "NOPLAYOUT Other".into();
        assert_eq!(a.change_to(&b), ChannelChange::ReconfigureOutput);
        let mut c = a.clone();
        c.output.ndi.as_mut().unwrap().fill_type = FillType::Shaped;
        assert_eq!(a.change_to(&c), ChannelChange::ReconfigureOutput);
        assert_eq!(a.change_to(&spec(None)), ChannelChange::ReconfigureOutput);
        assert_eq!(spec(None).change_to(&a), ChannelChange::ReconfigureOutput);
    }

    #[test]
    fn format_layers_and_ndi_mode_restart_the_channel() {
        let a = spec(Some(NdiLayout::FillAlpha));
        let mut b = a.clone();
        b.format = FORMATS[1].1;
        assert_eq!(a.change_to(&b), ChannelChange::Restart);
        let mut c = a.clone();
        c.layers = 12;
        assert_eq!(a.change_to(&c), ChannelChange::Restart);
        assert_eq!(
            a.change_to(&spec(Some(NdiLayout::FillKey))),
            ChannelChange::Restart
        );
    }

    #[test]
    fn ids_and_formats() {
        assert_eq!(next_free_id(["1", "3"]), Some("2"));
        assert_eq!(next_free_id(CHANNEL_IDS), None);
        assert_eq!(format_label(&Format::HD1080P5994), Some("1080p59.94"));
        assert_eq!(format_label(&fmt(1920, 1080, 24, 1)), None);
    }
}
