//! The standby renderer's preview browser and its monitor (PLAN §2.3 "preview monitor" thread,
//! §2.4 CEF settings, §4.1 monitor socket; ADR 0124). One off-screen browser on the channel's
//! `/out/<ch>/preview` page, `windowless_frame_rate = 10` (D-056 option A, ADR 0124 amendment
//! 2026-12-13; 30 before), no external begin-frames, CPU `on_paint`. Its paints go into a
//! one-deep slot (newest wins) that the non-real-time preview-monitor thread downscales to the
//! monitor size, JPEGs (quality 80) and sends as `MonitorUp::Frame` on the monitor-only local
//! socket under credits, exactly like the output process's program tap. While nobody watches
//! the preview monitor the engine says so (`Down::PreviewVisible{false}`) and the browser is
//! paused (`was_hidden`: CEF stops compositing it; nothing is copied or encoded).
//!
//! Kept structurally apart from the program browser: this module imports nothing from the
//! frames crate (no paint ring, no begin-frame clock) and never sees the program browser's
//! shared state, so nothing here can reach the ring, the begin-frame thread or the program
//! browser's frame rate. `tests::preview_module_cannot_name_the_timing_path` checks the
//! source for it.

use crate::Wake;
use cef::rc::Rc as _;
use cef::*;
use noplayout_pixels::monitor::Monitor;
use noplayout_proto::{
    self as proto, Event, MonitorConfig, MonitorDown, MonitorFrame, MonitorSource, MonitorUp,
};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// `windowless_frame_rate` of the preview browser (PLAN §2.3; 10 since D-056 option A, ADR 0124
/// amendment 2026-12-13: CEF's OSR timer then drives the page's compositor and rAF at 10 fps;
/// graphics are time-based and the standby program page already runs at 10 fps).
pub const PREVIEW_FRAME_RATE: i32 = 10;
/// Preview paints are offered to the monitor at most this often. With 10 paints/s every timer
/// paint passes and only out-of-band extra paints (a resize, a resume repaint) are dropped
/// unencoded, so the preview monitor runs at ≈ 10 fps (PLAN §4.1). A time gate, not "every
/// n-th paint": a static preview (nothing cued, or a graphic at rest) paints once, and that one
/// paint must reach the monitor.
pub const PREVIEW_MIN_INTERVAL: Duration = Duration::from_millis(66);
/// How long `close_and_wait` pumps CEF for the preview browser to report itself closed.
const CLOSE_WAIT: Duration = Duration::from_secs(3);

/// The newest preview paint, waiting for the monitor thread.
struct Slot {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
    /// `on_paint` count at this paint (the monitor frame's `k`).
    seq: u64,
}

/// State shared between the preview browser's CEF callbacks (UI thread), the monitor threads
/// and the main loop. Nothing in here is reachable from the program browser's handlers.
pub struct PreviewShared {
    pub paints: AtomicU64,
    /// Paints not copied: no monitor client, no credit, or inside [`PREVIEW_MIN_INTERVAL`].
    pub skipped: AtomicU64,
    /// Monitor frames sent on the socket.
    pub sent: AtomicU64,
    /// Nanoseconds since `started` at the last paint (diagnostics only).
    last_paint_ns: AtomicU64,
    /// Nanoseconds since `started` at the last paint offered to the monitor (0: none yet).
    last_offer_ns: AtomicU64,
    started: Instant,
    width: AtomicU32,
    height: AtomicU32,
    slot: Mutex<Option<Slot>>,
    cv: Condvar,
    /// A monitor client is connected (its credits are in `credits`).
    connected: AtomicBool,
    credits: AtomicU32,
    /// `Preview::close` was called and CEF's `on_before_close` has not run yet (the browser
    /// still paints): nothing is copied or encoded meanwhile. Cleared by `Preview::open`.
    closing: AtomicBool,
    /// Nobody watches the preview monitor (`Down::PreviewVisible{false}`, D-056 option A): the
    /// browser is hidden to CEF, and a paint racing the hide is not copied; a slot taken while
    /// paused is dropped by the monitor thread. Cleared by `Preview::open` and on resume.
    paused: AtomicBool,
    /// The monitor threads stop (renderer shutdown).
    stop: AtomicBool,
    wake: Sender<Wake>,
}

impl PreviewShared {
    pub fn new(wake: Sender<Wake>) -> Arc<Self> {
        Arc::new(Self {
            paints: AtomicU64::new(0),
            skipped: AtomicU64::new(0),
            sent: AtomicU64::new(0),
            last_paint_ns: AtomicU64::new(0),
            last_offer_ns: AtomicU64::new(0),
            started: Instant::now(),
            width: AtomicU32::new(1920),
            height: AtomicU32::new(1080),
            slot: Mutex::new(None),
            cv: Condvar::new(),
            connected: AtomicBool::new(false),
            credits: AtomicU32::new(0),
            closing: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            wake,
        })
    }

    /// The preview is paused: nobody watches its monitor (the 1 Hz stats line).
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    /// Milliseconds since the last preview paint (`u64::MAX` before the first).
    pub fn ms_since_paint(&self) -> u64 {
        match self.last_paint_ns.load(Ordering::Relaxed) {
            0 => u64::MAX,
            at => (self.started.elapsed().as_nanos() as u64).saturating_sub(at) / 1_000_000,
        }
    }

    /// Nanoseconds since `started`.
    fn now_ns(&self) -> u64 {
        // Never 0: 0 means "no paint yet" in the atomics.
        (self.started.elapsed().as_nanos() as u64).max(1)
    }

    /// Whether a paint at `now_ns` is worth copying: the browser is neither closing nor paused,
    /// the relay socket is connected with a credit, and at least [`PREVIEW_MIN_INTERVAL`] has
    /// passed since the last paint offered (the first always is). Decided before the copy, so a
    /// closing preview (the first tens of milliseconds after `Role{active}`, R-D2 #3) and an
    /// unwatched one cost the UI thread nothing beyond the callback.
    fn wants(&self, now_ns: u64) -> bool {
        !self.closing.load(Ordering::Acquire)
            && !self.paused.load(Ordering::Acquire)
            && self.connected.load(Ordering::Relaxed)
            && self.credits.load(Ordering::Acquire) > 0
            && match self.last_offer_ns.load(Ordering::Relaxed) {
                0 => true,
                last => now_ns.saturating_sub(last) >= PREVIEW_MIN_INTERVAL.as_nanos() as u64,
            }
    }

    fn offer(&self, pixels: &[u8], width: u32, height: u32, seq: u64, now_ns: u64) {
        self.last_offer_ns.store(now_ns, Ordering::Relaxed);
        let mut g = self.slot.lock().unwrap_or_else(|p| p.into_inner());
        let slot = g.get_or_insert_with(|| Slot {
            pixels: Vec::new(),
            width,
            height,
            seq,
        });
        slot.pixels.clear();
        slot.pixels.extend_from_slice(pixels);
        slot.width = width;
        slot.height = height;
        slot.seq = seq;
        drop(g);
        self.cv.notify_one();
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

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.cv.notify_all();
    }
}

/// Connect to the engine's monitor socket as the channel's preview source, send `Hello`, and
/// start the credit reader and the preview-monitor (encode + send) threads. Returns once
/// connected. Called once at renderer start; frames flow only while a preview browser paints.
pub fn start_monitor(
    shared: Arc<PreviewShared>,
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
        .name("preview-credits".into())
        .spawn(move || {
            let mut rx = &*rx_stream;
            loop {
                match proto::read_frame::<_, MonitorDown>(&mut rx) {
                    Ok(MonitorDown::Credit { n }) => {
                        rx_shared.credits.fetch_add(n, Ordering::AcqRel);
                    }
                    Err(e) => {
                        eprintln!("noplayout-renderer: preview monitor socket closed ({e})");
                        rx_shared.connected.store(false, Ordering::Relaxed);
                        return;
                    }
                }
            }
        })?;
    shared.connected.store(true, Ordering::Relaxed);
    std::thread::Builder::new()
        .name("preview-monitor".into())
        .spawn(move || run_monitor(&shared, &stream, monitor))?;
    Ok(())
}

fn run_monitor(
    shared: &PreviewShared,
    stream: &interprocess::local_socket::Stream,
    cfg: MonitorConfig,
) {
    let mut mon = Monitor::new(cfg.width, cfg.height, cfg.quality);
    let mut tx = stream;
    while let Some(slot) = shared.take() {
        // A paint taken while the browser is closing is the promoted renderer's last picture:
        // never encoded, never sent (the relay would drop it anyway, R-D2 #2/#3). One taken
        // while paused is a picture nobody watches, and the relay has dropped its cached frame.
        if shared.closing.load(Ordering::Acquire)
            || shared.paused.load(Ordering::Acquire)
            || !shared.connected.load(Ordering::Relaxed)
        {
            shared.skipped.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        // Spend a credit before the encode: without one the paint is dropped unencoded.
        let got = shared
            .credits
            .try_update(Ordering::AcqRel, Ordering::Acquire, |c| c.checked_sub(1))
            .is_ok();
        if !got {
            shared.skipped.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        let jpeg = match mon.encode_opaque(&slot.pixels, slot.width, slot.height) {
            Ok(j) => j.to_vec(),
            Err(e) => {
                eprintln!("noplayout-renderer: preview monitor encode: {e}");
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
            eprintln!("noplayout-renderer: preview monitor send failed ({e}); preview monitor off");
            shared.connected.store(false, Ordering::Relaxed);
            return;
        }
        shared.sent.fetch_add(1, Ordering::Relaxed);
    }
}

/// `WindowInfo` of the preview browser: off-screen, CPU paints, **no** external begin-frames
/// (the preview free-runs on CEF's own timer whatever the program browser's drive mode).
pub fn window_info() -> WindowInfo {
    WindowInfo {
        windowless_rendering_enabled: 1,
        shared_texture_enabled: 0,
        external_begin_frame_enabled: 0,
        ..Default::default()
    }
}

/// `BrowserSettings` of the preview browser: [`PREVIEW_FRAME_RATE`] (10 fps), transparent (the
/// page itself is black in role `preview`, D-007), like the program browser's alpha rule (CEF
/// allows 0x00 or 0xFF).
pub fn browser_settings() -> BrowserSettings {
    BrowserSettings {
        windowless_frame_rate: PREVIEW_FRAME_RATE,
        background_color: 0,
        ..Default::default()
    }
}

/// The open preview browser.
pub struct Preview {
    browser: Browser,
    shared: Arc<PreviewShared>,
    /// This browser's own `on_before_close` flag (one per open: a late close of an earlier
    /// browser can never mark this one closed, R-D2 #5).
    closed: Arc<AtomicBool>,
}

impl Preview {
    /// Open the preview page at `url`, `width`×`height` (the channel format).
    pub fn open(
        shared: Arc<PreviewShared>,
        url: &str,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        shared.width.store(width, Ordering::Relaxed);
        shared.height.store(height, Ordering::Relaxed);
        shared.closing.store(false, Ordering::Release);
        // A fresh browser is visible until the engine says otherwise (`main.rs` applies the
        // stored `PreviewVisible` right after this returns).
        shared.paused.store(false, Ordering::Release);
        let closed = Arc::new(AtomicBool::new(false));
        let mut client = PreviewClientBuilder::build(shared.clone(), closed.clone());
        let browser = browser_host_create_browser_sync(
            Some(&window_info()),
            Some(&mut client),
            Some(&CefString::from(url)),
            Some(&browser_settings()),
            None,
            None,
        )
        .ok_or("CEF could not create the offscreen preview browser")?;
        if let Some(host) = browser.host() {
            host.set_audio_muted(1);
        }
        Ok(Self {
            browser,
            shared,
            closed,
        })
    }

    /// Ask CEF to close the browser; `on_before_close` follows inside a later pump. From here
    /// on its paints are not copied ([`PreviewShared::wants`]).
    pub fn close(&self) {
        self.shared.closing.store(true, Ordering::Release);
        if let Some(host) = self.browser.host() {
            host.close_browser(1);
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Whether anyone watches the preview monitor (`Down::PreviewVisible`, D-056 option A).
    /// Hidden: the `paused` gate closes first, so a paint racing the hide is not copied and a
    /// slot already taken is dropped, then CEF is told the browser is hidden (`was_hidden(1)`)
    /// and stops compositing it. Shown: the gate opens, then `was_hidden(0)`, after which CEF
    /// repaints the view once on its own even for a static page, so the relay (which dropped
    /// its cached frame at the pause) gets a fresh picture. Nothing here touches the program
    /// browser or its frame rate.
    pub fn set_visible(&self, visible: bool) {
        self.shared.paused.store(!visible, Ordering::Release);
        if let Some(host) = self.browser.host() {
            host.was_hidden(if visible { 0 } else { 1 });
        }
    }

    /// Close and pump CEF (through `pump`) until the browser is gone or [`CLOSE_WAIT`] passes:
    /// renderer shutdown, where `cef::shutdown` needs every browser closed first.
    pub fn close_and_wait(self, pump: impl Fn()) {
        self.close();
        let deadline = Instant::now() + CLOSE_WAIT;
        while !self.is_closed() && Instant::now() < deadline {
            pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        if !self.is_closed() {
            eprintln!("noplayout-renderer: preview browser did not close within 3 s");
        }
    }
}

wrap_render_handler! {
    struct PreviewOsr {
        shared: Arc<PreviewShared>,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                rect.x = 0;
                rect.y = 0;
                rect.width = self.shared.width.load(Ordering::Relaxed) as i32;
                rect.height = self.shared.height.load(Ordering::Relaxed) as i32;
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
            let now = s.now_ns();
            s.last_paint_ns.store(now, Ordering::Relaxed);
            if !s.wants(now) {
                s.skipped.fetch_add(1, Ordering::Relaxed);
                return;
            }
            let (w, h) = (width as u32, height as u32);
            let len = w as usize * h as usize * 4;
            // CEF's BGRA buffer is only valid inside this callback: one copy into the slot.
            // SAFETY: CEF guarantees `width * height * 4` readable bytes at `buffer`.
            let src = unsafe { std::slice::from_raw_parts(buffer, len) };
            s.offer(src, w, h, seq, now);
        }
    }
}

wrap_life_span_handler! {
    struct PreviewLifespan {
        closed: Arc<AtomicBool>,
    }

    impl LifeSpanHandler {
        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            self.closed.store(true, Ordering::Release);
        }
    }
}

wrap_load_handler! {
    struct PreviewLoads {
        shared: Arc<PreviewShared>,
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
            // A mirror role: no identity is injected (§2.14), the page registers token-less.
            let _ = self.shared.wake.send(Wake::Event(Event::PreviewLoaded {
                http_status: http_status_code,
            }));
        }
    }
}

wrap_display_handler! {
    struct PreviewConsole {
        shared: Arc<PreviewShared>,
    }

    impl DisplayHandler {
        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let text = message.map(|m| m.to_string()).unwrap_or_default();
            let error = level.get_raw() >= LogSeverity::ERROR.get_raw();
            // Named as the preview's so the program page's zero-error checks stay its own.
            let _ = self.shared.wake.send(Wake::Event(Event::Console {
                error,
                text: format!("preview: {text}"),
            }));
            0
        }
    }
}

wrap_request_handler! {
    struct PreviewRequests {
        shared: Arc<PreviewShared>,
    }

    impl RequestHandler {
        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: ::std::os::raw::c_int,
            _error_string: Option<&CefString>,
        ) {
            let _ = self.shared.wake.send(Wake::Event(Event::PreviewTerminated {
                status: format!("{status:?} (code {error_code})"),
            }));
        }
    }
}

wrap_client! {
    struct PreviewClientBuilder {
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

impl PreviewClientBuilder {
    fn build(shared: Arc<PreviewShared>, closed: Arc<AtomicBool>) -> Client {
        Self::new(
            PreviewOsr::new(shared.clone()),
            PreviewLifespan::new(closed),
            PreviewLoads::new(shared.clone()),
            PreviewConsole::new(shared.clone()),
            PreviewRequests::new(shared),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR 0124 §1 as amended 2026-12-13 (D-056 option A): the preview browser free-runs at
    /// 10 fps on CEF's timer (30 before the amendment) and never takes an external begin-frame;
    /// CPU paints, transparent like the program browser. The 66 ms gate stays: with 10 paints/s
    /// it only drops out-of-band extra paints, so the monitor runs at ≈ 10 fps.
    /// macOS only: building `WindowInfo`/`BrowserSettings` links libcef's string functions (their
    /// `CefString` fields), and the Linux/Windows test binaries run without libcef beside them
    /// (CI: "libcef.so: cannot open shared object file"). macOS loads CEF at run time.
    #[cfg(target_os = "macos")]
    #[test]
    fn preview_browser_is_10_fps_cpu_paint_without_external_begin_frames() {
        let w = window_info();
        assert_eq!(w.windowless_rendering_enabled, 1);
        assert_eq!(w.shared_texture_enabled, 0);
        assert_eq!(w.external_begin_frame_enabled, 0);
        let b = browser_settings();
        assert_eq!(b.windowless_frame_rate, 10, "D-056 option A cap");
        assert_eq!(PREVIEW_FRAME_RATE, 10);
        assert_eq!(b.background_color, 0);
        assert_eq!(
            PREVIEW_MIN_INTERVAL,
            Duration::from_millis(66),
            "unchanged: 10 paints/s pass it, extra out-of-band paints are dropped"
        );
    }

    /// Structural separation (ADR 0124 §1): the preview module cannot name the paint ring,
    /// the begin-frame path, the program browser's frame-rate switch or the program browser's
    /// shared state. The program handlers live in the CEF host module; this file is the only
    /// home of the preview's, and it holds no reference into them.
    #[test]
    fn preview_module_cannot_name_the_timing_path() {
        let src = include_str!("preview.rs");
        // Everything from the test module on is excluded: the checks themselves name the words.
        let code = src.split("#[cfg(test)]").next().unwrap();
        assert!(
            code.contains("wrap_render_handler!"),
            "the preview's own handlers are here"
        );
        for forbidden in [
            "noplayout_frames",
            "Writer",
            "send_external_begin_frame",
            "set_windowless_frame_rate",
            "BeginFrameDue",
            "cef_host::",
            "invalidate(",
        ] {
            assert!(
                !code.contains(forbidden),
                "preview.rs must not mention `{forbidden}`"
            );
        }
    }

    /// The paint slot copies only for a connected client with a credit, at most one paint per
    /// [`PREVIEW_MIN_INTERVAL`] (the first one always: a static page paints once), and the
    /// newest paint replaces an unread one.
    #[test]
    fn paints_are_copied_only_when_wanted_and_newest_wins() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let s = PreviewShared::new(tx);
        let ms = |n: u64| n * 1_000_000;
        assert!(!s.wants(ms(1)), "no client connected");
        s.connected.store(true, Ordering::Relaxed);
        assert!(!s.wants(ms(1)), "no credit");
        s.credits.store(2, Ordering::Release);
        assert!(s.wants(ms(1)), "the first paint is always offered");
        // Closing (R-D2 #3): nothing is copied however fresh the credit; a slot already taken
        // is dropped by the monitor thread (checked there by the same flag).
        s.closing.store(true, Ordering::Release);
        assert!(!s.wants(ms(1)), "a closing preview copies nothing");
        s.closing.store(false, Ordering::Release);
        // Paused (D-056 option A, no viewer): a paint racing the hide is not copied either; a
        // slot already taken is dropped by the monitor thread (the same flag, like `closing`).
        s.paused.store(true, Ordering::Release);
        assert!(!s.wants(ms(1)), "a paused preview copies nothing");
        s.paused.store(false, Ordering::Release);
        assert!(s.wants(ms(1)), "resumed: the next paint is copied");
        s.offer(&[1, 2, 3, 4], 1, 1, 1, ms(1));
        assert!(
            !s.wants(ms(40)),
            "inside the 66 ms interval: dropped unencoded"
        );
        assert!(s.wants(ms(70)));
        s.offer(&[5, 6, 7, 8], 1, 1, 3, ms(70));
        let slot = s.take().unwrap();
        assert_eq!((slot.seq, slot.pixels.as_slice()), (3, &[5u8, 6, 7, 8][..]));
        assert_eq!(
            s.ms_since_paint(),
            u64::MAX,
            "no CEF paint seen in a unit test"
        );
        s.stop();
        assert!(s.take().is_none(), "stopped: the monitor thread returns");
    }
}
