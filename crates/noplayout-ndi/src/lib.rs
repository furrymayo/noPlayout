//! NDI for the output process (E-007, E-010, E-011, E-040): a small trait surface the output
//! process is written against ([`NdiApi`], [`Runtime`], [`Sender`]), its grafton-ndi 3.0.0
//! implementation ([`Grafton`]), runtime detection with the searched locations and the
//! OS-specific install link (M2-D4), and a minimal receiver for the receiver-side oracle
//! ([`GraftonRuntime::find_source`], [`Receiver`]).
//!
//! The NDI runtime is detected at run time and never bundled; no NDI SDK file is ever
//! committed to this repository (D-003, D-004). Nothing here fakes NDI: the `fake` feature's
//! [`fake`] module exists so the output process's lanes can be tested without a runtime, and
//! says so.
//!
//! Trait shape (ADR 0082): the output process owns one `Box<dyn Sender>` per plane on that
//! plane's own thread (M2-D3) and hands it owned [`Frame`]s; `submit` returns the displaced
//! frame for reuse, exactly grafton's `submit_video` contract, so the fake and the real sender
//! behave alike where the output process can see it.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

pub use grafton_ndi::RuntimeOptions;
/// A discovered source ([`GraftonRuntime::find_source`] → [`GraftonRuntime::receiver`]), so the
/// receiver-side oracle can hold one without depending on grafton-ndi itself.
pub use grafton_ndi::Source;

#[cfg(feature = "fake")]
pub mod fake;

/// Where the operator gets the runtime for this OS (M2-D4, PLAN §2.10.1). The header's Linux
/// redist URL is empty, so Linux points at the SDK download.
pub const INSTALL_URL: &str = if cfg!(target_os = "windows") {
    "https://ndi.link/NDIRedistV6"
} else if cfg!(target_os = "macos") {
    "https://ndi.link/NDIRedistV6Apple"
} else {
    "https://ndi.video/for-developers/ndi-sdk/download/"
};

/// Where the vendor's runtime installer puts the library and grafton's default search does
/// not look (ADR 0083): the macOS NDI Runtime installs `/usr/local/lib/libndi.dylib`, which
/// `@rpath/libndi.dylib` never resolves to. Windows sets `NDI_RUNTIME_DIR_V6` itself and Linux
/// installs into the loader's own search path, so neither needs an entry.
pub const INSTALL_LOCATIONS: &[&str] = if cfg!(target_os = "macos") {
    &["/usr/local/lib/libndi.dylib"]
} else {
    &[]
};

/// The one-line reason the UI shows beside a red NDI output when the runtime is missing
/// (M2-D5: `error` + detail "NDI Runtime not installed").
pub const RUNTIME_MISSING_DETAIL: &str = "NDI Runtime not installed";

/// The runtime could not be loaded (M2-D4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeMissing {
    /// Every location tried, in search order, from grafton's `LoadFailure`.
    pub searched: Vec<String>,
    /// One line for the operator.
    pub detail: String,
    pub install_url: &'static str,
}

impl fmt::Display for RuntimeMissing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} (searched {}; install from {})",
            self.detail,
            self.searched.join(", "),
            self.install_url
        )
    }
}

impl std::error::Error for RuntimeMissing {}

/// Errors from a loaded runtime (sender creation, submit, polling).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NdiError {
    #[error("NDI frame rate {num}/{den} is not valid")]
    InvalidRate { num: u32, den: u32 },
    #[error("NDI sender {name:?} could not be created: {why}")]
    CreateSender { name: String, why: String },
    #[error("NDI frame refused: {0}")]
    Frame(String),
    #[error("NDI SDK: {0}")]
    Sdk(String),
}

/// Pixel format of a [`Frame`] on the wire (M2-D1, E-010): BGRA for Fill+Alpha, BGRX for
/// FILL and KEY.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Bgra,
    Bgrx,
}

impl PixelFormat {
    /// The SDK FourCC, as a receiver reports it.
    pub fn fourcc(self) -> u32 {
        grafton_ndi::FourCc::from(self.grafton()).raw()
    }

    fn grafton(self) -> grafton_ndi::PixelFormat {
        match self {
            PixelFormat::Bgra => grafton_ndi::PixelFormat::Bgra,
            PixelFormat::Bgrx => grafton_ndi::PixelFormat::Bgrx,
        }
    }

    pub fn from_fourcc(fourcc: u32) -> Option<Self> {
        let f = grafton_ndi::PixelFormat::try_from(grafton_ndi::FourCc::from_raw(fourcc)).ok()?;
        match f {
            grafton_ndi::PixelFormat::Bgra => Some(PixelFormat::Bgra),
            grafton_ndi::PixelFormat::Bgrx => Some(PixelFormat::Bgrx),
            _ => None,
        }
    }
}

/// How a sender is created (PLAN §2.10.1): the source name, the channel's rate (checked once
/// here), and the frame geometry its frames carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderConfig {
    pub name: String,
    pub rate_num: u32,
    pub rate_den: u32,
}

/// An owned video frame the output process fills and hands to a [`Sender`]. Tightly packed,
/// 4 bytes per pixel. `metadata` is the per-frame XML (`<noplayout k=… inc=… paint=…/>`,
/// [`metadata_xml`]); `timecode_100ns` is `tc(k)`, never the SDK's synthesizer (E-010).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub rate_num: u32,
    pub rate_den: u32,
    pub timecode_100ns: i64,
    pub metadata: String,
    pub data: Vec<u8>,
}

impl Frame {
    /// A zero-filled frame for `width`×`height` in `format`; the sender sets timecode and
    /// metadata per submit.
    pub fn new(width: u32, height: u32, format: PixelFormat, cfg: &SenderConfig) -> Self {
        Frame {
            width,
            height,
            format,
            rate_num: cfg.rate_num,
            rate_den: cfg.rate_den,
            timecode_100ns: 0,
            metadata: String::new(),
            data: vec![0u8; width as usize * height as usize * 4],
        }
    }

    /// Fits `width`×`height` without reallocating its pixel buffer.
    pub fn fits(&self, width: u32, height: u32, format: PixelFormat) -> bool {
        self.width == width && self.height == height && self.format == format
    }
}

/// The per-frame diagnostic metadata (PLAN §2.10.1). Acceptance never trusts it (§5.5).
pub fn metadata_xml(k: u64, inc: u64, paint_seq: u64) -> String {
    format!("<noplayout k=\"{k}\" inc=\"{inc}\" paint=\"{paint_seq}\"/>")
}

/// Parse [`metadata_xml`]'s output back: `(k, inc, paint)`. `None` for anything else.
pub fn parse_metadata(xml: &str) -> Option<(u64, u64, u64)> {
    let body = xml.trim().strip_prefix("<noplayout ")?.strip_suffix("/>")?;
    let mut k = None;
    let mut inc = None;
    let mut paint = None;
    for attr in body.split_whitespace() {
        let (name, value) = attr.split_once('=')?;
        let value = value
            .strip_prefix('"')?
            .strip_suffix('"')?
            .parse::<u64>()
            .ok()?;
        match name {
            "k" => k = Some(value),
            "inc" => inc = Some(value),
            "paint" => paint = Some(value),
            _ => return None,
        }
    }
    Some((k?, inc?, paint?))
}

/// What the output process needs from NDI: detection, then a running runtime.
pub trait NdiApi: Send + Sync {
    /// Run runtime detection now. Repeatable: a failed load is never cached (M2-D4, grafton's
    /// `Selection::get_or_try_load`), so "Check again" is this call again.
    fn detect(&self) -> Result<Box<dyn Runtime>, RuntimeMissing>;
}

/// A loaded, started runtime.
pub trait Runtime: Send + Sync {
    /// The runtime's own version string, verbatim (M2-D4).
    fn version(&self) -> String;
    /// A sender with `clock_video(false)` (E-010); the rate is checked here.
    fn create_sender(&self, cfg: &SenderConfig) -> Result<Box<dyn Sender>, NdiError>;
}

/// One NDI source. Only its owning thread touches it (M2-D3).
pub trait Sender: Send {
    /// Asynchronous submit of an owned frame; returns the frame it displaces (the previous
    /// submit's, now released by the SDK) for reuse. The call may block under SDK
    /// backpressure (PLAN §5.4), which is why each sender has its own thread.
    fn submit(&mut self, frame: Frame) -> Result<Option<Frame>, NdiError>;
    /// Drain the SDK and return the last frame it held.
    fn reclaim(&mut self) -> Option<Frame>;
    /// Receivers connected right now (`NDIlib_send_get_no_connections`, no wait).
    fn connection_count(&self) -> Result<u32, NdiError>;
}

/// The grafton-ndi 3.0.0 implementation of [`NdiApi`] (ADR 0007).
#[derive(Debug, Clone, Default)]
pub struct Grafton {
    options: RuntimeOptions,
}

impl Grafton {
    /// Detect with grafton's documented search (executable dir, `NDI_RUNTIME_DIR_V6`, the
    /// platform search).
    pub fn new() -> Self {
        Self::default()
    }

    /// Detect with explicit options (tests: a bad explicit `library_path` fails without
    /// touching the real search).
    pub fn with_options(options: RuntimeOptions) -> Self {
        Grafton { options }
    }

    /// Test facility (ADR 0112 §4): `NOPLAYOUT_NDI_LIBRARY=<path>` makes THIS process detect
    /// the runtime at that explicit path only. An explicit path never falls back to grafton's
    /// search or [`INSTALL_LOCATIONS`] (ADR 0083), so a path that does not exist gives the
    /// process the same "runtime missing" (`searched` list, detail, install link, Check again
    /// re-running detection and staying missing) as a machine without the runtime, while the
    /// host's real runtime is never uninstalled, moved or renamed. The output process reads it
    /// at start (the engine and the app pass their environment to their children); the oracle
    /// does not. Operators never need it.
    pub const ENV_LIBRARY: &'static str = "NOPLAYOUT_NDI_LIBRARY";

    /// [`Grafton::new`], unless [`Self::ENV_LIBRARY`] is set and non-empty: then the explicit
    /// library path it names.
    pub fn from_env() -> Self {
        Self::from_library(std::env::var_os(Self::ENV_LIBRARY))
    }

    /// [`Grafton::from_env`] on a given value (`None` or empty → the default search).
    pub fn from_library(path: Option<std::ffi::OsString>) -> Self {
        match path.filter(|p| !p.is_empty()) {
            Some(p) => Self::with_options(RuntimeOptions::new().library_path(PathBuf::from(p))),
            None => Self::new(),
        }
    }

    /// Whether detection is pinned to an explicit library path (no fallback search).
    pub fn is_explicit(&self) -> bool {
        self.options.configured_library_path().is_some()
    }

    /// Detection returning the concrete runtime (the receiver API lives on it).
    ///
    /// grafton's default search is the executable's directory, `NDI_RUNTIME_DIR_V6` and the
    /// platform loader search (`@rpath/<name>` on macOS), which never reaches
    /// [`INSTALL_LOCATIONS`]; when that search fails and no explicit path was asked for, each
    /// install location is tried as an explicit path and appended to `searched` (ADR 0083).
    pub fn detect_runtime(&self) -> Result<GraftonRuntime, RuntimeMissing> {
        let mut missing = match grafton_ndi::Ndi::with_options(&self.options) {
            Ok(ndi) => return Ok(GraftonRuntime { ndi }),
            Err(e) => runtime_missing(&e),
        };
        if self.options.configured_library_path().is_some() {
            return Err(missing);
        }
        for location in INSTALL_LOCATIONS {
            let path = std::path::Path::new(location);
            let entry = format!("{location} (runtime install location)");
            if !path.is_file() {
                missing.searched.push(entry);
                continue;
            }
            match grafton_ndi::Ndi::with_options(&RuntimeOptions::new().library_path(path)) {
                Ok(ndi) => return Ok(GraftonRuntime { ndi }),
                Err(e) => missing.searched.push(format!("{entry}: {e}")),
            }
        }
        Err(missing)
    }
}

/// Map any failure of `Ndi::with_options` to a [`RuntimeMissing`] for the operator.
fn runtime_missing(e: &grafton_ndi::Error) -> RuntimeMissing {
    let searched = match e {
        grafton_ndi::Error::RuntimeLoadFailed(f) => f
            .attempts()
            .iter()
            .map(|a| format!("{} ({})", a.location().display(), a.origin()))
            .collect(),
        _ => Vec::new(),
    };
    let detail = match e {
        grafton_ndi::Error::RuntimeLoadFailed(_) => RUNTIME_MISSING_DETAIL.to_owned(),
        other => format!("NDI runtime did not start: {other}"),
    };
    RuntimeMissing {
        searched,
        detail,
        install_url: INSTALL_URL,
    }
}

impl NdiApi for Grafton {
    fn detect(&self) -> Result<Box<dyn Runtime>, RuntimeMissing> {
        self.detect_runtime()
            .map(|r| Box::new(r) as Box<dyn Runtime>)
    }
}

/// A started grafton runtime. `Clone` adds a handle; the runtime stays started while any
/// handle, sender or receiver lives.
#[derive(Debug, Clone)]
pub struct GraftonRuntime {
    ndi: grafton_ndi::Ndi,
}

impl GraftonRuntime {
    /// The grafton handle, for code that needs the SDK directly (the oracle harness).
    pub fn ndi(&self) -> &grafton_ndi::Ndi {
        &self.ndi
    }

    /// Wait up to `timeout` for the source a sender named `name` advertises (local sources
    /// included). NDI advertises a sender as `HOST (name)`, so `name` matches a source named
    /// exactly that way on any host, or a source whose full name is `name`.
    pub fn find_source(
        &self,
        name: &str,
        timeout: Duration,
    ) -> Result<Option<grafton_ndi::Source>, NdiError> {
        let finder = grafton_ndi::Finder::new(
            &self.ndi,
            &grafton_ndi::FinderOptions::new().show_local_sources(true),
        )
        .map_err(sdk)?;
        finder
            .find_source(timeout, |s| source_matches(s.name(), name))
            .map_err(sdk)
    }

    /// Every source visible after `timeout` (diagnostics when [`Self::find_source`] fails).
    pub fn list_sources(&self, timeout: Duration) -> Result<Vec<String>, NdiError> {
        let finder = grafton_ndi::Finder::new(
            &self.ndi,
            &grafton_ndi::FinderOptions::new().show_local_sources(true),
        )
        .map_err(sdk)?;
        Ok(finder
            .find_sources(timeout)
            .map_err(sdk)?
            .iter()
            .map(|s| s.name().to_owned())
            .collect())
    }

    /// A receiver on `source` delivering BGRX/BGRA at full bandwidth, video and metadata only.
    pub fn receiver(&self, source: grafton_ndi::Source) -> Result<Receiver, NdiError> {
        let opts = grafton_ndi::ReceiverOptions::new(source)
            .color_format(grafton_ndi::ReceiverColorFormat::BgrxBgra)
            .bandwidth(grafton_ndi::ReceiverBandwidth::Highest)
            .allow_video_fields(false);
        let rx = grafton_ndi::Receiver::new(&self.ndi, &opts).map_err(sdk)?;
        Ok(Receiver { rx })
    }
}

/// `advertised` is `name` itself or `<HOST> (name)`.
pub fn source_matches(advertised: &str, name: &str) -> bool {
    advertised == name
        || advertised
            .strip_suffix(')')
            .and_then(|s| s.strip_suffix(name))
            .is_some_and(|host| host.ends_with(" ("))
}

fn sdk(e: grafton_ndi::Error) -> NdiError {
    NdiError::Sdk(e.to_string())
}

impl Runtime for GraftonRuntime {
    fn version(&self) -> String {
        self.ndi.info().raw_version().to_owned()
    }

    fn create_sender(&self, cfg: &SenderConfig) -> Result<Box<dyn Sender>, NdiError> {
        let rate = grafton_ndi::FrameRate::new(cfg.rate_num, cfg.rate_den).map_err(|_| {
            NdiError::InvalidRate {
                num: cfg.rate_num,
                den: cfg.rate_den,
            }
        })?;
        let opts = grafton_ndi::SenderOptions::new(cfg.name.clone())
            .clock_video(false)
            .clock_audio(false);
        let sender =
            grafton_ndi::Sender::new(&self.ndi, &opts).map_err(|e| NdiError::CreateSender {
                name: cfg.name.clone(),
                why: e.to_string(),
            })?;
        Ok(Box::new(GraftonSender { sender, rate }))
    }
}

/// One grafton sender. Frames go in and out as owned `VideoFrame`s without copying their
/// pixel allocation (`VideoFrameBuilder::data` adopts the `Vec`, `into_data` returns it).
pub struct GraftonSender {
    sender: grafton_ndi::Sender,
    rate: grafton_ndi::FrameRate,
}

impl fmt::Debug for GraftonSender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraftonSender").finish_non_exhaustive()
    }
}

fn to_video_frame(
    frame: Frame,
    rate: grafton_ndi::FrameRate,
) -> Result<grafton_ndi::VideoFrame, NdiError> {
    let Frame {
        width,
        height,
        format,
        timecode_100ns,
        metadata,
        data,
        ..
    } = frame;
    let mut b = grafton_ndi::VideoFrame::builder()
        .resolution(width, height)
        .pixel_format(format.grafton())
        .frame_rate(rate)
        .scan_type(grafton_ndi::ScanType::Progressive)
        .timecode(grafton_ndi::Timecode::from_ticks(timecode_100ns))
        .data(data);
    if !metadata.is_empty() {
        b = b.metadata(metadata);
    }
    b.build().map_err(|r| NdiError::Frame(r.to_string()))
}

fn from_video_frame(v: grafton_ndi::VideoFrame) -> Frame {
    let (width, height) = (v.width(), v.height());
    let format = match v.pixel_format() {
        grafton_ndi::PixelFormat::Bgrx => PixelFormat::Bgrx,
        _ => PixelFormat::Bgra,
    };
    let rate = v.frame_rate();
    let timecode_100ns = v.timecode().ticks();
    let metadata = v.metadata().unwrap_or_default().to_owned();
    Frame {
        width,
        height,
        format,
        rate_num: rate.numerator(),
        rate_den: rate.denominator(),
        timecode_100ns,
        metadata,
        data: v.into_data(),
    }
}

impl Sender for GraftonSender {
    fn submit(&mut self, frame: Frame) -> Result<Option<Frame>, NdiError> {
        let v = to_video_frame(frame, self.rate)?;
        match self.sender.submit_video(v) {
            Ok(displaced) => Ok(displaced.map(from_video_frame)),
            Err(rejected) => Err(NdiError::Frame(rejected.to_string())),
        }
    }

    fn reclaim(&mut self) -> Option<Frame> {
        self.sender.reclaim_video().map(from_video_frame)
    }

    fn connection_count(&self) -> Result<u32, NdiError> {
        self.sender.connection_count().map_err(sdk)
    }
}

/// A received video frame, copied out of the SDK: packed rows, `stride = width * 4`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedFrame {
    pub width: u32,
    pub height: u32,
    pub fourcc: u32,
    pub rate_num: u32,
    pub rate_den: u32,
    pub timecode_100ns: i64,
    pub metadata: Option<String>,
    pub data: Vec<u8>,
}

/// A minimal receiver for the receiver-side oracle (PLAN §5.5, §7 M2 task 7).
pub struct Receiver {
    rx: grafton_ndi::Receiver,
}

impl fmt::Debug for Receiver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Receiver").finish_non_exhaustive()
    }
}

impl Receiver {
    /// Wait up to `timeout` for the next video frame.
    pub fn capture_video(&self, timeout: Duration) -> Result<Option<ReceivedFrame>, NdiError> {
        let Some(v) = self.rx.capture_video_ref(timeout).map_err(sdk)? else {
            return Ok(None);
        };
        let rate = v.frame_rate();
        let owned = v.to_owned();
        Ok(Some(ReceivedFrame {
            width: owned.width(),
            height: owned.height(),
            fourcc: grafton_ndi::FourCc::from(owned.pixel_format()).raw(),
            rate_num: rate.numerator(),
            rate_den: rate.denominator(),
            timecode_100ns: owned.timecode().ticks(),
            metadata: owned.metadata().map(str::to_owned),
            data: owned.into_data(),
        }))
    }

    /// Whether the SDK reports a connection to the source.
    pub fn is_connected(&self) -> bool {
        self.rx.is_connected()
    }

    /// The grafton receiver, for the oracle harness.
    pub fn inner(&self) -> &grafton_ndi::Receiver {
        &self.rx
    }
}

/// The line a runtime-needing test prints when it returns early (PLAN §7 M2 task 7).
pub fn skipped_line(m: &RuntimeMissing) -> String {
    format!(
        "skipped: NDI runtime not found (searched {})",
        m.searched.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_round_trips() {
        let xml = metadata_xml(42, 7, 9001);
        assert_eq!(xml, "<noplayout k=\"42\" inc=\"7\" paint=\"9001\"/>");
        assert_eq!(parse_metadata(&xml), Some((42, 7, 9001)));
        assert_eq!(parse_metadata("<other k=\"1\"/>"), None);
        assert_eq!(parse_metadata("<noplayout k=\"1\"/>"), None);
    }

    #[test]
    fn install_url_is_the_os_specific_one() {
        if cfg!(target_os = "macos") {
            assert_eq!(INSTALL_URL, "https://ndi.link/NDIRedistV6Apple");
        } else if cfg!(target_os = "windows") {
            assert_eq!(INSTALL_URL, "https://ndi.link/NDIRedistV6");
        } else {
            assert!(INSTALL_URL.starts_with("https://ndi.video/"));
        }
    }

    #[test]
    fn advertised_source_names_match_the_sender_name() {
        assert!(source_matches(
            "STUDIO-1 (NOPLAYOUT Main)",
            "NOPLAYOUT Main"
        ));
        assert!(source_matches("NOPLAYOUT Main", "NOPLAYOUT Main"));
        assert!(source_matches("A (B (C))", "B (C)"));
        assert!(!source_matches(
            "STUDIO-1 (NOPLAYOUT Main FILL)",
            "NOPLAYOUT Main"
        ));
        assert!(!source_matches("STUDIO-1 (NOPLAYOUT Main)", "Main"));
        assert!(!source_matches("(NOPLAYOUT Main)", "NOPLAYOUT Main"));
    }

    #[test]
    fn fourcc_round_trips() {
        for f in [PixelFormat::Bgra, PixelFormat::Bgrx] {
            assert_eq!(PixelFormat::from_fourcc(f.fourcc()), Some(f));
        }
        assert_eq!(PixelFormat::from_fourcc(0), None);
    }

    /// M2-D4: a failed load is retryable in the running process. An explicit path that does
    /// not exist fails without touching the real search; the second attempt runs detection
    /// again and reports the same searched list (a cached failure would not).
    #[test]
    fn a_failed_load_can_be_retried_and_reports_the_same_searched_list() {
        let bad = std::env::temp_dir().join(format!(
            "noplayout-ndi-missing-{}/libndi-not-here.dylib",
            std::process::id()
        ));
        let api = Grafton::with_options(RuntimeOptions::new().library_path(&bad));
        let first = api.detect().err().expect("a missing explicit path fails");
        let second = api
            .detect()
            .err()
            .expect("and fails again, not a cached result");
        assert_eq!(first, second);
        assert_eq!(first.install_url, INSTALL_URL);
        // Either grafton searched (one explicit attempt) or the process already selected a
        // runtime (another test in this binary) and refused the conflicting path.
        if first.searched.is_empty() {
            assert!(
                first.detail.contains("Conflicting") || first.detail.contains("conflict"),
                "{first}"
            );
        } else {
            assert_eq!(first.searched.len(), 1, "{first}");
            assert!(
                first.searched[0].contains("libndi-not-here"),
                "{}",
                first.searched[0]
            );
            assert_eq!(first.detail, RUNTIME_MISSING_DETAIL);
        }
    }

    /// ADR 0112 §4: `NOPLAYOUT_NDI_LIBRARY` at a path that does not exist makes this process
    /// see the runtime as missing, with the path in `searched` and the install link, and a
    /// second detection ("Check again") reports the same, without touching the real search.
    /// Unset or empty leaves the default search.
    #[test]
    fn missing_runtime_facility_from_env_value() {
        assert!(!Grafton::from_library(None).is_explicit());
        assert!(!Grafton::from_library(Some(std::ffi::OsString::new())).is_explicit());
        let bad = std::env::temp_dir().join(format!(
            "noplayout-ndi-facility-{}/libndi-not-here.dylib",
            std::process::id()
        ));
        let api = Grafton::from_library(Some(bad.clone().into_os_string()));
        assert!(api.is_explicit());
        let first = api
            .detect()
            .err()
            .expect("a missing explicit path is missing");
        let again = api
            .detect()
            .err()
            .expect("Check again: still missing, no crash");
        assert_eq!(first, again);
        assert_eq!(first.install_url, INSTALL_URL);
        // As in the retry test: either grafton tried the one explicit path, or another test in
        // this binary already selected a runtime and grafton refused the conflicting path.
        if first.searched.is_empty() {
            assert!(
                first.detail.contains("Conflicting") || first.detail.contains("conflict"),
                "{first}"
            );
        } else {
            assert_eq!(first.searched.len(), 1, "{first}");
            assert!(
                first.searched[0].contains("libndi-not-here"),
                "{}",
                first.searched[0]
            );
            assert_eq!(first.detail, RUNTIME_MISSING_DETAIL);
            // Never the install locations: an explicit path does not fall back (ADR 0083).
            for location in INSTALL_LOCATIONS {
                assert!(
                    !first.searched.iter().any(|s| s.contains(location)),
                    "{first}"
                );
            }
        }
    }

    /// Detection with the default search either finds a runtime (and reports a non-empty
    /// version) or lists the locations it tried.
    #[test]
    fn default_detection_reports_version_or_searched_locations() {
        match Grafton::new().detect() {
            Ok(rt) => {
                let v = rt.version();
                assert!(!v.is_empty());
                println!("NDI runtime {v}");
            }
            Err(m) => {
                println!("{}", skipped_line(&m));
                assert!(!m.searched.is_empty(), "{m}");
                assert_eq!(m.detail, RUNTIME_MISSING_DETAIL);
                // The runtime's file name differs per OS: libndi.{dylib,so} on macOS/Linux,
                // Processing.NDI.Lib.x64.dll on Windows (CI run 46513173552).
                let runtime_file = if cfg!(windows) {
                    "Processing.NDI.Lib"
                } else {
                    "libndi"
                };
                assert!(
                    m.searched.iter().any(|s| s.contains(runtime_file)),
                    "{:?}",
                    m.searched
                );
                for location in INSTALL_LOCATIONS {
                    assert!(
                        m.searched.iter().any(|s| s.starts_with(location)),
                        "{location} is listed as searched: {:?}",
                        m.searched
                    );
                }
            }
        }
    }

    #[test]
    fn frame_round_trips_through_grafton_without_copying() {
        let cfg = SenderConfig {
            name: "t".into(),
            rate_num: 60000,
            rate_den: 1001,
        };
        let mut f = Frame::new(64, 32, PixelFormat::Bgrx, &cfg);
        f.timecode_100ns = 123_456;
        f.metadata = metadata_xml(1, 2, 3);
        f.data[5] = 77;
        let rate = grafton_ndi::FrameRate::new(60000, 1001).unwrap();
        let sent = f.clone();
        let ptr = sent.data.as_ptr();
        let v = to_video_frame(sent, rate).unwrap();
        let back = from_video_frame(v);
        assert_eq!(back, f);
        assert_eq!(
            back.data.as_ptr(),
            ptr,
            "the pixel allocation is adopted, not copied"
        );
        // A frame with no metadata stays without.
        f.metadata.clear();
        let back = from_video_frame(to_video_frame(f.clone(), rate).unwrap());
        assert_eq!(back.metadata, "");
    }
}
