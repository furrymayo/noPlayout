//! The editor renderer role (ADR 0145 §1, §3–§5, §8–§9, §11; ADR 0156 §9–§10): a separate
//! process the engine's editor preview supervisor launches with `--role editor`. Nothing here
//! touches the program renderer: no ring, no begin-frame thread, no standby slot, no paint
//! probe, no `Activate`/`Role` promotion; it cannot reach channel timing state because none
//! exists in this module (`tests::editor_module_cannot_name_the_timing_path`).
//!
//! Lifecycle: connect to the engine's control socket, say `Hello`, answer `Ping`, exit 0 on
//! `Shutdown`, end as soon as the engine is gone (a tree never outlives its supervisor). The
//! editor browser opens on `Down::OpenEditor` (CEF is initialised then, lazily, in this
//! process's own cache directory): one off-screen browser on the engine's private editor page
//! at the document's FULL raster, CPU `on_paint`, its paints relayed every frame as JPEG on the
//! tree's own monitor socket (franky round 5 Q3: 960×540 q80 for the canvas), the paint cap
//! set by `Down::EditorCap` (10 editing, 30 playback, 0 = hidden: CEF `was_hidden`, nothing is
//! painted or relayed), and `Down::CaptureEditor` taking the next paint losslessly at full
//! raster as a PNG under the cache directory (its bytes never travel in a control message).
use noplayout_proto::{self as proto, Down, EditorConfig, Event, Hello, Pong, RendererHello, Up};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

mod frame;
mod probe;

/// What the control reader, CEF's pump scheduler and the browser's handlers hand the main loop.
enum Wake {
    Down(Down),
    /// The engine's socket closed or framed garbage: `reason` for the log line.
    Closed(String),
    /// CEF asks for `do_message_loop_work` in `ms` (≤ 0: now), asked at the instant.
    Pump(i64, Instant),
    /// An event for the engine (page loaded/terminated, console, capture results).
    Event(Event),
}

/// How long the main loop waits between looks at its mailbox when nothing is happening.
const IDLE_TICK: Duration = Duration::from_millis(250);
/// A capture that saw no paint within this is answered `EditorCaptureFailed` (ADR 0145 §9).
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(3);

/// Run the editor role to completion. The versions are the renderer build's CEF/Chromium
/// (`split_cef_version(cef_host::CEF_VERSION_FULL)`); reported in `Hello`.
pub fn run(
    cache_dir: PathBuf,
    cef_version: String,
    chromium_version: String,
) -> Result<ExitCode, String> {
    let (name, token, monitor) = engine_environment()?;
    run_against(
        &name,
        token,
        monitor,
        &cache_dir,
        cef_version,
        chromium_version,
    )
}

/// CEF-free launch validation: parsing tests must not retain the real browser or its drop glue.
pub(crate) fn engine_environment() -> Result<(String, String, Option<String>), String> {
    let name = std::env::var(proto::ENV_IPC_NAME).map_err(|_| {
        format!(
            "{} is not set: the editor renderer is started by noplayout-engine",
            proto::ENV_IPC_NAME
        )
    })?;
    let token = std::env::var(proto::ENV_IPC_TOKEN)
        .map_err(|_| format!("{} is not set", proto::ENV_IPC_TOKEN))?;
    let monitor = std::env::var(proto::ENV_MONITOR_NAME).ok();
    Ok((name, token, monitor))
}

/// The role against a named engine socket (tests give a fake engine). `monitor` is the tree's
/// own monitor socket for the display relay (`None`: frames are painted but not relayed).
pub fn run_against(
    name: &str,
    token: String,
    monitor: Option<String>,
    cache_dir: &Path,
    cef_version: String,
    chromium_version: String,
) -> Result<ExitCode, String> {
    let cache_dir = cache_dir.to_path_buf();
    let browser_token = token.clone();
    run_against_with_browser(name, token, cef_version, chromium_version, move |wake| {
        EditorBrowser::new(cache_dir, browser_token, monitor, wake)
    })
}

/// Only the production backend knows CEF. Test backends refuse opens and contain no CEF
/// values, so retaining the protocol loop cannot retain native-library imports through drop.
trait BrowserBackend {
    fn next_deadline(&self) -> Option<Instant>;
    fn open(&mut self, cfg: &EditorConfig) -> Result<(), String>;
    fn close(&mut self);
    fn cap(&mut self, fps: u8);
    fn capture(&mut self, request: u64) -> Result<(), String>;
    fn pump_hint(&mut self, ms: i64, asked: Instant);
    fn capture_timed_out(&mut self) -> Option<u64>;
    fn pump_if_due(&mut self);
    fn drive_frame(&self) -> Result<(), String>;
    fn shutdown(self, began: impl FnOnce());
}

fn validate_page_token(cfg: &EditorConfig) -> Result<(), String> {
    if !cfg
        .page_token
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("page token has characters outside [A-Za-z0-9_-]".into());
    }
    Ok(())
}

fn run_against_with_browser<B: BrowserBackend>(
    name: &str,
    token: String,
    cef_version: String,
    chromium_version: String,
    make_browser: impl FnOnce(mpsc::Sender<Wake>) -> B,
) -> Result<ExitCode, String> {
    use interprocess::local_socket::{Stream, prelude::*};
    let socket = proto::socket_name(name).map_err(|e| format!("bad socket name {name}: {e}"))?;
    let stream = Arc::new(
        Stream::connect(socket).map_err(|e| format!("cannot reach the engine at {name}: {e}"))?,
    );
    {
        let mut tx = &*stream;
        let hello = Up::Hello(Hello::Renderer(RendererHello {
            proto: proto::PROTO_VERSION,
            renderer_version: env!("CARGO_PKG_VERSION").into(),
            cef_version,
            chromium_version,
            pid: std::process::id(),
            token: token.clone(),
        }));
        proto::write_frame(&mut tx, &hello).map_err(|e| format!("hello failed: {e}"))?;
    }
    eprintln!("noplayout-renderer: editor role up (ADR 0145), no program renderer in this process");

    let (wake_tx, wake) = mpsc::channel::<Wake>();
    let reader = stream.clone();
    let mut tx = &*stream;
    // Both this loop and the reader write frames; one lock keeps them whole.
    let write_lock = Arc::new(std::sync::Mutex::new(()));
    let rx_lock = write_lock.clone();
    let rx_wake = wake_tx.clone();
    std::thread::Builder::new()
        .name("editor-control-rx".into())
        .spawn(move || {
            let mut rx = &*reader;
            let mut tx = &*reader;
            loop {
                match proto::read_frame::<_, Down>(&mut rx) {
                    Ok(Down::Ping { seq }) => {
                        let pong = Up::Pong(Pong {
                            seq,
                            // The editor page's paints are not a program ring: nothing to
                            // report here; the engine samples the tree instead (ADR 0145 §6).
                            last_paint_seq: 0,
                            ui_latency_us: 0,
                        });
                        let _g = rx_lock.lock().unwrap_or_else(|p| p.into_inner());
                        if let Err(e) = proto::write_frame(&mut tx, &pong) {
                            eprintln!("noplayout-renderer: editor send failed: {e}");
                        }
                    }
                    Ok(msg) => {
                        if rx_wake.send(Wake::Down(msg)).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = rx_wake.send(Wake::Closed(e.to_string()));
                        return;
                    }
                }
            }
        })
        .map_err(|e| format!("cannot start the editor control reader: {e}"))?;

    let mut browser = make_browser(wake_tx);
    let send = |tx: &mut &Stream, ev: Event| {
        let _g = write_lock.lock().unwrap_or_else(|p| p.into_inner());
        if let Err(e) = proto::write_frame(tx, &Up::Event(ev)) {
            eprintln!("noplayout-renderer: editor send failed: {e}");
        }
    };
    let exit = loop {
        let wait = browser.next_deadline().map_or(IDLE_TICK, |d| {
            d.saturating_duration_since(Instant::now()).min(IDLE_TICK)
        });
        match wake.recv_timeout(wait) {
            Ok(Wake::Down(Down::Shutdown)) => {
                eprintln!("noplayout-renderer: editor role shutting down");
                break ExitCode::SUCCESS;
            }
            Ok(Wake::Down(Down::OpenEditor(cfg))) => {
                if let Err(why) = validate_page_token(&cfg).and_then(|_| browser.open(&cfg)) {
                    eprintln!("noplayout-renderer: editor browser did not open: {why}");
                    send(&mut tx, Event::EditorFailed { why });
                }
            }
            Ok(Wake::Down(Down::CloseEditor)) => {
                browser.close();
                send(&mut tx, Event::EditorClosed);
            }
            Ok(Wake::Down(Down::EditorCap { fps })) => browser.cap(fps),
            Ok(Wake::Down(Down::CaptureEditor { request })) => {
                if let Err(why) = browser.capture(request) {
                    send(&mut tx, Event::EditorCaptureFailed { request, why });
                }
            }
            Ok(Wake::Down(other)) => {
                // Program-renderer messages (Configure, Role, OpenPreview, hang injection) have
                // no meaning here and are never acted on: this process has no program page.
                eprintln!(
                    "noplayout-renderer: editor role ignores {}",
                    message_name(&other)
                );
            }
            Ok(Wake::Pump(ms, asked)) => browser.pump_hint(ms, asked),
            Ok(Wake::Event(ev)) => send(&mut tx, ev),
            Ok(Wake::Closed(reason)) => {
                // The engine is gone (or its socket is): the tree ends itself, now.
                eprintln!(
                    "noplayout-renderer: engine connection lost ({reason}); editor role exits"
                );
                break ExitCode::FAILURE;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break ExitCode::FAILURE,
        }
        if let Some(request) = browser.capture_timed_out() {
            send(
                &mut tx,
                Event::EditorCaptureFailed {
                    request,
                    why: "the editor page painted nothing within 3 s".into(),
                },
            );
        }
        browser.pump_if_due();
        if let Err(why) = browser.drive_frame() {
            send(&mut tx, Event::EditorFailed { why });
            browser.close();
        }
    };
    browser.shutdown(|| {
        send(
            &mut tx,
            Event::Console {
                error: false,
                text: "editor CEF shutdown begins".into(),
            },
        )
    });
    Ok(exit)
}

/// A short name for the log line; never the payload.
fn message_name(down: &Down) -> &'static str {
    match down {
        Down::Ping { .. } => "Ping",
        Down::Shutdown => "Shutdown",
        Down::HangPage { .. } => "HangPage",
        Down::HangUi { .. } => "HangUi",
        Down::Configure(_) => "Configure",
        Down::Role { .. } => "Role",
        Down::Activate { .. } => "Activate",
        Down::ConfigureOutput(_) => "ConfigureOutput",
        Down::NdiCheckAgain => "NdiCheckAgain",
        Down::OpenPreview => "OpenPreview",
        Down::ClosePreview => "ClosePreview",
        Down::OpenEditor(_) => "OpenEditor",
        Down::CloseEditor => "CloseEditor",
        Down::EditorCap { .. } => "EditorCap",
        Down::CaptureEditor { .. } => "CaptureEditor",
    }
}

/// The editor role's CEF: initialised on the first `OpenEditor`, at most one browser, pumped
/// by the main loop on CEF's own schedule.
struct EditorBrowser {
    cache_dir: PathBuf,
    token: String,
    monitor: Option<String>,
    wake: mpsc::Sender<Wake>,
    cef: Option<crate::cef_host::Cef>,
    shared: Arc<browser::EditorShared>,
    open: Option<browser::Editor>,
    relay_started: bool,
    /// CEF's next requested message-loop turn (`on_schedule_message_pump_work`).
    next_pump: Option<Instant>,
    /// When the loop last turned; the [`crate::cef_host::PUMP_FALLBACK`] turn counts from here
    /// (CEF's external-pump contract: the application also turns the loop on a 1/30 s
    /// fallback when nothing was scheduled, or page loads and paints stall).
    last_pump: Instant,
    /// The outstanding capture and when it was asked.
    capture: Option<(u64, Instant)>,
}

impl EditorBrowser {
    fn new(
        cache_dir: PathBuf,
        token: String,
        monitor: Option<String>,
        wake: mpsc::Sender<Wake>,
    ) -> Self {
        Self {
            shared: browser::EditorShared::new(wake.clone(), cache_dir.join("captures")),
            cache_dir,
            token,
            monitor,
            wake,
            cef: None,
            open: None,
            relay_started: false,
            next_pump: None,
            last_pump: Instant::now(),
            capture: None,
        }
    }

    fn open(&mut self, cfg: &EditorConfig) -> Result<(), String> {
        validate_page_token(cfg)?;
        if self.cef.is_none() {
            // CEF's pump requests arrive on the program renderer's `Wake` type; a bridge turns
            // them into this loop's. Nothing else of that type is ever sent here: no program
            // client exists in this process.
            let (cef_tx, cef_rx) = mpsc::channel::<crate::Wake>();
            let wake = self.wake.clone();
            std::thread::Builder::new()
                .name("editor-pump-bridge".into())
                .spawn(move || {
                    for w in cef_rx {
                        let forwarded = match w {
                            crate::Wake::Pump(ms, at) => Wake::Pump(ms, at),
                            crate::Wake::Event(ev) => Wake::Event(ev),
                            _ => continue,
                        };
                        if wake.send(forwarded).is_err() {
                            return;
                        }
                    }
                })
                .map_err(|e| format!("cannot start the pump bridge: {e}"))?;
            self.cef = Some(crate::cef_host::Cef::start(&self.cache_dir, cef_tx)?);
        }
        if !self.relay_started
            && let Some(name) = &self.monitor
        {
            browser::start_relay(self.shared.clone(), name, self.token.clone(), cfg.monitor)
                .map_err(|e| format!("cannot reach the editor's monitor socket: {e}"))?;
            self.relay_started = true;
        }
        // Wait for the previous browser's close callback before reusing its shared paint slot.
        self.close();
        self.shared.set_launch(cfg.page_inc, cfg.page_token.clone());
        let editor = browser::Editor::open(self.shared.clone(), &cfg.url, cfg.width, cfg.height)?;
        editor.cap(cfg.cap_fps);
        self.open = Some(editor);
        Ok(())
    }

    fn close(&mut self) {
        if let Some((request, _)) = self.capture.take() {
            self.shared.cancel_capture(request);
        }
        if let Some(editor) = self.open.take() {
            let cef = self.cef.as_ref().expect("an open editor has CEF");
            editor.close_and_wait(|| cef.pump());
        }
    }

    fn cap(&mut self, fps: u8) {
        match &self.open {
            Some(editor) => editor.cap(fps),
            None => eprintln!("noplayout-renderer: EditorCap {fps} with no editor browser open"),
        }
    }

    fn capture(&mut self, request: u64) -> Result<(), String> {
        let editor = self.open.as_ref().ok_or("no editor browser is open")?;
        if let Some((pending, _)) = self.capture {
            return Err(format!("capture {pending} is still in progress"));
        }
        self.capture = Some((request, Instant::now()));
        self.shared.trace_capture(request, "asked");
        editor.capture(request);
        Ok(())
    }

    /// The outstanding capture's request if it ran out of time (cleared), else `None`. A
    /// capture that completed cleared itself when its result event passed through the shared
    /// state.
    fn capture_timed_out(&mut self) -> Option<u64> {
        let (request, asked) = self.capture?;
        if self.shared.capture_done(request) {
            self.capture = None;
            return None;
        }
        if asked.elapsed() >= CAPTURE_TIMEOUT {
            if self.shared.trace_capture(request, "timeout") {
                eprintln!(
                    "EDITOR_CAPTURE_TIMING request={request} asked_elapsed_us={} pump_gap_us={}",
                    asked.elapsed().as_micros(),
                    self.last_pump.elapsed().as_micros()
                );
            }
            self.shared.cancel_capture(request);
            self.capture = None;
            return Some(request);
        }
        None
    }

    fn pump_hint(&mut self, ms: i64, asked: Instant) {
        let due = asked + Duration::from_millis(u64::try_from(ms).unwrap_or(0));
        self.next_pump = Some(self.next_pump.map_or(due, |d| d.min(due)));
    }

    /// The next message-loop turn: CEF's request, or the fallback after the last turn.
    fn pump_due(&self) -> Option<Instant> {
        self.cef.as_ref()?;
        let fallback = self.last_pump + crate::cef_host::PUMP_FALLBACK;
        Some(self.next_pump.map_or(fallback, |d| d.min(fallback)))
    }

    fn next_deadline(&self) -> Option<Instant> {
        let capture = self.capture.map(|(_, at)| at + CAPTURE_TIMEOUT);
        match (self.pump_due(), capture) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn pump_if_due(&mut self) {
        if let Some(due) = self.pump_due()
            && Instant::now() >= due
            && let Some(cef) = &self.cef
        {
            self.next_pump = None;
            cef.pump();
            self.last_pump = Instant::now();
        }
    }

    fn drive_frame(&self) -> Result<(), String> {
        self.open
            .as_ref()
            .map_or(Ok(()), |editor| editor.drive_frame())
    }

    fn shutdown(mut self, began: impl FnOnce()) {
        self.shared.stop();
        let Some(cef) = self.cef.take() else { return };
        if let Some(editor) = self.open.take() {
            editor.close_and_wait(|| cef.pump());
        }
        eprintln!("noplayout-renderer: editor CEF shutdown begins");
        began();
        cef.shutdown();
        eprintln!("noplayout-renderer: editor CEF shutdown complete");
    }
}

impl BrowserBackend for EditorBrowser {
    fn next_deadline(&self) -> Option<Instant> {
        EditorBrowser::next_deadline(self)
    }
    fn open(&mut self, cfg: &EditorConfig) -> Result<(), String> {
        EditorBrowser::open(self, cfg)
    }
    fn close(&mut self) {
        EditorBrowser::close(self);
    }
    fn cap(&mut self, fps: u8) {
        EditorBrowser::cap(self, fps);
    }
    fn capture(&mut self, request: u64) -> Result<(), String> {
        EditorBrowser::capture(self, request)
    }
    fn pump_hint(&mut self, ms: i64, asked: Instant) {
        EditorBrowser::pump_hint(self, ms, asked);
    }
    fn capture_timed_out(&mut self) -> Option<u64> {
        EditorBrowser::capture_timed_out(self)
    }
    fn pump_if_due(&mut self) {
        EditorBrowser::pump_if_due(self);
    }
    fn drive_frame(&self) -> Result<(), String> {
        EditorBrowser::drive_frame(self)
    }
    fn shutdown(self, began: impl FnOnce()) {
        EditorBrowser::shutdown(self, began);
    }
}

/// The editor browser's CEF client, paint slot and display relay.
///
/// DUPLICATE-OF preview.rs (fold after PR #25): the slot, relay threads, `WindowInfo`,
/// `BrowserSettings` and the handler set are the standby preview browser's, copied here so
/// `preview.rs` stays untouched while t_a9efcb44 edits it. Differences are the editor's own:
/// every paint is offered (no 66 ms gate), the page identity is injected after load (E-046),
/// `EditorLoaded`/`EditorTerminated` events, the paint cap / hidden switch, and the lossless
/// capture of one paint at full raster.
mod browser {
    use super::{Wake, frame, probe};
    use cef::rc::Rc as _;
    use cef::*;
    use noplayout_pixels::monitor::Monitor;
    use noplayout_proto::{
        self as proto, Event, MonitorConfig, MonitorDown, MonitorFrame, MonitorSource, MonitorUp,
    };
    use sha2::{Digest, Sha256};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    /// How long `close_and_wait` pumps CEF for the browser to report itself closed.
    const CLOSE_WAIT: Duration = Duration::from_secs(3);

    /// One paint: BGRA, premultiplied, tightly packed.
    pub struct Slot {
        pub pixels: Vec<u8>,
        pub width: u32,
        pub height: u32,
        /// `on_paint` count at this paint (the monitor frame's `k`).
        pub seq: u64,
        pub observation: Option<noplayout_proto::EditorPaint>,
        pub origin: Option<String>,
    }

    /// State shared between the editor browser's CEF callbacks (UI thread), the relay thread
    /// and the main loop. Nothing in here is reachable from any program browser.
    pub struct EditorShared {
        pub paints: AtomicU64,
        /// Paints not relayed: no relay client, no credit, closing or hidden.
        pub skipped: AtomicU64,
        pub sent: AtomicU64,
        frame_gate: Mutex<frame::Gate<Slot>>,
        frame_origin: Mutex<std::collections::BTreeMap<u64, String>>,
        frame_fps: AtomicU32,
        page_ready: AtomicBool,
        dropped_sent: AtomicU64,
        width: AtomicU32,
        height: AtomicU32,
        slot: Mutex<Option<Slot>>,
        capture_slot: Mutex<Option<(u64, Slot)>>,
        cv: Condvar,
        capture_cv: Condvar,
        connected: AtomicBool,
        credits: AtomicU32,
        /// `Editor::close` was called and `on_before_close` has not run yet.
        closing: AtomicBool,
        hidden: AtomicBool,
        stop: AtomicBool,
        /// Page identity for the next main-frame load (E-046), taken once.
        launch: Mutex<Option<(u64, String)>>,
        /// Capture request waiting for the page/compositor barrier; 0: none.
        capture_arming: AtomicU64,
        /// `CaptureEditor` request waiting for the next paint; 0: none.
        capture_pending: AtomicU64,
        /// The last capture request that produced a result event (success or encode failure).
        capture_done: AtomicU64,
        trace_capture: bool,
        trace_began: Instant,
        trace_ready: AtomicU64,
        trace_waiting: AtomicU64,
        trace_none: AtomicU64,
        captures_dir: PathBuf,
        wake: Sender<Wake>,
    }

    impl EditorShared {
        pub fn new(wake: Sender<Wake>, captures_dir: PathBuf) -> Arc<Self> {
            Arc::new(Self {
                paints: AtomicU64::new(0),
                skipped: AtomicU64::new(0),
                sent: AtomicU64::new(0),
                frame_gate: Mutex::new(frame::Gate::default()),
                frame_origin: Mutex::new(std::collections::BTreeMap::new()),
                frame_fps: AtomicU32::new(10),
                page_ready: AtomicBool::new(false),
                dropped_sent: AtomicU64::new(0),
                width: AtomicU32::new(1920),
                height: AtomicU32::new(1080),
                slot: Mutex::new(None),
                capture_slot: Mutex::new(None),
                cv: Condvar::new(),
                capture_cv: Condvar::new(),
                connected: AtomicBool::new(false),
                credits: AtomicU32::new(0),
                closing: AtomicBool::new(false),
                hidden: AtomicBool::new(false),
                stop: AtomicBool::new(false),
                launch: Mutex::new(None),
                capture_arming: AtomicU64::new(0),
                capture_pending: AtomicU64::new(0),
                capture_done: AtomicU64::new(0),
                trace_capture: std::env::var_os("NOPLAYOUT_EDITOR_CAPTURE_TRACE").is_some(),
                trace_began: Instant::now(),
                trace_ready: AtomicU64::new(0),
                trace_waiting: AtomicU64::new(0),
                trace_none: AtomicU64::new(0),
                captures_dir,
                wake,
            })
        }

        pub fn set_launch(&self, inc: u64, token: String) {
            *self.launch.lock().unwrap_or_else(|p| p.into_inner()) = Some((inc, token));
        }

        /// Opt-in stage/ticket diagnostics; no page data, tokens, URLs or local paths.
        pub fn trace_capture(&self, request: u64, stage: &'static str) -> bool {
            if !self.trace_capture {
                return false;
            }
            let wall_us = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros();
            let gate = self.frame_gate.lock().unwrap_or_else(|p| p.into_inner());
            eprintln!(
                "EDITOR_CAPTURE_FRAMES request={request} stage={stage} ready={} waiting={} none={} fps={} page_ready={} sent={} skipped={} dropped={}",
                self.trace_ready.load(Ordering::Relaxed),
                self.trace_waiting.load(Ordering::Relaxed),
                self.trace_none.load(Ordering::Relaxed),
                self.frame_fps.load(Ordering::Acquire),
                self.page_ready.load(Ordering::Acquire),
                self.sent.load(Ordering::Relaxed),
                self.skipped.load(Ordering::Relaxed),
                gate.dropped
            );
            eprintln!(
                "EDITOR_CAPTURE_TRACE request={request} stage={stage} wall_us={wall_us} up_us={} paints={} arming={} pending={} done={} credits={} hidden={} connected={} tickets=[{}]",
                self.trace_began.elapsed().as_micros(),
                self.paints.load(Ordering::Relaxed),
                self.capture_arming.load(Ordering::Acquire),
                self.capture_pending.load(Ordering::Acquire),
                self.capture_done.load(Ordering::Acquire),
                self.credits.load(Ordering::Acquire),
                self.hidden.load(Ordering::Acquire),
                self.connected.load(Ordering::Relaxed),
                gate.diagnostic()
            );
            true
        }

        pub fn capture_done(&self, request: u64) -> bool {
            self.capture_done.load(Ordering::Acquire) == request
        }

        pub fn cancel_capture(&self, request: u64) {
            let _ = self.capture_arming.compare_exchange(
                request,
                0,
                Ordering::AcqRel,
                Ordering::Relaxed,
            );
            let _ = self.capture_pending.compare_exchange(
                request,
                0,
                Ordering::AcqRel,
                Ordering::Relaxed,
            );
        }

        /// Whether a display paint is worth copying: not closing, a relay client with a credit.
        /// Every paint is offered (the cap is CEF's frame rate, franky round 5 Q3).
        fn wants(&self) -> bool {
            !self.closing.load(Ordering::Acquire)
                && !self.hidden.load(Ordering::Acquire)
                && self.connected.load(Ordering::Relaxed)
                && self.credits.load(Ordering::Acquire) > 0
        }

        #[cfg(test)]
        fn offer(&self, pixels: &[u8], width: u32, height: u32, seq: u64) {
            let mut g = self.slot.lock().unwrap_or_else(|p| p.into_inner());
            let slot = g.get_or_insert_with(|| Slot {
                pixels: Vec::new(),
                width,
                height,
                seq,
                observation: None,
                origin: None,
            });
            slot.pixels.clear();
            slot.pixels.extend_from_slice(pixels);
            slot.width = width;
            slot.height = height;
            slot.seq = seq;
            drop(g);
            self.cv.notify_one();
        }

        #[cfg(test)]
        fn offer_capture(&self, request: u64, pixels: &[u8], width: u32, height: u32, seq: u64) {
            *self.capture_slot.lock().unwrap_or_else(|p| p.into_inner()) = Some((
                request,
                Slot {
                    pixels: pixels.to_vec(),
                    width,
                    height,
                    seq,
                    observation: None,
                    origin: None,
                },
            ));
            self.capture_cv.notify_one();
        }

        fn take(&self) -> Option<Slot> {
            let mut g = self.slot.lock().unwrap_or_else(|p| p.into_inner());
            loop {
                if self.stop.load(Ordering::Relaxed) {
                    return None;
                }
                if let Some(s) = g.take() {
                    return Some(s);
                }
                g = self
                    .cv
                    .wait_timeout(g, Duration::from_millis(200))
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
            }
        }

        fn take_capture(&self) -> Option<(u64, Slot)> {
            let mut slot = self.capture_slot.lock().unwrap_or_else(|p| p.into_inner());
            loop {
                if self.stop.load(Ordering::Acquire) {
                    return None;
                }
                if let Some(capture) = slot.take() {
                    return Some(capture);
                }
                slot = self
                    .capture_cv
                    .wait(slot)
                    .unwrap_or_else(|p| p.into_inner());
            }
        }

        fn matched(&self, matched: Option<(noplayout_proto::EditorPaint, Slot)>) {
            let Some((mut observation, mut slot)) = matched else {
                return;
            };
            observation.width = slot.width;
            observation.height = slot.height;
            slot.seq = observation.frame_seq;
            slot.origin = self
                .frame_origin
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remove(&observation.frame_seq);
            slot.observation = Some(observation);
            if slot.origin.is_some() {
                let request = self.capture_pending.swap(0, Ordering::AcqRel);
                if request != 0 {
                    *self.capture_slot.lock().unwrap_or_else(|p| p.into_inner()) =
                        Some((request, slot));
                    self.trace_capture(request, "matched");
                    self.capture_cv.notify_one();
                    return;
                }
            }
            if self.wants() {
                *self.slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(slot);
                self.cv.notify_one();
            }
        }

        fn report_dropped(&self) {
            let total = self
                .frame_gate
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .dropped;
            if total != self.dropped_sent.swap(total, Ordering::Relaxed) {
                let _ = self
                    .wake
                    .send(Wake::Event(Event::EditorFramesDropped { total }));
            }
        }

        pub fn stop(&self) {
            // Change both wait predicates under their mutexes, preventing lost stop wakes.
            let _display = self.slot.lock().unwrap_or_else(|p| p.into_inner());
            let _capture = self.capture_slot.lock().unwrap_or_else(|p| p.into_inner());
            self.stop.store(true, Ordering::Release);
            self.cv.notify_all();
            self.capture_cv.notify_all();
        }

        /// Encode one captured paint as a straight-alpha RGBA PNG under the captures directory
        /// and tell the engine where it is (ADR 0145 §9: bytes never travel in a control
        /// message). Runs on the private PNG worker, never on CEF's UI/display relay thread.
        fn finish_capture(&self, request: u64, slot: Slot) {
            self.trace_capture(request, "encode");
            let result = (|| -> Result<Event, String> {
                std::fs::create_dir_all(&self.captures_dir)
                    .map_err(|e| format!("cannot create {}: {e}", self.captures_dir.display()))?;
                let path = self.captures_dir.join(format!("capture-{request}.png"));
                let rgba = straight_rgba(&slot.pixels);
                let mut png = Vec::new();
                {
                    let mut encoder = png::Encoder::new(&mut png, slot.width, slot.height);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    let mut writer = encoder
                        .write_header()
                        .map_err(|e| format!("png header: {e}"))?;
                    writer
                        .write_image_data(&rgba)
                        .map_err(|e| format!("png data: {e}"))?;
                }
                std::io::Write::write_all(
                    &mut create_capture_artifact(&path)
                        .map_err(|e| format!("capture PNG creation failed ({:?})", e.kind()))?,
                    &png,
                )
                .map_err(|e| format!("capture PNG write failed ({:?})", e.kind()))?;
                if let (Some(observation), Some(origin)) = (&slot.observation, &slot.origin) {
                    // Private artifact proof, using the existing bounded codec. These are
                    // this Slot's physical-ticket fields, never a latest observation.
                    let mut proof = create_capture_artifact(&path.with_extension("png.proof"))
                        .map_err(|_| "capture provenance could not be written".to_owned())?;
                    proto::write_frame(&mut proof, &(observation, origin))
                        .map_err(|_| "capture provenance could not be encoded".to_owned())?;
                }
                let sha256 = hex(&Sha256::digest(&png));
                Ok(Event::EditorCaptured {
                    request,
                    width: slot.width,
                    height: slot.height,
                    path: path.to_string_lossy().into_owned(),
                    sha256,
                })
            })();
            self.capture_done.store(request, Ordering::Release);
            self.trace_capture(request, "encoded");
            let event = result.unwrap_or_else(|why| Event::EditorCaptureFailed { request, why });
            let _ = self.wake.send(Wake::Event(event));
        }
    }

    /// Fresh private artifacts only: never truncate an older result or follow a leaf symlink.
    fn create_capture_artifact(path: &std::path::Path) -> std::io::Result<std::fs::File> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        options.open(path)
    }

    /// Lower-case hex of a digest (the engine compares it with the file it reads).
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// CEF's premultiplied BGRA to straight RGBA (PNG has no premultiplied form).
    fn straight_rgba(bgra: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(bgra.len());
        for px in bgra.as_chunks::<4>().0 {
            let a = px[3];
            let un = |c: u8| -> u8 {
                if a == 0 || a == 255 {
                    c
                } else {
                    ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
                }
            };
            out.extend_from_slice(&[un(px[2]), un(px[1]), un(px[0]), a]);
        }
        out
    }

    /// Connect to the engine's monitor socket as this tree's display source, send `Hello`, and
    /// start the credit reader and the relay (encode + send) thread. The editor reuses the
    /// preview source byte for byte on a socket of its own (ADR 0156 §10).
    pub fn start_relay(
        shared: Arc<EditorShared>,
        name: &str,
        token: String,
        monitor: MonitorConfig,
    ) -> std::io::Result<()> {
        use interprocess::local_socket::{Stream, prelude::*};
        let socket = proto::socket_name(name)?;
        let stream = Arc::new(Stream::connect(socket)?);
        {
            let mut tx = &*stream;
            proto::write_frame(
                &mut tx,
                &MonitorUp::Hello {
                    proto: proto::PROTO_VERSION,
                    token,
                    source: MonitorSource::Preview,
                },
            )
            .map_err(std::io::Error::other)?;
        }
        shared
            .credits
            .store(proto::MONITOR_CREDITS, Ordering::Release);
        let (rx_stream, rx_shared) = (stream.clone(), shared.clone());
        std::thread::Builder::new()
            .name("editor-credits".into())
            .spawn(move || {
                let mut rx = &*rx_stream;
                loop {
                    match proto::read_frame::<_, MonitorDown>(&mut rx) {
                        Ok(MonitorDown::Credit { n }) => {
                            rx_shared.credits.fetch_add(n, Ordering::AcqRel);
                        }
                        Err(e) => {
                            eprintln!("noplayout-renderer: editor monitor socket closed ({e})");
                            rx_shared.connected.store(false, Ordering::Relaxed);
                            return;
                        }
                    }
                }
            })?;
        shared.connected.store(true, Ordering::Relaxed);
        std::thread::Builder::new()
            .name("editor-relay".into())
            .spawn(move || run_relay(shared, &*stream, monitor))?;
        Ok(())
    }

    fn run_relay<W: std::io::Write>(shared: Arc<EditorShared>, mut tx: W, cfg: MonitorConfig) {
        // A PNG cannot sit behind a JPEG encode or a blocked display socket. The native
        // admission still permits only one capture, with one existing full-raster slot.
        let png_shared = shared.clone();
        let png = match std::thread::Builder::new()
            .name("editor-png".into())
            .spawn(move || {
                while let Some((request, slot)) = png_shared.take_capture() {
                    png_shared.finish_capture(request, slot);
                }
            }) {
            Ok(worker) => worker,
            Err(_) => {
                let _ = shared.wake.send(Wake::Event(Event::EditorFailed {
                    why: "the private capture encoder could not start".into(),
                }));
                return;
            }
        };
        let mut mon = Monitor::new(cfg.width, cfg.height, cfg.quality);
        let mut relay_on = true;
        while let Some(slot) = shared.take() {
            if !relay_on
                || shared.closing.load(Ordering::Acquire)
                || shared.hidden.load(Ordering::Acquire)
                || !shared.connected.load(Ordering::Relaxed)
            {
                shared.skipped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let got = shared
                .credits
                .try_update(Ordering::AcqRel, Ordering::Acquire, |c| c.checked_sub(1))
                .is_ok();
            if !got {
                shared.skipped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            // Checkerboard under the keyed graphic, like the program monitor.
            let jpeg = match mon.encode(&slot.pixels, slot.width, slot.height) {
                Ok(j) => j.to_vec(),
                Err(e) => {
                    eprintln!("noplayout-renderer: editor relay encode: {e}");
                    shared.skipped.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            };
            let frame = MonitorUp::Frame(MonitorFrame {
                k: slot.seq,
                width: cfg.width,
                height: cfg.height,
                jpeg,
            });
            if let Err(e) = proto::write_frame(&mut tx, &frame) {
                eprintln!("noplayout-renderer: editor relay send failed ({e}); relay off");
                shared.connected.store(false, Ordering::Relaxed);
                // Keep draining the newest-cell queue; PNG encoding has its own worker.
                relay_on = false;
                continue;
            }
            if let Some(observation) = slot.observation {
                if let Some(origin) = slot.origin
                    && let Some((load_id, command)) = origin.rsplit_once('/')
                    && let Ok(command_seq) = command.parse::<u64>()
                {
                    let _ = shared.wake.send(Wake::Event(Event::EditorFrameBound {
                        frame: observation.clone(),
                        load_id: load_id.to_owned(),
                        command_seq,
                    }));
                }
                let _ = shared
                    .wake
                    .send(Wake::Event(Event::EditorFrame { frame: observation }));
            }
            shared.sent.fetch_add(1, Ordering::Relaxed);
        }
        if png.join().is_err() {
            let _ = shared.wake.send(Wake::Event(Event::EditorFailed {
                why: "the private capture encoder stopped unexpectedly".into(),
            }));
        }
    }

    /// D13: CPU OSR driven by this editor's own external BeginFrame, never a channel clock.
    pub fn window_info() -> WindowInfo {
        WindowInfo {
            windowless_rendering_enabled: 1,
            shared_texture_enabled: 0,
            external_begin_frame_enabled: 1,
            ..Default::default()
        }
    }

    /// Transparent background (graphics are keyed), initial cap `fps`.
    pub fn browser_settings(fps: u8) -> BrowserSettings {
        BrowserSettings {
            windowless_frame_rate: i32::from(fps.max(1)),
            background_color: 0,
            ..Default::default()
        }
    }

    /// The open editor browser.
    pub struct Editor {
        browser: Browser,
        shared: Arc<EditorShared>,
        closed: Arc<AtomicBool>,
        last_begin: std::cell::Cell<Option<Instant>>,
    }

    impl Editor {
        /// Open the editor page at `url`, `width`×`height` (the document's full raster).
        pub fn open(
            shared: Arc<EditorShared>,
            url: &str,
            width: u32,
            height: u32,
        ) -> Result<Self, String> {
            shared.width.store(width, Ordering::Relaxed);
            shared.height.store(height, Ordering::Relaxed);
            shared.closing.store(false, Ordering::Release);
            shared.page_ready.store(false, Ordering::Release);
            let closed = Arc::new(AtomicBool::new(false));
            let mut client = EditorClientBuilder::build(shared.clone(), closed.clone());
            let browser = browser_host_create_browser_sync(
                Some(&window_info()),
                Some(&mut client),
                Some(&CefString::from(url)),
                Some(&browser_settings(10)),
                None,
                None,
            )
            .ok_or("CEF could not create the offscreen editor browser")?;
            if let Some(host) = browser.host() {
                host.set_audio_muted(1);
            }
            Ok(Self {
                browser,
                shared,
                closed,
                last_begin: std::cell::Cell::new(None),
            })
        }

        /// The paint cap (ADR 0145 §4): `0` hides the browser (CEF stops painting; nothing is
        /// relayed), anything else shows it at that windowless frame rate.
        pub fn cap(&self, fps: u8) {
            self.shared.hidden.store(fps == 0, Ordering::Release);
            self.shared
                .frame_fps
                .store(u32::from(fps), Ordering::Release);
            {
                let mut gate = self
                    .shared
                    .frame_gate
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                if fps == 0 {
                    gate.cancel();
                } else {
                    gate.resume(Instant::now());
                }
            }
            let Some(host) = self.browser.host() else {
                return;
            };
            if fps == 0 {
                host.was_hidden(1);
            } else {
                host.set_windowless_frame_rate(i32::from(fps));
                host.was_hidden(0);
            }
        }

        /// DUPLICATE-OF preview.rs (fold after PR #25): editor-only BeginFrame plumbing.
        /// Ready is a page acknowledgement that its rAF is queued, not a rendering claim.
        pub fn drive_frame(&self) -> Result<(), String> {
            self.shared.report_dropped();
            let fps = self.shared.frame_fps.load(Ordering::Acquire);
            if fps == 0
                || self.shared.closing.load(Ordering::Acquire)
                || !self.shared.page_ready.load(Ordering::Acquire)
            {
                return Ok(());
            }
            let Some(host) = self.browser.host() else {
                return Ok(());
            };
            let now = Instant::now();
            let mut gate = self
                .shared
                .frame_gate
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if gate.expire(now) {
                eprintln!(
                    "noplayout-renderer: editor pair expired: {}",
                    gate.diagnostic()
                );
                // Drain the cancelled ticket before allowing any successor: a late paint
                // must never be joined to a later rAF. Invalidation alone cannot produce
                // an OSR paint on an externally driven browser. This extra BeginFrame is
                // discard-only: the cancelled ticket remains occupied until its drain.
                drop(gate);
                host.invalidate(PaintElementType::VIEW);
                host.send_external_begin_frame();
                return Ok(());
            }
            if gate.stalled(now) {
                return Err(
                    "editor BeginFrame observation/paint pair did not drain within 3 s".into(),
                );
            }
            if gate.begin() {
                drop(gate);
                self.last_begin.set(Some(now));
                host.send_external_begin_frame();
                return Ok(());
            }
            let interval = Duration::from_secs_f64(1.0 / f64::from(fps));
            if gate.waiting()
                || self
                    .last_begin
                    .get()
                    .is_some_and(|at| now.duration_since(at) < interval)
            {
                return Ok(());
            }
            let Some(seq) = gate.prepare(now) else {
                return Ok(());
            };
            self.last_begin.set(Some(now));
            drop(gate);
            if let Some(frame) = self.browser.main_frame() {
                let script = format!("{}('{seq}')", include_str!("editor/begin-frame.js"));
                frame.execute_java_script(Some(&CefString::from(script.as_str())), None, 0);
            }
            Ok(())
        }

        /// Take a full paint only after a page turn and its following rendering opportunity.
        /// Arming immediately here can capture an already queued pre-command paint: the
        /// editor protocol's `painted` result is a rAF acknowledgement, not an OSR callback.
        pub fn capture(&self, request: u64) {
            self.shared
                .frame_gate
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .cancel();
            self.shared.capture_arming.store(request, Ordering::Release);
            self.shared.trace_capture(request, "arming");
            if let Some(frame) = self.browser.main_frame() {
                let script = format!(
                    "requestAnimationFrame(() => requestAnimationFrame(() => console.debug('noplayout-editor-capture:{request}')))"
                );
                frame.execute_java_script(Some(&CefString::from(script.as_str())), None, 0);
            }
        }

        pub fn close(&self) {
            self.shared.closing.store(true, Ordering::Release);
            if let Some(host) = self.browser.host() {
                host.close_browser(1);
            }
        }

        pub fn is_closed(&self) -> bool {
            self.closed.load(Ordering::Acquire)
        }

        pub fn close_and_wait(self, pump: impl Fn()) {
            self.close();
            let deadline = Instant::now() + CLOSE_WAIT;
            while !self.is_closed() && Instant::now() < deadline {
                pump();
                std::thread::sleep(Duration::from_millis(5));
            }
            if !self.is_closed() {
                eprintln!("noplayout-renderer: editor browser did not close within 3 s");
            }
            self.shared
                .frame_gate
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .reset();
            *self.shared.slot.lock().unwrap_or_else(|p| p.into_inner()) = None;
        }
    }

    wrap_render_handler! {
        struct EditorOsr {
            shared: Arc<EditorShared>,
        }

        impl RenderHandler {
            fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
                if let Some(rect) = rect {
                    rect.x = 0;
                    rect.y = 0;
                    rect.width = self.shared.width.load(Ordering::Relaxed) as i32;
                    rect.height = (self.shared.height.load(Ordering::Relaxed) + probe::ROWS) as i32;
                }
            }

            fn on_paint(
                &self,
                _browser: Option<&mut Browser>,
                type_: PaintElementType,
                _dirty_rects: Option<&[Rect]>,
                buffer: *const u8,
                width: ::std::os::raw::c_int,
                height: ::std::os::raw::c_int,
            ) {
                if type_ != PaintElementType::VIEW || buffer.is_null() || width <= 0 || height <= 0 {
                    return;
                }
                let s = &self.shared;
                let seq = s.paints.fetch_add(1, Ordering::Relaxed) + 1;
                let (w, physical_h) = (width as u32, height as u32);
                let h = s.height.load(Ordering::Relaxed);
                if w != s.width.load(Ordering::Relaxed) || physical_h != h + probe::ROWS { return; }
                let len = w as usize * physical_h as usize * 4;
                // CEF's BGRA buffer is only valid inside this callback: one copy per consumer.
                // SAFETY: CEF guarantees `width * height * 4` readable bytes at `buffer`.
                let full = unsafe { std::slice::from_raw_parts(buffer, len) };
                let tag = probe::ticket(full, w, h);
                // The provenance strip never enters a monitor, PNG, or document raster.
                let src = &full[..w as usize * h as usize * 4];
                let matched = {
                    let mut gate = s.frame_gate.lock().unwrap_or_else(|p| p.into_inner());
                    tag.and_then(|tag| gate.paint_tagged(tag, Slot { pixels: src.to_vec(), width: w, height: h, seq, observation: None, origin: None }))
                };
                s.matched(matched);
            }
        }
    }

    wrap_life_span_handler! {
        struct EditorLifespan {
            closed: Arc<AtomicBool>,
        }

        impl LifeSpanHandler {
            fn on_before_close(&self, _browser: Option<&mut Browser>) {
                self.closed.store(true, Ordering::Release);
            }
        }
    }

    wrap_load_handler! {
        struct EditorLoads {
            shared: Arc<EditorShared>,
        }

        impl LoadHandler {
            fn on_load_end(
                &self,
                _browser: Option<&mut Browser>,
                frame: Option<&mut Frame>,
                http_status_code: ::std::os::raw::c_int,
            ) {
                let Some(frame) = frame else { return };
                if frame.is_main() != 1 {
                    return;
                }
                // Hand the page its lease identity once, by script, never in the URL (E-046);
                // the token's alphabet was checked before the browser opened.
                let launch = self.shared.launch.lock().unwrap_or_else(|p| p.into_inner()).take();
                if let Some((inc, token)) = launch {
                    let code = format!(
                        "window.noplayoutLaunch && window.noplayoutLaunch({{inc:{inc},token:\"{token}\"}})"
                    );
                    frame.execute_java_script(Some(&CefString::from(code.as_str())), None, 0);
                }
                let _ = self.shared.wake.send(Wake::Event(Event::EditorLoaded {
                    http_status: http_status_code,
                }));
                self.shared.page_ready.store(true, Ordering::Release);
            }
        }
    }

    wrap_display_handler! {
        struct EditorConsole {
            shared: Arc<EditorShared>,
        }

        impl DisplayHandler {
            fn on_console_message(
                &self,
                browser: Option<&mut Browser>,
                level: LogSeverity,
                message: Option<&CefString>,
                _source: Option<&CefString>,
                _line: ::std::os::raw::c_int,
            ) -> ::std::os::raw::c_int {
                let text = message.map(|m| m.to_string()).unwrap_or_default();
                if text == "noplayout-editor-frame-command" {
                    let waiting = {
                        let mut gate = self.shared.frame_gate.lock().unwrap_or_else(|p| p.into_inner());
                        gate.cancel(); gate.waiting()
                    };
                    if waiting && let Some(host) = browser.and_then(|b| b.host()) { host.invalidate(PaintElementType::VIEW); }
                    return 1;
                }
                if let Some(seq) = text.strip_prefix("noplayout-editor-frame-waiting:").and_then(|s| s.parse().ok()) {
                    if self.shared.trace_capture { self.shared.trace_waiting.fetch_add(1, Ordering::Relaxed); }
                    self.shared.frame_gate.lock().unwrap_or_else(|p| p.into_inner()).abandon_prepared(seq);
                    return 1;
                }
                if let Some(seq) = text.strip_prefix("noplayout-editor-frame-ready:").and_then(|s| s.parse().ok()) {
                    if self.shared.trace_capture { self.shared.trace_ready.fetch_add(1, Ordering::Relaxed); }
                    self.shared.frame_gate.lock().unwrap_or_else(|p| p.into_inner()).ready(seq);
                    let _ = self.shared.wake.send(Wake::Pump(0, Instant::now()));
                    return 1;
                }
                let observation = text.strip_prefix("noplayout-editor-frame:").and_then(|value| {
                    let (marker, origin) = value.rsplit_once(':')?;
                    if origin.is_empty() || origin.len() > 128 || !origin.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'/')) { return None; }
                    let observation = frame::parse(marker)?;
                    let mut origins = self.shared.frame_origin.lock().unwrap_or_else(|p| p.into_inner());
                    origins.insert(observation.frame_seq, origin.to_owned());
                    while origins.len() > frame::MAX_FLIGHTS { origins.pop_first(); }
                    Some(observation)
                });
                let empty = text.strip_prefix("noplayout-editor-frame-none:").and_then(|s| s.parse::<u64>().ok());
                if empty.is_some() && self.shared.trace_capture { self.shared.trace_none.fetch_add(1, Ordering::Relaxed); }
                if observation.is_some() || empty.is_some() {
                    let seq = observation.as_ref().map_or_else(|| empty.expect("checked"), |o| o.frame_seq);
                    let (matched, needs_paint) = {
                        let mut gate = self.shared.frame_gate.lock().unwrap_or_else(|p| p.into_inner());
                        let matched = gate.observe(seq, observation);
                        (matched, gate.needs_paint())
                    };
                    self.shared.matched(matched);
                    if needs_paint && let Some(host) = browser.and_then(|b| b.host()) {
                        host.invalidate(PaintElementType::VIEW);
                    }
                    return 1;
                }
                if let Some(request) = text.strip_prefix("noplayout-editor-capture:").and_then(|r| r.parse::<u64>().ok()) {
                    if request != 0 && self.shared.capture_arming.compare_exchange(request, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                        self.shared.capture_pending.store(request, Ordering::Release);
                        self.shared.trace_capture(request, "armed");
                        if let Some(host) = browser.and_then(|b| b.host()) {
                            host.invalidate(PaintElementType::VIEW);
                        }
                    }
                    return 1;
                }
                let error = level.get_raw() >= LogSeverity::ERROR.get_raw();
                let _ = self.shared.wake.send(Wake::Event(Event::Console {
                    error,
                    text: format!("editor: {text}"),
                }));
                0
            }
        }
    }

    wrap_request_handler! {
        struct EditorRequests {
            shared: Arc<EditorShared>,
        }

        impl RequestHandler {
            fn on_render_process_terminated(
                &self,
                _browser: Option<&mut Browser>,
                status: TerminationStatus,
                error_code: ::std::os::raw::c_int,
                _error_string: Option<&CefString>,
            ) {
                let _ = self.shared.wake.send(Wake::Event(Event::EditorTerminated {
                    status: format!("{status:?} (code {error_code})"),
                }));
            }
        }
    }

    wrap_client! {
        struct EditorClientBuilder {
            render_handler: RenderHandler,
            life_span_handler: LifeSpanHandler,
            load_handler: LoadHandler,
            display_handler: DisplayHandler,
            request_handler: RequestHandler,
        }

        impl Client {
            fn render_handler(&self) -> Option<RenderHandler> {
                Some(self.render_handler.clone())
            }

            fn life_span_handler(&self) -> Option<LifeSpanHandler> {
                Some(self.life_span_handler.clone())
            }

            fn load_handler(&self) -> Option<LoadHandler> {
                Some(self.load_handler.clone())
            }

            fn display_handler(&self) -> Option<DisplayHandler> {
                Some(self.display_handler.clone())
            }

            fn request_handler(&self) -> Option<RequestHandler> {
                Some(self.request_handler.clone())
            }
        }
    }

    impl EditorClientBuilder {
        fn build(shared: Arc<EditorShared>, closed: Arc<AtomicBool>) -> Client {
            Self::new(
                EditorOsr::new(shared.clone()),
                EditorLifespan::new(closed),
                EditorLoads::new(shared.clone()),
                EditorConsole::new(shared.clone()),
                EditorRequests::new(shared),
            )
        }
    }

    #[cfg(test)]
    pub(super) mod tests {
        use super::*;
        include!("editor/capture-tests.rs");
        include!("editor/capture-backpressure-tests.rs");

        #[test]
        fn hidden_editor_does_not_offer_display_paints() {
            let (tx, _) = std::sync::mpsc::channel();
            let shared = EditorShared::new(tx, PathBuf::new());
            shared.connected.store(true, Ordering::Relaxed);
            shared.credits.store(2, Ordering::Release);
            assert!(shared.wants());
            shared.hidden.store(true, Ordering::Release);
            assert!(!shared.wants(), "hidden Edit must not relay queued paints");
            shared.hidden.store(false, Ordering::Release);
            assert!(shared.wants());
        }

        /// Every paint is offered while a relay client holds a credit; a capture request takes
        /// exactly the next paint at full raster whatever the relay's state; newest wins.
        #[test]
        fn paints_are_offered_every_frame_and_a_capture_takes_the_next_one() {
            let (tx, rx) = std::sync::mpsc::channel();
            let dir = std::env::temp_dir().join(format!(
                "np-editor-capture-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let s = EditorShared::new(tx, dir.clone());
            assert!(!s.wants(), "no relay client connected");
            s.connected.store(true, Ordering::Relaxed);
            assert!(!s.wants(), "no credit");
            s.credits.store(2, Ordering::Release);
            assert!(s.wants());
            s.offer(&[1, 2, 3, 4], 1, 1, 1);
            assert!(s.wants(), "no time gate: the next paint is offered too");
            s.offer(&[5, 6, 7, 8], 1, 1, 2);
            let slot = s.take().unwrap();
            assert_eq!((slot.seq, slot.pixels.as_slice()), (2, &[5u8, 6, 7, 8][..]));
            s.closing.store(true, Ordering::Release);
            assert!(!s.wants(), "a closing browser relays nothing");
            // A capture uses the independent PNG queue even when the relay is unavailable.
            s.capture_pending.store(7, Ordering::Release);
            assert_eq!(s.capture_pending.swap(0, Ordering::AcqRel), 7);
            // Premultiplied half-transparent red → straight red at alpha 128.
            s.offer_capture(7, &[0, 0, 128, 128, 0, 0, 0, 0], 2, 1, 3);
            let (request, slot) = s.take_capture().unwrap();
            assert_eq!(request, 7);
            s.finish_capture(request, slot);
            assert!(s.capture_done(7));
            let Wake::Event(Event::EditorCaptured {
                request,
                width,
                height,
                path,
                sha256,
            }) = rx.recv().unwrap()
            else {
                panic!("expected EditorCaptured");
            };
            assert_eq!((request, width, height), (7, 2, 1));
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
            assert_eq!(sha256, hex(&Sha256::digest(&bytes)));
            assert_eq!(sha256.len(), 64);
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let mut reader = decoder.read_info().unwrap();
            let mut buf = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut buf).unwrap();
            assert_eq!((info.width, info.height), (2, 1));
            assert_eq!(&buf[..8], &[255, 0, 0, 128, 0, 0, 0, 0]);
            std::fs::remove_dir_all(&dir).unwrap();
            // A cancelled capture takes no paint.
            s.capture_pending.store(9, Ordering::Release);
            s.cancel_capture(9);
            assert_eq!(s.capture_pending.load(Ordering::Acquire), 0);
            s.stop();
            assert!(s.take().is_none(), "stopped: the relay thread returns");
        }

        #[test]
        fn straight_rgba_unpremultiplies_and_swaps_channels() {
            assert_eq!(straight_rgba(&[10, 20, 30, 255]), [30, 20, 10, 255]);
            assert_eq!(straight_rgba(&[0, 0, 0, 0]), [0, 0, 0, 0]);
            assert_eq!(straight_rgba(&[64, 0, 0, 128]), [0, 0, 128, 128]);
        }

        /// D13 supersedes the timer-only editor: its own external BeginFrame, CPU paints,
        /// transparent. macOS only: building the CEF
        /// structs links libcef's string functions (see preview.rs's twin test).
        #[cfg(target_os = "macos")]
        #[test]
        fn editor_browser_is_cpu_paint_with_its_own_external_begin_frames() {
            let w = window_info();
            assert_eq!(w.windowless_rendering_enabled, 1);
            assert_eq!(w.shared_texture_enabled, 0);
            assert_eq!(w.external_begin_frame_enabled, 1);
            let b = browser_settings(10);
            assert_eq!(b.windowless_frame_rate, 10);
            assert_eq!(b.background_color, 0);
            assert_eq!(
                browser_settings(0).windowless_frame_rate,
                1,
                "hidden is was_hidden, not 0 fps"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use interprocess::local_socket::{GenericNamespaced, ListenerOptions, prelude::*};

    // Deliberately contains no native browser values, even through drop glue.
    struct RefusingBrowser;
    impl BrowserBackend for RefusingBrowser {
        fn next_deadline(&self) -> Option<Instant> {
            None
        }
        fn open(&mut self, _: &EditorConfig) -> Result<(), String> {
            Err(
                "unit backend refuses editor browser opens; use the real CEF integration suite"
                    .into(),
            )
        }
        fn close(&mut self) {}
        fn cap(&mut self, _: u8) {}
        fn capture(&mut self, _: u64) -> Result<(), String> {
            Err("no editor browser is open (unit backend)".into())
        }
        fn pump_hint(&mut self, _: i64, _: Instant) {}
        fn capture_timed_out(&mut self) -> Option<u64> {
            None
        }
        fn pump_if_due(&mut self) {}
        fn drive_frame(&self) -> Result<(), String> {
            Ok(())
        }
        fn shutdown(self, _: impl FnOnce()) {}
    }

    fn fake_engine() -> (String, interprocess::local_socket::Listener) {
        let name = format!(
            "np-editor-role-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let listener = ListenerOptions::new()
            .name(name.clone().to_ns_name::<GenericNamespaced>().unwrap())
            .create_sync()
            .unwrap();
        (name, listener)
    }

    #[test]
    fn control_unit_tests_use_the_cef_free_backend_not_the_real_wrapper() {
        let src = include_str!("editor.rs")
            .split("\nmod tests {\n")
            .last()
            .unwrap();
        let start = src
            .split("\n    fn start(")
            .nth(1)
            .unwrap()
            .split("\n    fn accept(")
            .next()
            .unwrap();
        assert!(
            start.contains("run_against_with_browser("),
            "the test loop must use the CEF-free backend seam"
        );
        assert!(!start.contains("EditorBrowser"));
        let no_socket = src
            .split("\n    fn no_engine_socket_is_a_plain_error_before_anything_starts()")
            .nth(1)
            .unwrap()
            .split("#[test]")
            .next()
            .unwrap();
        assert!(no_socket.contains("run_against_with_browser("));
        let main = include_str!("main.rs")
            .split("fn parses_the_editor_role_without_channel_or_slot()")
            .nth(1)
            .unwrap()
            .split("#[test]")
            .next()
            .unwrap();
        assert!(
            !main.contains("let err = run("),
            "parse coverage must not retain production run and CEF"
        );
        assert!(main.contains("editor::engine_environment()"));
    }

    fn start(name: &str, token: &str) -> std::thread::JoinHandle<Result<ExitCode, String>> {
        let (name, token) = (name.to_owned(), token.to_owned());
        std::thread::spawn(move || {
            run_against_with_browser(
                &name,
                token,
                "156.0.31".into(),
                "156.0.8078.100".into(),
                |_| RefusingBrowser,
            )
        })
    }

    fn accept(
        listener: &interprocess::local_socket::Listener,
        token: &str,
    ) -> interprocess::local_socket::Stream {
        let conn = listener.accept().unwrap();
        let hello: Up = proto::read_frame(&mut &conn).unwrap();
        let Up::Hello(hello) = hello else {
            panic!("first frame must be Hello, got {hello:?}");
        };
        hello.check(token).unwrap();
        let Hello::Renderer(r) = &hello else {
            panic!("an editor renderer says Hello::Renderer");
        };
        assert_eq!(r.proto, proto::PROTO_VERSION);
        assert_eq!(r.cef_version, "156.0.31");
        assert_eq!(r.chromium_version, "156.0.8078.100");
        assert_eq!(r.pid, std::process::id());
        conn
    }

    /// ADR 0145 §1/§12: the role says Hello with the launch token, answers pings and exits 0
    /// on Shutdown; nothing of the program renderer is set up on the way. Editor messages
    /// without an open browser are answered truthfully.
    #[test]
    fn says_hello_answers_pings_and_exits_on_shutdown() {
        let (name, listener) = fake_engine();
        let role = start(&name, "tok-1");
        let conn = accept(&listener, "tok-1");
        for seq in 1..=3u64 {
            proto::write_frame(&mut &conn, &Down::Ping { seq }).unwrap();
            let up: Up = proto::read_frame(&mut &conn).unwrap();
            assert!(
                matches!(up, Up::Pong(Pong { seq: s, .. }) if s == seq),
                "{up:?}"
            );
        }
        // A program-renderer message is ignored, not acted on, and the role stays up.
        proto::write_frame(&mut &conn, &Down::Role { active: true }).unwrap();
        proto::write_frame(&mut &conn, &Down::Ping { seq: 9 }).unwrap();
        let up: Up = proto::read_frame(&mut &conn).unwrap();
        assert!(matches!(up, Up::Pong(Pong { seq: 9, .. })), "{up:?}");
        // A capture or cap with no browser open fails plainly / is logged; close is an ack.
        proto::write_frame(&mut &conn, &Down::EditorCap { fps: 30 }).unwrap();
        proto::write_frame(&mut &conn, &Down::CaptureEditor { request: 4 }).unwrap();
        let up: Up = proto::read_frame(&mut &conn).unwrap();
        assert!(
            matches!(&up, Up::Event(Event::EditorCaptureFailed { request: 4, why }) if why.contains("no editor browser")),
            "{up:?}"
        );
        proto::write_frame(&mut &conn, &Down::CloseEditor).unwrap();
        let up: Up = proto::read_frame(&mut &conn).unwrap();
        assert!(matches!(up, Up::Event(Event::EditorClosed)), "{up:?}");
        // A bad page token never reaches CEF (E-046 alphabet), on every OS.
        let bad = proto::EditorConfig {
            url: "http://127.0.0.1:1/host/editor.html?session=l".into(),
            width: 1920,
            height: 1080,
            page_inc: 1,
            page_token: "t\"); alert(1); (\"".into(),
            cap_fps: 10,
            monitor: proto::MonitorConfig::default(),
        };
        proto::write_frame(&mut &conn, &Down::OpenEditor(bad)).unwrap();
        let up: Up = proto::read_frame(&mut &conn).unwrap();
        assert!(
            matches!(&up, Up::Event(Event::EditorFailed { why }) if why.contains("page token")),
            "{up:?}"
        );
        // Valid opens are explicitly refused by the unit backend, on every OS. This never
        // stands in for real browser startup or a successful paint/capture.
        {
            let cfg = proto::EditorConfig {
                url: "http://127.0.0.1:1/host/editor.html?session=l".into(),
                width: 1920,
                height: 1080,
                page_inc: 1,
                page_token: "t".into(),
                cap_fps: 10,
                monitor: proto::MonitorConfig::default(),
            };
            proto::write_frame(&mut &conn, &Down::OpenEditor(cfg)).unwrap();
            let up: Up = proto::read_frame(&mut &conn).unwrap();
            assert!(
                matches!(&up, Up::Event(Event::EditorFailed { why }) if why.contains("unit backend refuses")),
                "{up:?}"
            );
        }
        proto::write_frame(&mut &conn, &Down::Shutdown).unwrap();
        let code = role.join().unwrap().unwrap();
        assert_eq!(code, ExitCode::SUCCESS);
    }

    /// The engine going away ends the tree: no orphaned editor process.
    #[test]
    fn exits_when_the_engine_connection_closes() {
        let (name, listener) = fake_engine();
        let role = start(&name, "tok-2");
        let conn = accept(&listener, "tok-2");
        drop(conn);
        drop(listener);
        let code = role.join().unwrap().unwrap();
        assert_eq!(code, ExitCode::FAILURE);
    }

    #[test]
    fn no_engine_socket_is_a_plain_error_before_anything_starts() {
        let err = run_against_with_browser(
            "np-editor-role-nobody-listens",
            "t".into(),
            "1".into(),
            "2".into(),
            |_| RefusingBrowser,
        )
        .unwrap_err();
        assert!(err.contains("cannot reach the engine"), "{err}");
    }

    /// The actual wrapper retains its real loader refusal test, only on the dynamic-loading
    /// platform. Linux/Windows protocol unit coverage above never references this wrapper.
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_real_wrapper_refuses_missing_framework() {
        let (name, listener) = fake_engine();
        let role = std::thread::spawn(move || {
            run_against(
                &name,
                "tok-mac".into(),
                None,
                &std::env::temp_dir().join("np-editor-missing-framework"),
                "156.0.31".into(),
                "156.0.8078.100".into(),
            )
        });
        let conn = accept(&listener, "tok-mac");
        proto::write_frame(
            &mut &conn,
            &Down::OpenEditor(proto::EditorConfig {
                url: "http://127.0.0.1:1/host/editor.html?session=l".into(),
                width: 1920,
                height: 1080,
                page_inc: 1,
                page_token: "t".into(),
                cap_fps: 10,
                monitor: proto::MonitorConfig::default(),
            }),
        )
        .unwrap();
        let up: Up = proto::read_frame(&mut &conn).unwrap();
        assert!(
            matches!(&up, Up::Event(Event::EditorFailed { why }) if why.contains("CEF framework")),
            "{up:?}"
        );
        proto::write_frame(&mut &conn, &Down::Shutdown).unwrap();
        assert_eq!(role.join().unwrap().unwrap(), ExitCode::SUCCESS);
    }

    #[test]
    fn expired_ticket_drives_discard_only_paint_on_external_begin_frame_browser() {
        let src = include_str!("editor.rs");
        let drain = src
            .split("if gate.expire(now) {")
            .nth(1)
            .unwrap()
            .split("if gate.stalled(now)")
            .next()
            .unwrap();
        assert!(
            drain.contains("drop(gate)"),
            "CEF calls must run outside the pairing lock"
        );
        assert!(
            drain.contains("host.send_external_begin_frame()"),
            "invalidate alone cannot commit a paint when external frames own the browser"
        );
    }

    /// Structural separation (ADR 0145 §1): the editor module cannot name the paint ring, the
    /// program begin-frame path, the program browser's frame-rate switch or its shared state. It names
    /// `cef_host::Cef` only to start CEF and pump it; `open_program` is never called.
    #[test]
    fn editor_module_cannot_name_the_timing_path() {
        let src = include_str!("editor.rs");
        let code = format!(
            "{}\n{}",
            src.split("pub(super) mod tests").next().unwrap(),
            include_str!("editor/frame.rs")
                .split("#[cfg(test)]")
                .next()
                .unwrap()
        );
        assert!(
            code.contains("host.send_external_begin_frame()"),
            "D13 uses its own browser host"
        );
        assert!(
            code.contains("frame_gate: Mutex<frame::Gate<Slot>>"),
            "one editor-only pairing gate"
        );
        assert!(
            code.contains("wrap_render_handler!"),
            "the editor's own handlers are here"
        );
        for forbidden in [
            "noplayout_frames",
            "Writer",
            "crate::begin_frame",
            "open_program",
            "BeginFrameDue",
            "cef.shared",
            "set_frame_rate(",
        ] {
            assert!(
                !code.contains(forbidden),
                "editor.rs must not mention `{forbidden}`"
            );
        }
        assert!(
            code.contains("DUPLICATE-OF preview.rs (fold after PR #25)"),
            "the copied block carries franky's fold marker"
        );
    }
}
