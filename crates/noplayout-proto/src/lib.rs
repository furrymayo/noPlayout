//! Control-socket messages between the engine and its child processes (PLAN §4.1, §4.2).
//!
//! Wire format: every message is a `u32` little-endian body length followed by a postcard body,
//! at most [`MAX_FRAME`] bytes. The first message on a fresh connection is always the child's
//! [`Up::Hello`]; a [`Hello`] whose `proto` differs from [`PROTO_VERSION`] is a hard error
//! (a mixed install), reported with a plain message.
//!
//! v4 (M2) adds `ConfigureOutput`/`NdiCheckAgain`, NDI sender stats and the monitor socket
//! ([`MonitorUp`]/[`MonitorDown`]). v6 (M4, ADR 0124) adds the preview browser's messages:
//! `RendererConfig::preview_url`, `Down::OpenPreview`/`ClosePreview` and the `Event::Preview*`
//! variants; `MonitorSource::Preview` gains a publisher. Postcard is positional, so even an
//! appended field is a new wire shape: the number is bumped so a mixed install (an older
//! renderer with this engine) fails at `Hello` with the plain mismatch error, never as a decode
//! error later.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::{Read, Write};

/// Control protocol version. Bump on any incompatible change to the types below.
pub const PROTO_VERSION: u32 = 6;

/// Largest accepted frame body (1 MiB, PLAN §4.1).
pub const MAX_FRAME: usize = 1024 * 1024;

/// Environment variable carrying the local-socket name a child connects to.
pub const ENV_IPC_NAME: &str = "NOPLAYOUT_IPC_NAME";
/// Environment variable carrying the per-launch token a child echoes in its `Hello`.
pub const ENV_IPC_TOKEN: &str = "NOPLAYOUT_IPC_TOKEN";
/// Environment variable carrying the name of the child's second, monitor-only local socket
/// (PLAN §4.1, E-013). Absent: the child sends no monitor frames.
pub const ENV_MONITOR_NAME: &str = "NOPLAYOUT_MONITOR_NAME";
/// Monitor credits a fresh monitor connection starts with (PLAN §4.1: 2 credits, newest wins).
pub const MONITOR_CREDITS: u32 = 2;

/// Map a control-socket name (as carried in [`ENV_IPC_NAME`]) to an `interprocess` local-socket
/// name. Engine and children both go through here so they always agree: a named pipe on
/// Windows, an abstract-namespace socket on Linux, a socket file in the temp directory on macOS.
pub fn socket_name(name: &str) -> std::io::Result<interprocess::local_socket::Name<'_>> {
    use interprocess::local_socket::{GenericNamespaced, ToNsName};
    name.to_ns_name::<GenericNamespaced>()
}

/// Messages from the engine to a child process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Down {
    /// Heartbeat; the child answers with `Up::Pong { seq }`.
    Ping { seq: u64 },
    /// Close everything and exit with status 0.
    Shutdown,
    /// Fault injection K3 (dev `ctl hang`, S7a): block the program page's main thread for `ms`.
    HangPage { ms: u32 },
    /// Fault injection K4 (dev `ctl hang-ui`, S7a): block the renderer's CEF UI thread for `ms`.
    HangUi { ms: u32 },
    /// Renderer: what to paint and where (sent once, after `Hello`).
    Configure(RendererConfig),
    /// Renderer: active (full rate) or standby (every 6th slot / 10 fps), §2.4. Sent at promotion.
    Role { active: bool },
    /// Output: read paints from this renderer incarnation's ring from now on (§2.4a, §2.13).
    Activate {
        ring: String,
        inc: u64,
        mode: DriveMode,
    },
    /// Output: NDI senders and monitor tap (PLAN §4.2 `Configure`). Sent after `Hello` and again
    /// whenever the settings change; idempotent. A changed `ndi` replaces the senders.
    ConfigureOutput(OutputConfig),
    /// Output: run NDI runtime detection again ("Check again", PLAN §2.10.1). Answered with
    /// `Event::NdiRuntime`; senders start if the runtime is now found.
    NdiCheckAgain,
    /// Renderer (standby only, ADR 0124): open the preview browser on the `preview_url` its
    /// `Configure` carried. The engine sends it once the standby's program page is `Synced`.
    /// Ignored (with a log line) by a renderer configured without a preview URL. Answered with
    /// `Event::PreviewLoaded` or `Event::PreviewFailed`.
    OpenPreview,
    /// Renderer: close the preview browser (sent before `Role{active}` at a warm promotion,
    /// ADR 0124 §3). Idempotent. Answered with `Event::PreviewClosed`.
    ClosePreview,
    /// Editor-role renderer only (ADR 0145, 0156 §10): open the editor browser at the lease's
    /// page. Program and standby renderers refuse it (`Event::EditorFailed`), the output
    /// process ignores it like every renderer-only message.
    OpenEditor(EditorConfig),
    /// Editor-role renderer: close the editor browser; `Event::EditorClosed` follows.
    CloseEditor,
    /// Editor-role renderer: the paint cap for the open editor browser (ADR 0145 §4): 10 while
    /// editing or scrubbing, 30 during segment playback, 0 while the Edit view is hidden
    /// (nothing is painted or relayed until the next cap).
    EditorCap { fps: u8 },
    /// Editor-role renderer: capture the next paint losslessly (ADR 0145 §9). The answer is
    /// `Event::EditorCaptured` or `Event::EditorCaptureFailed` with the same `request`.
    CaptureEditor { request: u64 },
}

/// Everything the editor-role renderer needs to open its editor browser (ADR 0145 §3, §8, §11;
/// ADR 0156 §10). Additive to the protocol: appended after every existing `Down` variant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorConfig {
    /// Editor page URL on the engine (`/host/editor.html?session=<leaseId>`).
    pub url: String,
    /// The document's full format raster (never a smaller surrogate, 0145 §3).
    pub width: u32,
    pub height: u32,
    /// Page identity handed to the page by script injection after load, never in the URL
    /// (E-046): the lease's incarnation and single-use registration token.
    pub page_inc: u64,
    pub page_token: String,
    /// Initial paint cap, as `Down::EditorCap`.
    pub cap_fps: u8,
    /// The display relay's JPEG size and quality (the editor's own monitor socket).
    pub monitor: MonitorConfig,
}

/// Output process settings the engine owns (PLAN §2.10.1, §4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputConfig {
    /// `None`: NDI output off for this channel.
    pub ndi: Option<NdiConfig>,
    pub monitor: MonitorConfig,
}

/// One channel's NDI output (PLAN §2.10.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NdiConfig {
    /// Source name, e.g. `NOPLAYOUT Main`; Separate Fill & Key appends ` FILL` / ` KEY`.
    pub name: String,
    pub layout: NdiLayout,
    pub fill_type: FillType,
}

impl NdiConfig {
    /// The NDI senders this config opens, in lane order.
    pub fn senders(&self) -> Vec<(String, SenderKind)> {
        match self.layout {
            NdiLayout::FillAlpha => vec![(self.name.clone(), SenderKind::FillAlpha)],
            NdiLayout::FillKey => vec![
                (format!("{} FILL", self.name), SenderKind::Fill),
                (format!("{} KEY", self.name), SenderKind::Key),
            ],
        }
    }
}

/// Key and fill mode (PLAN §2.10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NdiLayout {
    /// One BGRA source with key.
    FillAlpha,
    /// Two BGRX sources, `… FILL` and `… KEY`.
    FillKey,
}

impl NdiLayout {
    /// Default fill type for this layout (D-010): Unshaped for Fill + Alpha, Shaped for
    /// Separate Fill & Key.
    pub fn default_fill_type(self) -> FillType {
        match self {
            NdiLayout::FillAlpha => FillType::Unshaped,
            NdiLayout::FillKey => FillType::Shaped,
        }
    }
}

/// Fill colour encoding (PLAN §2.10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillType {
    /// Premultiplied: RGB as CEF painted it.
    Shaped,
    /// Straight: RGB un-premultiplied.
    Unshaped,
}

/// What one NDI sender carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SenderKind {
    FillAlpha,
    Fill,
    Key,
}

/// Monitor tap settings (PLAN §4.2, E-013).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorConfig {
    pub width: u32,
    pub height: u32,
    /// JPEG quality, 1–100.
    pub quality: u8,
    /// Tap every n-th output slot (4 at 59.94 → about 15 fps).
    pub every_n: u32,
}

impl Default for MonitorConfig {
    fn default() -> Self {
        MonitorConfig {
            width: 480,
            height: 270,
            quality: 80,
            every_n: 4,
        }
    }
}

/// Video format of a channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Format {
    pub width: u32,
    pub height: u32,
    pub rate_num: u32,
    pub rate_den: u32,
}

impl Format {
    pub const HD1080P5994: Format = Format {
        width: 1920,
        height: 1080,
        rate_num: 60000,
        rate_den: 1001,
    };

    pub const UHD2160P5994: Format = Format {
        width: 3840,
        height: 2160,
        rate_num: 60000,
        rate_den: 1001,
    };

    /// Dev/harness override of the channel rate: `50` or `60000/1001`. A bad value is reported
    /// as a warning and ignored (the rate stays 59.94), as it always was.
    pub const ENV_RATE: &'static str = "NOPLAYOUT_RATE";
    /// Dev/harness override of the channel geometry (ADR 0111): unset or empty is 1920×1080;
    /// `1920x1080` or `3840x2160` (trimmed, lowercase `x`) is accepted; anything else is an
    /// error, never a silent 1080p. The settings store (M4) replaces both knobs for operators.
    pub const ENV_SIZE: &'static str = "NOPLAYOUT_SIZE";
    /// The geometries the eight formats of PLAN §2.10.1 use, as `WxH`.
    pub const SUPPORTED_SIZES: &'static [&'static str] = &["1920x1080", "3840x2160"];

    /// The one parser behind [`Self::ENV_RATE`] and [`Self::ENV_SIZE`] (ADR 0111): the engine,
    /// the output process and any harness resolve the channel format through this function, so
    /// no process can disagree about what a value means. Pure: the caller reads the environment
    /// and logs the returned warnings. Returns the resolved format and the warnings (rate junk);
    /// an unsupported size is an error the caller must refuse to start on.
    pub fn with_overrides(
        rate: Option<&str>,
        size: Option<&str>,
    ) -> Result<(Format, Vec<String>), FormatOverrideError> {
        let mut f = Format::HD1080P5994;
        let mut warnings = Vec::new();
        if let Some(size) = size.map(str::trim).filter(|s| !s.is_empty()) {
            (f.width, f.height) =
                parse_supported_size(size).ok_or_else(|| FormatOverrideError::UnsupportedSize {
                    var: Self::ENV_SIZE,
                    value: size.to_owned(),
                })?;
        }
        if let Some(v) = rate {
            let v = v.trim();
            let (n, d) = v.split_once('/').unwrap_or((v, "1"));
            match (n.parse::<u32>(), d.parse::<u32>()) {
                (Ok(n), Ok(d)) if n > 0 && d > 0 => (f.rate_num, f.rate_den) = (n, d),
                _ => warnings.push(format!(
                    "ignoring a bad {}={v:?} (use 50 or 60000/1001); rate stays {}/{}",
                    Self::ENV_RATE,
                    f.rate_num,
                    f.rate_den
                )),
            }
        }
        Ok((f, warnings))
    }
}

/// `WxH` for one of [`Format::SUPPORTED_SIZES`], exactly (lowercase `x`, no padding).
fn parse_supported_size(s: &str) -> Option<(u32, u32)> {
    if !Format::SUPPORTED_SIZES.contains(&s) {
        return None;
    }
    let (w, h) = s.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// Why a format override was refused (ADR 0111). Only the size can be refused: a bad rate is a
/// warning, as before.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormatOverrideError {
    #[error("{var}={value:?} is not a supported size: use 1920x1080 or 3840x2160")]
    UnsupportedSize { var: &'static str, value: String },
}

/// How the renderer is paced (PLAN §5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriveMode {
    /// External begin-frame at `T_k − lead`.
    A,
    /// Free-running at `ceil(fps)`.
    B,
}

/// Everything a renderer needs to open its program page (PLAN §2.4, §2.14).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RendererConfig {
    pub format: Format,
    pub mode: DriveMode,
    /// The output process's epoch (machine-wide monotonic ns), for mode A deadlines.
    pub epoch_mono_ns: u64,
    /// Mode A: begin-frame lead before `T_k`, ns (one frame to start; S1 tunes it).
    pub lead_ns: u64,
    /// Program page URL on the engine (`/host/renderer.html?channel=…&role=program`).
    pub url: String,
    /// Page identity handed to the page by script injection after load, never in the URL
    /// (E-046): the page's incarnation and single-use registration token.
    pub page_inc: u64,
    pub page_token: String,
    /// Paint ring object name; the engine has recorded it in its registry already.
    pub ring: String,
    pub active: bool,
    /// Preview page URL (`/out/<ch>/preview` on the engine's private renderer origin, PLAN
    /// §4.2 `pages{preview_url?}`). `Some` only for a renderer configured as the standby: the
    /// preview browser lives in the standby slot alone (§2.3, ADR 0124). The renderer opens it
    /// on [`Down::OpenPreview`], never on `Configure` itself. Protocol 6 (ADR 0124 §4).
    #[serde(default)]
    pub preview_url: Option<String>,
}

/// Renderer events the engine acts on (PLAN §2.4, §2.13.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// The program page finished loading (main frame), with its HTTP status.
    PageLoaded {
        http_status: i32,
    },
    /// CEF's render process for the program page died (failure kind K2).
    PageTerminated {
        status: String,
    },
    /// A console message from the program page (conformance asserts zero errors).
    Console {
        error: bool,
        text: String,
    },
    /// The renderer could not do what `Configure` asked (ring, browser); it stays up.
    ConfigureFailed {
        why: String,
    },
    /// Output: the active ring could not be opened.
    ActivateFailed {
        ring: String,
        why: String,
    },
    /// Output, K2g (E-057): a paint probe has been outstanding 250 ms with no newer paint.
    PaintStall {
        inc: u64,
        probe_seq: u64,
    },
    /// Output, K5 (§5.4): a plane's `submit` has been in flight 250 ms (slow) or 2 s (stuck).
    SenderStall {
        plane: String,
        in_flight_ms: u64,
    },
    SenderStuck {
        plane: String,
        in_flight_ms: u64,
    },
    /// Output: once a second.
    OutputStats(OutputStats),
    /// Output: `--frames N` slots dumped; the dump is complete and closed.
    DumpComplete {
        frames: u64,
    },
    /// Output: result of NDI runtime detection, at start, after `ConfigureOutput` and after
    /// `NdiCheckAgain` (PLAN §2.10.1).
    NdiRuntime(NdiRuntime),
    /// Configure-path acknowledgement, after sender creation/drop. The echoed config binds
    /// the result to the request, not a queued startup acknowledgement (ADR 0120).
    OutputConfigured {
        config: OutputConfig,
        ok: bool,
        why: Option<String>,
    },
    /// Renderer (standby, ADR 0124): the preview page's main frame finished loading.
    PreviewLoaded {
        http_status: i32,
    },
    /// Renderer: CEF's render process for the preview page died. Not a failure kind (the
    /// preview is not on air); the engine asks for a new one.
    PreviewTerminated {
        status: String,
    },
    /// Renderer: `OpenPreview` could not be carried out (no URL configured, CEF refused).
    PreviewFailed {
        why: String,
    },
    /// Renderer: the preview browser is closed (after `ClosePreview` or `Role{active}`).
    PreviewClosed,
    /// Editor-role renderer: the editor page's main frame finished loading (ADR 0156 §10).
    EditorLoaded {
        http_status: i32,
    },
    /// Editor-role renderer: the editor browser's render process is gone.
    EditorTerminated {
        status: String,
    },
    /// `OpenEditor` was refused or could not be carried out: a program or standby renderer
    /// received it, the browser did not open, or this build has no editor browser.
    EditorFailed {
        why: String,
    },
    /// Editor-role renderer: the editor browser is closed (after `CloseEditor`).
    EditorClosed,
    /// Editor-role renderer: `CaptureEditor { request }` succeeded. The PNG is a temporary
    /// artifact at `path` under the renderer's cache directory (0145 §9: bytes never travel in
    /// a control message); `sha256` is its byte hash, `width`×`height` its raster.
    EditorCaptured {
        request: u64,
        width: u32,
        height: u32,
        path: String,
        sha256: String,
    },
    /// Editor-role renderer: `CaptureEditor { request }` failed (timeout, no browser, encode).
    EditorCaptureFailed {
        request: u64,
        why: String,
    },
    /// Editor-only D13: metadata for the JPEG with exactly this monitor `k`/frame sequence.
    EditorFrame {
        frame: EditorPaint,
    },
    /// Cumulative unmatched editor-frame pairs; never a program timing/recovery counter.
    EditorFramesDropped {
        total: u64,
    },
    /// Editor-only provenance from the original host Load timestamp. Appended; the
    /// accepted D13 EditorFrame and all previous variant encodings remain unchanged.
    EditorFrameBound {
        frame: EditorPaint,
        load_id: String,
        command_seq: u64,
    },
}

/// One editor rAF observation paired with that BeginFrame's OSR paint. Decimal page time is
/// represented by its IEEE-754 bits so the control enum retains its existing Eq wire shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorPaint {
    pub frame_seq: u64,
    pub document_hash: String,
    pub draft_hash: String,
    pub segment_id: String,
    pub time_ms_bits: u64,
    pub paused: bool,
    pub looping: bool,
    pub width: u32,
    pub height: u32,
}

/// NDI runtime detection result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NdiRuntime {
    /// Loaded; `version` is the runtime's own version string.
    Found { version: String },
    /// Not loadable: every location tried, a one-line reason and the OS-specific install link.
    Missing {
        searched: Vec<String>,
        detail: String,
        install_url: String,
    },
}

/// Output-side counters (§5.3, §5.4). Each is cumulative since the output process started.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputStats {
    pub slots: u64,
    /// Slots that resent the previous snapshot (no newer paint).
    pub held: u64,
    /// Ready paints freed unread because a newer one was taken.
    pub superseded: u64,
    /// Slots dropped because the pacer woke after `T_k + period/2`.
    pub slots_skipped: u64,
    pub submit_blocked: u64,
    pub pair_partial: u64,
    pub ring_overwrites: u64,
    /// Pacer wake-up lateness, µs: worst since start.
    pub late_max_us: u64,
    pub last_paint_seq: u64,
    pub active_inc: u64,
    /// One entry per NDI sender, in lane order; empty when NDI is off or not running.
    pub ndi: Vec<NdiSenderStats>,
    /// Monitor frames sent, and dropped for want of a credit (S3).
    pub monitor_sent: u64,
    pub monitor_dropped: u64,
}

/// One NDI sender's state (Health block, PLAN §2.10.1, UI.md §6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NdiSenderStats {
    pub name: String,
    pub kind: SenderKind,
    pub state: SenderState,
    /// `connection_count()`, polled at most once a second.
    pub receivers: u32,
    /// Frames handed to the SDK.
    pub submitted: u64,
    pub detail: Option<String>,
}

/// Sender light (UI.md §1.4, §6): green sending, amber waiting, red error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SenderState {
    /// Sending, at least one receiver.
    Sending,
    /// Sending, no receiver connected.
    Waiting,
    /// K5: a submit in flight ≥ 250 ms.
    Slow,
    /// Not sending (runtime missing, name refused, …); `detail` says why.
    Error,
}

/// Messages from a child to the engine on the monitor socket (PLAN §4.1, E-013).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MonitorUp {
    /// First message: same proto and token as the control `Hello`.
    Hello {
        proto: u32,
        token: String,
        source: MonitorSource,
    },
    /// One JPEG; spends one credit.
    Frame(MonitorFrame),
}

/// Messages from the engine to a child on the monitor socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MonitorDown {
    /// Return `n` credits.
    Credit { n: u32 },
}

/// Which monitor a frame feeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MonitorSource {
    /// From the output process: what actually goes to air.
    Program,
    /// From the standby renderer's preview browser.
    Preview,
}

/// A downscaled, checkerboard-composited JPEG of one output slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorFrame {
    /// Output slot index `k` (program) or paint sequence (preview).
    pub k: u64,
    pub width: u32,
    pub height: u32,
    pub jpeg: Vec<u8>,
}

/// Messages from a child process to the engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Up {
    /// First message on every connection.
    Hello(Hello),
    /// Heartbeat answer.
    Pong(Pong),
    /// Something happened the engine should know about now, not at the next heartbeat.
    Event(Event),
}

/// The first message a child sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hello {
    /// `noplayout-output`: fixes the channel clock epoch.
    Output(OutputHello),
    /// `noplayout-renderer`: reports the CEF it runs.
    Renderer(RendererHello),
}

impl Hello {
    /// Protocol version the child speaks.
    pub fn proto(&self) -> u32 {
        match self {
            Hello::Output(h) => h.proto,
            Hello::Renderer(h) => h.proto,
        }
    }

    /// Per-launch token the child received in [`ENV_IPC_TOKEN`].
    pub fn token(&self) -> &str {
        match self {
            Hello::Output(h) => &h.token,
            Hello::Renderer(h) => &h.token,
        }
    }

    /// Check protocol version and token; the error text is shown to the operator as is.
    pub fn check(&self, expected_token: &str) -> Result<(), HelloError> {
        if self.proto() != PROTO_VERSION {
            return Err(HelloError::ProtoMismatch {
                theirs: self.proto(),
                ours: PROTO_VERSION,
            });
        }
        if self.token() != expected_token {
            return Err(HelloError::BadToken);
        }
        Ok(())
    }
}

/// Why a `Hello` was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HelloError {
    #[error(
        "a noPlayout process speaks control protocol {theirs}, this engine speaks {ours}: \
         the installation is mixed, reinstall noPlayout"
    )]
    ProtoMismatch { theirs: u32, ours: u32 },
    #[error("a process connected with the wrong launch token and was refused")]
    BadToken,
}

/// The output process's channel clock epoch (PLAN §4.2, §5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Epoch {
    /// Machine-wide monotonic clock at the epoch, ns (`noplayout_frames::clock::mono_ns`), so
    /// renderers compute the same `T_k`.
    pub mono_ns: u64,
    /// UTC at the epoch in 100 ns units since the Unix epoch (NDI timecode units).
    pub utc_100ns: i64,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputHello {
    pub proto: u32,
    /// `noplayout-output` package version.
    pub version: String,
    pub pid: u32,
    pub token: String,
    pub epoch: Epoch,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RendererHello {
    pub proto: u32,
    /// `noplayout-renderer` package version.
    pub renderer_version: String,
    /// CEF version, e.g. `156.0.31`.
    pub cef_version: String,
    /// Chromium version CEF is built on, e.g. `156.0.8078.100`.
    pub chromium_version: String,
    pub pid: u32,
    pub token: String,
}

/// What a secret field prints as in any `Debug` output (ADR 0112): the engine logs every child's
/// `Hello` with `?hello` and every unexpected message with `?other`, and those lines land in the
/// published engine logs. The token's presence is shown, its value never.
pub const REDACTED: &str = "<redacted>";

impl fmt::Debug for OutputHello {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutputHello")
            .field("proto", &self.proto)
            .field("version", &self.version)
            .field("pid", &self.pid)
            .field("token", &REDACTED)
            .field("epoch", &self.epoch)
            .finish()
    }
}

impl fmt::Debug for RendererHello {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RendererHello")
            .field("proto", &self.proto)
            .field("renderer_version", &self.renderer_version)
            .field("cef_version", &self.cef_version)
            .field("chromium_version", &self.chromium_version)
            .field("pid", &self.pid)
            .field("token", &REDACTED)
            .finish()
    }
}

impl fmt::Debug for MonitorUp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MonitorUp::Hello {
                proto,
                token: _,
                source,
            } => f
                .debug_struct("Hello")
                .field("proto", proto)
                .field("token", &REDACTED)
                .field("source", source)
                .finish(),
            MonitorUp::Frame(frame) => f.debug_tuple("Frame").field(frame).finish(),
        }
    }
}

impl fmt::Debug for RendererConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RendererConfig")
            .field("format", &self.format)
            .field("mode", &self.mode)
            .field("epoch_mono_ns", &self.epoch_mono_ns)
            .field("lead_ns", &self.lead_ns)
            .field("url", &self.url)
            .field("page_inc", &self.page_inc)
            .field("page_token", &REDACTED)
            .field("ring", &self.ring)
            .field("active", &self.active)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pong {
    pub seq: u64,
    /// Renderer: paints received from CEF so far. Output: always 0 in M0.
    pub last_paint_seq: u64,
    /// Renderer (K4, §2.13.1): the CEF UI thread's latency, µs. The ipc thread answers every
    /// `Ping` itself and posts a task to the UI thread with it; this is the larger of the last
    /// task's queue-to-run time and the age of a task still waiting. Output: 0.
    pub ui_latency_us: u64,
}

/// Framing and decoding errors.
#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("control socket I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("control frame of {0} bytes exceeds the 1 MiB limit")]
    TooLarge(usize),
    #[error("control frame could not be decoded: {0}")]
    Decode(#[from] postcard::Error),
}

/// Encode `msg` as one frame: `u32` LE length + postcard body.
pub fn encode_frame<T: Serialize>(msg: &T) -> Result<Vec<u8>, FrameError> {
    let body = postcard::to_stdvec(msg)?;
    if body.len() > MAX_FRAME {
        return Err(FrameError::TooLarge(body.len()));
    }
    let len = u32::try_from(body.len()).map_err(|_| FrameError::TooLarge(body.len()))?;
    let mut out = Vec::with_capacity(4 + body.len());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// Parse a frame length prefix, enforcing [`MAX_FRAME`].
pub fn frame_len(prefix: [u8; 4]) -> Result<usize, FrameError> {
    let len = u32::from_le_bytes(prefix) as usize;
    if len > MAX_FRAME {
        return Err(FrameError::TooLarge(len));
    }
    Ok(len)
}

/// Decode a frame body (without its length prefix).
pub fn decode_body<T: for<'de> Deserialize<'de>>(body: &[u8]) -> Result<T, FrameError> {
    Ok(postcard::from_bytes(body)?)
}

/// Write one frame to a blocking stream and flush it.
pub fn write_frame<W: Write, T: Serialize>(w: &mut W, msg: &T) -> Result<(), FrameError> {
    let frame = encode_frame(msg)?;
    w.write_all(&frame)?;
    w.flush()?;
    Ok(())
}

/// Read one frame from a blocking stream.
pub fn read_frame<R: Read, T: for<'de> Deserialize<'de>>(r: &mut R) -> Result<T, FrameError> {
    let mut prefix = [0u8; 4];
    r.read_exact(&mut prefix)?;
    let len = frame_len(prefix)?;
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    decode_body(&body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn renderer_hello() -> Hello {
        Hello::Renderer(RendererHello {
            proto: PROTO_VERSION,
            renderer_version: "0.0.1".into(),
            cef_version: "156.0.31".into(),
            chromium_version: "156.0.8078.100".into(),
            pid: 4242,
            token: "t0k3n".into(),
        })
    }

    fn output_hello() -> Hello {
        Hello::Output(OutputHello {
            proto: PROTO_VERSION,
            version: "0.0.1".into(),
            pid: 7,
            token: "t0k3n".into(),
            epoch: Epoch {
                mono_ns: 123_456_789,
                utc_100ns: 17_957_798_440_000_000,
            },
        })
    }

    fn round_trip<T>(msg: &T) -> T
    where
        T: Serialize + for<'de> Deserialize<'de>,
    {
        let mut buf = Vec::new();
        write_frame(&mut buf, msg).unwrap();
        let len = u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize;
        assert_eq!(len, buf.len() - 4, "length prefix covers exactly the body");
        read_frame(&mut Cursor::new(buf)).unwrap()
    }

    #[test]
    fn output_configured_ack_round_trips_with_its_config() {
        for why in [None, Some("the name is in use".to_owned())] {
            let msg = Up::Event(Event::OutputConfigured {
                config: OutputConfig {
                    ndi: None,
                    monitor: MonitorConfig::default(),
                },
                ok: why.is_none(),
                why,
            });
            assert_eq!(round_trip(&msg), msg);
        }
        assert_eq!(PROTO_VERSION, 6);
    }

    fn renderer_config(preview_url: Option<String>) -> RendererConfig {
        RendererConfig {
            format: Format::HD1080P5994,
            mode: DriveMode::A,
            epoch_mono_ns: 1,
            lead_ns: 2,
            url: "http://127.0.0.1:1/host/renderer.html?channel=1&role=program".into(),
            page_inc: 3,
            page_token: "t".into(),
            ring: "np-1-3".into(),
            active: false,
            preview_url,
        }
    }

    /// ADR 0124 §4: every preview message round trips, and the protocol number is 6: postcard
    /// is positional, so the previous `RendererConfig` shape (M2's field list, below) and this
    /// one are different wire shapes; an older renderer must be refused at `Hello`, not fail on
    /// a `Configure` it cannot decode.
    #[test]
    fn preview_messages_round_trip_and_the_protocol_is_6() {
        for down in [Down::OpenPreview, Down::ClosePreview] {
            assert_eq!(round_trip(&down), down);
        }
        for ev in [
            Event::PreviewLoaded { http_status: 200 },
            Event::PreviewTerminated {
                status: "Crashed (code 1)".into(),
            },
            Event::PreviewFailed {
                why: "no preview URL".into(),
            },
            Event::PreviewClosed,
        ] {
            let up = Up::Event(ev);
            assert_eq!(round_trip(&up), up);
        }
        let with = Down::Configure(renderer_config(Some(
            "http://127.0.0.1:1/out/1/preview".into(),
        )));
        assert_eq!(round_trip(&with), with);
        let without = Down::Configure(renderer_config(None));
        assert_eq!(round_trip(&without), without);

        // The M2 shape of `RendererConfig`, field for field, without `preview_url`.
        #[derive(Debug, PartialEq, Serialize)]
        struct OldRendererConfig {
            format: Format,
            mode: DriveMode,
            epoch_mono_ns: u64,
            lead_ns: u64,
            url: String,
            page_inc: u64,
            page_token: String,
            ring: String,
            active: bool,
        }
        // The previous shape's bytes do not decode as this one (the trailing field is missing):
        // the reason the version carries this change.
        let old = OldRendererConfig {
            format: Format::HD1080P5994,
            mode: DriveMode::A,
            epoch_mono_ns: 1,
            lead_ns: 2,
            url: "u".into(),
            page_inc: 3,
            page_token: "t".into(),
            ring: "np-1-3".into(),
            active: false,
        };
        let body = postcard::to_stdvec(&old).unwrap();
        assert!(postcard::from_bytes::<RendererConfig>(&body).is_err());
        assert_eq!(PROTO_VERSION, 6, "ADR 0124 §4");
        let mut stale = renderer_hello();
        if let Hello::Renderer(h) = &mut stale {
            h.proto = 5;
        }
        let err = stale.check("t0k3n").unwrap_err();
        assert!(matches!(
            err,
            HelloError::ProtoMismatch { theirs: 5, ours: 6 }
        ));
        assert!(err.to_string().contains("reinstall noPlayout"), "{err}");
    }

    #[test]
    fn hello_round_trips() {
        for hello in [renderer_hello(), output_hello()] {
            let up = Up::Hello(hello);
            assert_eq!(round_trip(&up), up);
        }
    }

    #[test]
    fn ping_pong_shutdown_round_trip() {
        for down in [
            Down::Ping { seq: 0 },
            Down::Ping { seq: u64::MAX },
            Down::Shutdown,
        ] {
            assert_eq!(round_trip(&down), down);
        }
        let pong = Up::Pong(Pong {
            seq: 99,
            last_paint_seq: 3,
            ui_latency_us: 120_000,
        });
        assert_eq!(round_trip(&pong), pong);
    }

    /// franky round 4 Q2 (a): the editor variants are additive and `PROTO_VERSION` stays 6, on
    /// the condition that the encoding of every variant that existed before them is pinned.
    /// Postcard writes a variant's index as a varint followed by its fields, so appending
    /// variants cannot move an existing one; this test makes that a checked fact, byte for byte,
    /// for every `Down`, `Event`, `Up`, `MonitorUp`, `MonitorDown` and `MonitorSource` variant of
    /// protocol 6. A change to any of these bytes is a protocol change: bump `PROTO_VERSION`.
    #[test]
    fn protocol_6_encodings_are_pinned_byte_for_byte() {
        fn body<T: Serialize>(msg: &T) -> Vec<u8> {
            postcard::to_stdvec(msg).unwrap()
        }
        let cfg = renderer_config(Some("p".into()));
        let cfg_body = body(&cfg);
        let down = |msg: Down, want: &[u8]| assert_eq!(body(&msg), want, "{msg:?}");
        down(Down::Ping { seq: 300 }, &[0, 0xAC, 0x02]);
        down(Down::Shutdown, &[1]);
        down(Down::HangPage { ms: 5 }, &[2, 5]);
        down(Down::HangUi { ms: 5 }, &[3, 5]);
        down(
            Down::Configure(cfg.clone()),
            &[&[4][..], &cfg_body].concat(),
        );
        down(Down::Role { active: true }, &[5, 1]);
        down(
            Down::Activate {
                ring: "r".into(),
                inc: 2,
                mode: DriveMode::B,
            },
            &[6, 1, b'r', 2, 1],
        );
        let out = OutputConfig {
            ndi: None,
            monitor: MonitorConfig::default(),
        };
        down(
            Down::ConfigureOutput(out.clone()),
            &[&[7][..], &body(&out)].concat(),
        );
        down(Down::NdiCheckAgain, &[8]);
        down(Down::OpenPreview, &[9]);
        down(Down::ClosePreview, &[10]);
        // The structs the variants carry, field for field.
        let url = b"http://127.0.0.1:1/host/renderer.html?channel=1&role=program";
        assert_eq!(
            cfg_body,
            [
                // Format { 1920, 1080, 60000, 1001 }
                &[0x80, 0x0F, 0xB8, 0x08, 0xE0, 0xD4, 0x03, 0xE9, 0x07][..],
                &[0],    // DriveMode::A
                &[1, 2], // epoch_mono_ns, lead_ns
                &[url.len() as u8],
                url,
                &[3],       // page_inc
                &[1, b't'], // page_token
                &[6, b'n', b'p', b'-', b'1', b'-', b'3'],
                &[0],          // active
                &[1, 1, b'p']  // preview_url: Some("p")
            ]
            .concat()
        );
        assert_eq!(body(&out), [0, 0xE0, 0x03, 0x8E, 0x02, 80, 4]);

        let event = |ev: Event, want: &[u8]| {
            assert_eq!(
                body(&Up::Event(ev.clone())),
                [&[2][..], want].concat(),
                "{ev:?}"
            );
        };
        event(Event::PageLoaded { http_status: 200 }, &[0, 0x90, 0x03]);
        event(Event::PageTerminated { status: "s".into() }, &[1, 1, b's']);
        event(
            Event::Console {
                error: true,
                text: "x".into(),
            },
            &[2, 1, 1, b'x'],
        );
        event(Event::ConfigureFailed { why: "w".into() }, &[3, 1, b'w']);
        event(
            Event::ActivateFailed {
                ring: "r".into(),
                why: "w".into(),
            },
            &[4, 1, b'r', 1, b'w'],
        );
        event(
            Event::PaintStall {
                inc: 1,
                probe_seq: 2,
            },
            &[5, 1, 2],
        );
        event(
            Event::SenderStall {
                plane: "p".into(),
                in_flight_ms: 250,
            },
            &[6, 1, b'p', 0xFA, 0x01],
        );
        event(
            Event::SenderStuck {
                plane: "p".into(),
                in_flight_ms: 2000,
            },
            &[7, 1, b'p', 0xD0, 0x0F],
        );
        event(
            Event::OutputStats(OutputStats::default()),
            &[8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        );
        event(Event::DumpComplete { frames: 1 }, &[9, 1]);
        event(
            Event::NdiRuntime(NdiRuntime::Found {
                version: "v".into(),
            }),
            &[10, 0, 1, b'v'],
        );
        event(
            Event::OutputConfigured {
                config: out.clone(),
                ok: true,
                why: None,
            },
            &[&[11][..], &body(&out), &[1, 0]].concat(),
        );
        event(Event::PreviewLoaded { http_status: 200 }, &[12, 0x90, 0x03]);
        event(
            Event::PreviewTerminated { status: "s".into() },
            &[13, 1, b's'],
        );
        event(Event::PreviewFailed { why: "w".into() }, &[14, 1, b'w']);
        event(Event::PreviewClosed, &[15]);

        assert_eq!(body(&Up::Hello(renderer_hello()))[..2], [0, 1]);
        assert_eq!(body(&Up::Hello(output_hello()))[..2], [0, 0]);
        assert_eq!(
            body(&Up::Pong(Pong {
                seq: 1,
                last_paint_seq: 2,
                ui_latency_us: 3,
            })),
            [1, 1, 2, 3]
        );
        assert_eq!(
            body(&MonitorUp::Hello {
                proto: PROTO_VERSION,
                token: "t".into(),
                source: MonitorSource::Preview,
            }),
            [0, 6, 1, b't', 1]
        );
        assert_eq!(
            body(&MonitorUp::Frame(MonitorFrame {
                k: 9,
                width: 1,
                height: 1,
                jpeg: vec![0xFF],
            })),
            [1, 9, 1, 1, 1, 0xFF]
        );
        assert_eq!(body(&MonitorDown::Credit { n: 4 }), [0, 4]);
        assert_eq!(body(&MonitorSource::Program), [0]);
        assert_eq!(PROTO_VERSION, 6, "franky round 4 Q2 (a): unchanged");
    }

    /// The editor variants (ADR 0156 §10) round trip and sit after every protocol-6 variant.
    #[test]
    fn editor_messages_round_trip_after_the_existing_variants() {
        let cfg = EditorConfig {
            url: "http://127.0.0.1:1/host/editor.html?session=l".into(),
            width: 1920,
            height: 1080,
            page_inc: 1,
            page_token: "t".into(),
            cap_fps: 10,
            monitor: MonitorConfig::default(),
        };
        for down in [
            Down::OpenEditor(cfg),
            Down::CloseEditor,
            Down::EditorCap { fps: 30 },
            Down::CaptureEditor { request: 7 },
        ] {
            assert_eq!(round_trip(&down), down);
        }
        assert_eq!(postcard::to_stdvec(&Down::CloseEditor).unwrap(), [12]);
        for ev in [
            Event::EditorLoaded { http_status: 200 },
            Event::EditorTerminated {
                status: "Crashed".into(),
            },
            Event::EditorFailed {
                why: "program renderer".into(),
            },
            Event::EditorClosed,
            Event::EditorCaptured {
                request: 7,
                width: 1920,
                height: 1080,
                path: "/tmp/c.png".into(),
                sha256: "ab".into(),
            },
            Event::EditorCaptureFailed {
                request: 7,
                why: "timeout".into(),
            },
            Event::EditorFrame {
                frame: EditorPaint {
                    frame_seq: 9,
                    document_hash: "a".repeat(64),
                    draft_hash: "b".repeat(64),
                    segment_id: "in".into(),
                    time_ms_bits: 250.0_f64.to_bits(),
                    paused: true,
                    looping: false,
                    width: 1920,
                    height: 1080,
                },
            },
            Event::EditorFramesDropped { total: 3 },
        ] {
            let up = Up::Event(ev);
            assert_eq!(round_trip(&up), up);
            if let Up::Event(Event::EditorFrame { frame }) = &up {
                let bound = Up::Event(Event::EditorFrameBound {
                    frame: frame.clone(),
                    load_id: "run/42".into(),
                    command_seq: 1,
                });
                assert_eq!(round_trip(&bound), bound);
            }
        }
        assert_eq!(
            postcard::to_stdvec(&Up::Event(Event::EditorClosed)).unwrap(),
            [2, 19]
        );
    }

    #[test]
    fn several_frames_on_one_stream_stay_in_order() {
        let mut buf = Vec::new();
        for seq in 0..5 {
            write_frame(&mut buf, &Down::Ping { seq }).unwrap();
        }
        write_frame(&mut buf, &Down::Shutdown).unwrap();
        let mut cur = Cursor::new(buf);
        for seq in 0..5 {
            assert_eq!(read_frame::<_, Down>(&mut cur).unwrap(), Down::Ping { seq });
        }
        assert_eq!(read_frame::<_, Down>(&mut cur).unwrap(), Down::Shutdown);
        assert!(matches!(
            read_frame::<_, Down>(&mut cur),
            Err(FrameError::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof
        ));
    }

    #[test]
    fn oversized_length_prefix_is_refused_before_allocating() {
        let mut buf = ((MAX_FRAME + 1) as u32).to_le_bytes().to_vec();
        buf.extend_from_slice(&[0; 8]);
        assert!(matches!(
            read_frame::<_, Down>(&mut Cursor::new(buf)),
            Err(FrameError::TooLarge(n)) if n == MAX_FRAME + 1
        ));
    }

    #[test]
    fn garbage_body_is_a_decode_error() {
        let mut buf = 2u32.to_le_bytes().to_vec();
        buf.extend_from_slice(&[0xff, 0xff]);
        assert!(matches!(
            read_frame::<_, Up>(&mut Cursor::new(buf)),
            Err(FrameError::Decode(_))
        ));
    }

    #[test]
    fn hello_check_refuses_mismatch_and_bad_token() {
        assert_eq!(renderer_hello().check("t0k3n"), Ok(()));
        assert_eq!(renderer_hello().check("other"), Err(HelloError::BadToken));
        let mut old = output_hello();
        if let Hello::Output(h) = &mut old {
            h.proto = PROTO_VERSION + 1;
        }
        let err = old.check("t0k3n").unwrap_err();
        assert!(matches!(err, HelloError::ProtoMismatch { .. }));
        assert!(err.to_string().contains("mixed"), "plain message: {err}");
    }

    /// ADR 0112: no `Debug` output of a message that carries a launch or page token shows the
    /// value; the field is still listed, as `<redacted>`, so a log line stays readable.
    #[test]
    fn debug_output_never_shows_a_token() {
        let secret = "FAKE-TOKEN-0123456789abcdef0123456789abcdef";
        let out = OutputHello {
            proto: PROTO_VERSION,
            version: "0.0.1".into(),
            pid: 7,
            token: secret.into(),
            epoch: Epoch {
                mono_ns: 1,
                utc_100ns: 2,
            },
        };
        let rend = RendererHello {
            proto: PROTO_VERSION,
            renderer_version: "0.0.1".into(),
            cef_version: "156.0.31".into(),
            chromium_version: "156.0.8078.100".into(),
            pid: 8,
            token: secret.into(),
        };
        let mon = MonitorUp::Hello {
            proto: PROTO_VERSION,
            token: secret.into(),
            source: MonitorSource::Program,
        };
        let cfg = RendererConfig {
            format: Format::HD1080P5994,
            mode: DriveMode::A,
            epoch_mono_ns: 0,
            lead_ns: 0,
            url: "http://127.0.0.1:8686/host/renderer.html".into(),
            page_inc: 1,
            page_token: secret.into(),
            ring: "ring".into(),
            active: true,
            preview_url: None,
        };
        for text in [
            format!("{out:?}"),
            format!("{:?}", Hello::Output(out.clone())),
            format!("{rend:?}"),
            format!("{:?}", Up::Hello(Hello::Renderer(rend.clone()))),
            format!("{mon:?}"),
            format!("{cfg:?}"),
            format!("{:?}", Down::Configure(cfg.clone())),
        ] {
            assert!(!text.contains(secret), "{text}");
            assert!(text.contains("token: \"<redacted>\""), "{text}");
        }
        // The non-secret fields are still there for the log reader.
        assert!(format!("{out:?}").contains("pid: 7"));
        assert!(format!("{rend:?}").contains("cef_version: \"156.0.31\""));
        assert!(format!("{cfg:?}").contains("page_inc: 1"));
        // The wire is untouched: the token still round-trips.
        let bytes = encode_frame(&Up::Hello(Hello::Output(out.clone()))).unwrap();
        assert_eq!(
            decode_body::<Up>(&bytes[4..]).unwrap(),
            Up::Hello(Hello::Output(out))
        );
    }

    // ADR 0111: the one format parser behind `NOPLAYOUT_RATE` / `NOPLAYOUT_SIZE`.
    fn fmt(w: u32, h: u32, n: u32, d: u32) -> Format {
        Format {
            width: w,
            height: h,
            rate_num: n,
            rate_den: d,
        }
    }

    #[test]
    fn format_overrides_unset_is_1080p5994() {
        let (f, warnings) = Format::with_overrides(None, None).unwrap();
        assert_eq!(f, Format::HD1080P5994);
        assert!(warnings.is_empty());
        // An empty or blank size is "unset", never an error.
        assert_eq!(
            Format::with_overrides(None, Some("")).unwrap().0,
            Format::HD1080P5994
        );
        assert_eq!(
            Format::with_overrides(None, Some("  ")).unwrap().0,
            Format::HD1080P5994
        );
    }

    #[test]
    fn format_overrides_accept_each_supported_size() {
        assert_eq!(
            Format::with_overrides(None, Some("1920x1080")).unwrap().0,
            fmt(1920, 1080, 60000, 1001)
        );
        assert_eq!(
            Format::with_overrides(None, Some("3840x2160")).unwrap().0,
            Format::UHD2160P5994
        );
        // Trimmed.
        assert_eq!(
            Format::with_overrides(None, Some(" 3840x2160\n"))
                .unwrap()
                .0,
            Format::UHD2160P5994
        );
    }

    #[test]
    fn format_overrides_reject_every_other_size() {
        for bad in [
            "1280x720",
            "3840X2160x",
            "abc",
            "0x0",
            "3840X2160",
            "1920x1080p",
            "1920 x 1080",
        ] {
            let err = Format::with_overrides(None, Some(bad)).unwrap_err();
            assert!(
                matches!(err, FormatOverrideError::UnsupportedSize { .. }),
                "{bad}: {err:?}"
            );
            let msg = err.to_string();
            assert!(msg.contains("NOPLAYOUT_SIZE"), "{msg}");
            assert!(
                msg.contains("1920x1080") && msg.contains("3840x2160"),
                "{msg}"
            );
        }
    }

    #[test]
    fn format_overrides_combine_size_and_rate() {
        let (f, warnings) = Format::with_overrides(Some("50"), Some("3840x2160")).unwrap();
        assert_eq!(f, fmt(3840, 2160, 50, 1));
        assert!(warnings.is_empty());
        let (f, _) = Format::with_overrides(Some("30000/1001"), Some("1920x1080")).unwrap();
        assert_eq!(f, fmt(1920, 1080, 30000, 1001));
    }

    #[test]
    fn format_overrides_rate_junk_warns_and_is_ignored() {
        for junk in ["abc", "0/1", "60000/0", "", "50/"] {
            let (f, warnings) = Format::with_overrides(Some(junk), None).unwrap();
            assert_eq!(f, Format::HD1080P5994, "{junk}");
            assert_eq!(warnings.len(), 1, "{junk}: {warnings:?}");
            assert!(warnings[0].contains("NOPLAYOUT_RATE"), "{}", warnings[0]);
        }
        // Rate junk never rescues a bad size, and a bad size is an error before the warning.
        assert!(Format::with_overrides(Some("abc"), Some("1280x720")).is_err());
    }
}
