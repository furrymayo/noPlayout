//! Everything that touches CEF: library loading, subprocess dispatch, `initialize`, the program
//! browser (transparent OSR, PLAN §2.4) and shutdown. Kept apart from the control logic in
//! `main.rs`; CEF calls back into the main loop only through [`Wake`] messages.

use crate::Wake;
use cef::rc::Rc as _;
use cef::*;
use noplayout_frames::{Writer, clock};
use noplayout_proto::{DriveMode, Event, RendererConfig};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// CEF version string of the headers this binary was built against, e.g.
/// `156.0.31+ge603d97+chromium-156.0.8078.100`. `api_hash` at start-up refuses a libcef from a
/// different API version, so this is also the version that runs.
pub const CEF_VERSION_FULL: &str = {
    let bytes = cef::sys::CEF_VERSION;
    // Strip the trailing NUL of the C string constant.
    match std::str::from_utf8(bytes.split_last().expect("CEF_VERSION is not empty").1) {
        Ok(s) => s,
        Err(_) => panic!("CEF_VERSION is not UTF-8"),
    }
};

/// Upper bound between message-loop turns when CEF schedules nothing (CEF's own guidance for
/// `external_message_pump` is a 1/30 s fallback).
pub const PUMP_FALLBACK: Duration = Duration::from_millis(33);

/// `true` when Chromium launched this executable as one of its helper subprocesses.
pub fn is_subprocess(args: &[String]) -> bool {
    args.iter().skip(1).any(|a| a.starts_with("--type="))
}

/// Environment switch for the compositor pin (ADR 0085): `1` appends Chromium's
/// `--run-all-compositor-stages-before-draw`, so every begin-frame's draw waits for that
/// begin-frame's own main-thread commit. Blink then cannot draw a stale tree at a deadline and
/// slip into its main-thread high-latency mode, where each paint carries the *previous*
/// begin-frame's content for a stretch (the S1a lag-band ratchet: the output cannot see it in
/// arrival times). A slow main frame then costs a late paint (one hold, one catch-up) instead
/// of a lasting one-period offset. The bare parse default stays off (CI, test binaries, other
/// platforms); the engine supplies the first-air default on macOS arm64 (`1`, ADR 0109, on the
/// D-043 evidence), so a renderer launched by the engine there runs pinned unless the engine's
/// environment set the knob explicitly. The kit records it per row.
pub const ENV_CEF_PIN_FRAMES: &str = "NOPLAYOUT_CEF_PIN_FRAMES";

/// The Chromium switches the compositor pin appends, in order (ADR 0085, ADR 0113).
///
/// `run-all-compositor-stages-before-draw` is the pin itself. `disable-threaded-animation` runs
/// Web Animations and CSS animations on Blink's main thread instead of the compositor thread.
/// Without it, under the pin, Blink gets no further main frame once a compositor-thread animation
/// is running: `document.timeline` freezes, a new `requestAnimationFrame` never fires and
/// `Animation.finished` never resolves, so a graphic whose `play` awaits its intro times out (504
/// at the host's 5 s method timeout; D-049, every Basketball graphic, measured with a CDP sampler
/// on CEF 156). Chromium's own begin-frame-controlled mode (`--deterministic-mode`) sets the two
/// together. The pin-off path appends neither.
pub const PIN_SWITCHES: &[&str] = &[
    "run-all-compositor-stages-before-draw",
    "disable-threaded-animation",
];

/// The switches to append for a pin setting: [`PIN_SWITCHES`] when on, none when off.
pub fn pin_switches(pin: bool) -> &'static [&'static str] {
    if pin { PIN_SWITCHES } else { &[] }
}

pub fn pin_frames_from_env() -> bool {
    matches!(
        std::env::var(ENV_CEF_PIN_FRAMES)
            .ok()
            .as_deref()
            .map(str::trim),
        Some("1" | "true" | "on")
    )
}

/// Chromium's background services, off in the browser process (ADR 0102). CEF 156 runs the
/// Chrome runtime, whose component updater, variations/metrics uploads, sync, domain
/// reliability and the optimization guide's on-device model all do work on the UI thread at
/// moments of their own (the on-device model service start 3 minutes after launch is the S1a
/// event at t+179.5 s on the M2 mini). Every name below is a `chrome/common/chrome_switches.h`
/// constant in Chromium 156 (`chrome_browser_main.cc` skips `RegisterComponentsForUpdate` on
/// `disable-component-update`; the variations service takes `disable-background-networking`).
/// Page networking (the OGraf host page on the engine's loopback port) is untouched.
pub const QUIET_SWITCHES: &[&str] = &[
    "disable-background-networking",
    "disable-component-update",
    "disable-sync",
    "disable-default-apps",
    "disable-domain-reliability",
    "metrics-recording-only",
    "no-first-run",
    "no-default-browser-check",
];

/// `optimization-guide-performance-class` (`performance_class.cc`,
/// `kOverridePerformanceClassSwitch`): with a value the `PerformanceClassifier` is complete at
/// construction and never schedules its 3-minute benchmark, which is what starts the
/// `on_device_model` service. `8` is `OnDeviceModelPerformanceClass::kGpuBlocked`
/// (`optimization_guide_enums.h`), the class Chrome for Testing assumes: no model download.
pub const QUIET_SWITCHES_WITH_VALUE: &[(&str, &str)] =
    &[("optimization-guide-performance-class", "8")];

/// Features merged into `--disable-features` (never replacing what CEF already put there):
/// `OptimizationGuideModelExecution` (the on-device model path, `optimization_guide_features.cc`),
/// `OptimizationHints` (the hints store and fetcher, the `OptimizationHints` cache directory),
/// `MediaRouter` (Cast and DIAL sink discovery, mDNS; `media_router_feature.cc`),
/// `SegmentationPlatform` (`segmentation_platform/public/features.cc`: with it off the factory
/// returns `DummySegmentationPlatformService`, so there is no `StorageService` and its
/// `ExecuteDatabaseMaintenanceTasks`, posted with a 30 s delay, which held the browser UI thread
/// 10–14 ms at t+30 s in every traced row and was the t+29.8 s stall of S1a runs 2–3, is never
/// posted) and `SegmentationPlatformUkmEngine` (the service's separate UKM SQLite database:
/// `InitDatabase` at start-up and a UI-posted cleanup task at t+120 s).
///
/// Every entry is a feature's **registered name**, not its C++ identifier: `--disable-features`
/// ignores unknown names without a word. A 2-argument `BASE_FEATURE(kFoo, …)` registers `Foo`;
/// the 3-argument form registers the string it is given, which is how
/// `kSegmentationPlatformFeature` is `"SegmentationPlatform"` and why the entry
/// `SegmentationPlatformFeature` (kits m1-91 … m1-150) did nothing (ADR 0104 §Correction
/// 2026-12-04). Audited at Chromium `156.0.8078.100`: `kOptimizationGuideModelExecution`,
/// `kOptimizationHints` (`optimization_guide_features.cc`), `kMediaRouter`
/// (`media_router_feature.cc`), `kSegmentationPlatformUkmEngine` and `kMacAppCodeSignClone`
/// (`code_sign_clone_manager.mm`, ADR 0105) are all 2-argument declarations.
pub const QUIET_DISABLED_FEATURES: &[&str] = &[
    "OptimizationGuideModelExecution",
    "OptimizationHints",
    "MediaRouter",
    "SegmentationPlatform",
    "SegmentationPlatformUkmEngine",
];

const DISABLE_FEATURES: &str = "disable-features";

/// Merge rule for `--disable-features`: keep every entry already there (CEF adds its own,
/// e.g. `GlicActorUi`), add ours once each. An entry is matched by its feature name, before
/// any `<trial` or `:params` suffix.
pub fn merge_features(existing: &str, add: &[&str]) -> String {
    let name = |s: &str| s.split(['<', ':']).next().unwrap_or(s).to_owned();
    let mut out: Vec<String> = existing
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    for f in add {
        if !out.iter().any(|e| name(e) == *f) {
            out.push((*f).to_owned());
        }
    }
    out.join(",")
}

/// Append the quiet switches to the browser process's command line and return the one-line
/// record of what was appended (logged so the kit's `engine.log` proves what ran).
fn append_quiet_switches(command_line: &CommandLine) -> String {
    let mut listed: Vec<String> = Vec::new();
    for switch in QUIET_SWITCHES {
        command_line.append_switch(Some(&(*switch).into()));
        listed.push((*switch).to_owned());
    }
    for (switch, value) in QUIET_SWITCHES_WITH_VALUE {
        command_line.append_switch_with_value(Some(&(*switch).into()), Some(&(*value).into()));
        listed.push(format!("{switch}={value}"));
    }
    let key: CefString = DISABLE_FEATURES.into();
    let existing = if command_line.has_switch(Some(&key)) != 0 {
        CefString::from(&command_line.switch_value(Some(&key))).to_string()
    } else {
        String::new()
    };
    let merged = merge_features(&existing, QUIET_DISABLED_FEATURES);
    // Chromium reads the last value of a repeated switch; CEF's own merge removes first too.
    command_line.remove_switch(Some(&key));
    command_line.append_switch_with_value(Some(&key), Some(&merged.as_str().into()));
    listed.push(format!(
        "{DISABLE_FEATURES}={merged} (merged with: {})",
        if existing.is_empty() {
            "none"
        } else {
            &existing
        }
    ));
    for (switch, value) in extra_switches_from_env() {
        match value {
            Some(v) => {
                command_line.append_switch_with_value(
                    Some(&switch.as_str().into()),
                    Some(&v.as_str().into()),
                );
                listed.push(format!("{switch}={v} (extra)"));
            }
            None => {
                command_line.append_switch(Some(&switch.as_str().into()));
                listed.push(format!("{switch} (extra)"));
            }
        }
    }
    listed.join(", ")
}

/// Diagnostics only: `NOPLAYOUT_CEF_EXTRA_SWITCHES` holds whitespace-separated Chromium switches
/// (`name` or `name=value`, with or without the leading `--`) appended to the browser process's
/// command line after the quiet set. The S1a attribution uses it for Chromium's own trace
/// (`trace-startup=... trace-startup-duration=... trace-startup-file=...`), which names the UI
/// thread's tasks at the times the renderer logged a late begin-frame. Never set by the engine
/// or the kit's timing rows; the startup line logs every switch it added (`(extra)`).
pub fn extra_switches_from_env() -> Vec<(String, Option<String>)> {
    std::env::var("NOPLAYOUT_CEF_EXTRA_SWITCHES")
        .ok()
        .map(|s| parse_extra_switches(&s))
        .unwrap_or_default()
}

pub fn parse_extra_switches(s: &str) -> Vec<(String, Option<String>)> {
    s.split_whitespace()
        .map(|tok| tok.trim_start_matches("--"))
        .filter(|tok| !tok.is_empty())
        .map(|tok| match tok.split_once('=') {
            Some((k, v)) => (k.to_owned(), Some(v.to_owned())),
            None => (tok.to_owned(), None),
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn mac_bundle_paths(exe: &Path) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let macos = exe.parent().ok_or("renderer executable has no parent")?;
    let contents = macos
        .parent()
        .ok_or("renderer executable has no Contents directory")?;
    let app = contents
        .parent()
        .ok_or("renderer executable has no app bundle")?;
    if !exe.is_absolute()
        || !macos.ends_with("MacOS")
        || !contents.ends_with("Contents")
        || app.extension().is_none_or(|e| e != "app")
    {
        return Err("macOS renderer must run from an absolute .app/Contents/MacOS path".into());
    }
    // CEF's defaults point at the OUTERMOST app (the Tauri shell in a product bundle).
    // Use the renderer's own bundle for helper discovery and framework resources (R6).
    Ok((
        app.to_path_buf(),
        app.join("Contents/Frameworks/Chromium Embedded Framework.framework"),
    ))
}

#[cfg(target_os = "macos")]
fn load_framework(helper: bool) -> Result<library_loader::LibraryLoader, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find own executable: {e}"))?;
    // LibraryLoader panics if the framework path does not exist; check first so an unbundled
    // run gets a plain message instead.
    let dir = exe.parent().ok_or("executable has no parent directory")?;
    let framework = if helper {
        dir.join("../../..")
    } else {
        dir.join("../Frameworks")
    }
    .join("Chromium Embedded Framework.framework");
    if !framework.exists() {
        return Err(format!(
            "the CEF framework was not found next to {} (expected {}); on macOS the renderer \
             must run from its app bundle: build it with `cargo xtask bundle`",
            exe.display(),
            framework.display()
        ));
    }
    let loader = library_loader::LibraryLoader::new(&exe, helper);
    if !loader.load() {
        return Err(format!(
            "could not load the CEF framework at {}",
            framework.display()
        ));
    }
    Ok(loader)
}

/// Entry point for CEF helper subprocesses (renderer, GPU, utility...).
pub fn run_subprocess() -> ExitCode {
    let args = args::Args::new();

    #[cfg(target_os = "macos")]
    let _sandbox = {
        let mut sandbox = cef::sandbox::Sandbox::new();
        sandbox.initialize(args.as_main_args());
        sandbox
    };
    #[cfg(target_os = "macos")]
    let _loader = match load_framework(true) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("noplayout-renderer helper: {e}");
            return ExitCode::FAILURE;
        }
    };

    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let mut app = RendererAppBuilder::build(RendererApp { wake: None });
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    ExitCode::from(u8::try_from(code.clamp(0, 255)).unwrap_or(1))
}

/// State shared between CEF's callbacks (UI thread) and the main loop.
pub struct Shared {
    pub paints: AtomicU64,
    pub last_paint_ns: AtomicU64,
    /// Paints that did not fit the ring (wrong size) or found no slot.
    pub paints_dropped: AtomicU64,
    pub width: AtomicU32,
    pub height: AtomicU32,
    pub ring: Mutex<Option<Writer>>,
    /// Single-use page identity, injected after the main frame loads (E-046).
    pub launch: Mutex<Option<(u64, String)>>,
    pub closed: AtomicBool,
    pub wake: Sender<Wake>,
}

/// The browser process's CEF with at most one program browser.
pub struct Cef {
    pub shared: Arc<Shared>,
    browser: Option<Browser>,
    #[cfg(target_os = "macos")]
    _loader: library_loader::LibraryLoader,
}

impl Cef {
    pub fn start(cache_dir: &Path, wake: Sender<Wake>) -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        let loader = load_framework(false)?;

        let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
        let args = args::Args::new();
        let mut app = RendererAppBuilder::build(RendererApp {
            wake: Some(wake.clone()),
        });
        let ret = execute_process(
            Some(args.as_main_args()),
            Some(&mut app),
            std::ptr::null_mut(),
        );
        if ret != -1 {
            return Err(format!(
                "CEF treated the browser process as a subprocess (code {ret})"
            ));
        }

        std::fs::create_dir_all(cache_dir)
            .map_err(|e| format!("cannot create {}: {e}", cache_dir.display()))?;
        let cache = cache_dir
            .canonicalize()
            .map_err(|e| format!("cannot resolve {}: {e}", cache_dir.display()))?;
        // TODO(M2): PLAN §2.4 runs CEF's own loop on Windows/Linux; M1 uses the scheduled
        // external pump on every OS (one code path while the drive modes are measured).
        let settings = Settings {
            windowless_rendering_enabled: 1,
            external_message_pump: 1,
            // The Windows sandbox needs the bootstrap executable and Linux needs a SUID helper;
            // both are packaging work (M6). macOS helpers run sandboxed (see run_subprocess).
            // TODO(M6): sandbox on Windows and Linux. (STATUS.md, "M0 limits")
            no_sandbox: i32::from(!cfg!(target_os = "macos")),
            root_cache_path: CefString::from(cache.to_string_lossy().as_ref()),
            log_severity: LogSeverity::WARNING,
            ..Default::default()
        };
        #[cfg(target_os = "macos")]
        let settings = {
            let mut settings = settings;
            let exe = std::env::current_exe()
                .map_err(|e| format!("cannot find renderer executable: {e}"))?;
            let (app, framework) = mac_bundle_paths(&exe)?;
            settings.main_bundle_path = CefString::from(app.to_string_lossy().as_ref());
            settings.framework_dir_path = CefString::from(framework.to_string_lossy().as_ref());
            settings
        };
        if initialize(
            Some(args.as_main_args()),
            Some(&settings),
            Some(&mut app),
            std::ptr::null_mut(),
        ) != 1
        {
            return Err(format!(
                "CEF failed to initialise (exit code {})",
                get_exit_code()
            ));
        }
        Ok(Self {
            shared: Arc::new(Shared {
                paints: AtomicU64::new(0),
                last_paint_ns: AtomicU64::new(0),
                paints_dropped: AtomicU64::new(0),
                width: AtomicU32::new(1920),
                height: AtomicU32::new(1080),
                ring: Mutex::new(None),
                launch: Mutex::new(None),
                closed: AtomicBool::new(false),
                wake,
            }),
            browser: None,
            #[cfg(target_os = "macos")]
            _loader: loader,
        })
    }

    /// Create the ring and open the program browser (PLAN §2.4). Replaces any earlier browser.
    pub fn open_program(&mut self, cfg: &RendererConfig) -> Result<(), String> {
        if !cfg
            .page_token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("page token has characters outside [A-Za-z0-9_-]".into());
        }
        let (w, h) = (cfg.format.width, cfg.format.height);
        let writer = Writer::create(&cfg.ring, cfg.page_inc, w, h)
            .map_err(|e| format!("cannot create paint ring {}: {e}", cfg.ring))?;
        *self.shared.ring.lock().unwrap_or_else(|p| p.into_inner()) = Some(writer);
        self.shared.width.store(w, Ordering::Relaxed);
        self.shared.height.store(h, Ordering::Relaxed);
        *self.shared.launch.lock().unwrap_or_else(|p| p.into_inner()) =
            Some((cfg.page_inc, cfg.page_token.clone()));

        let rate = clock::Rate {
            num: cfg.format.rate_num,
            den: cfg.format.rate_den,
        };
        let window_info = WindowInfo {
            windowless_rendering_enabled: 1,
            shared_texture_enabled: 0,
            external_begin_frame_enabled: i32::from(cfg.mode == DriveMode::A),
            ..Default::default()
        };
        let browser_settings = BrowserSettings {
            windowless_frame_rate: frame_rate(cfg.mode, cfg.active, rate),
            // Fully transparent background: graphics are keyed (IDEA §4). CEF allows only
            // 0x00 or 0xFF alpha.
            background_color: 0,
            ..Default::default()
        };
        let mut client = RendererClientBuilder::build(self.shared.clone());
        if let Some(old) = self.browser.take()
            && let Some(host) = old.host()
        {
            host.close_browser(1);
        }
        self.shared.closed.store(false, Ordering::Release);
        let browser = browser_host_create_browser_sync(
            Some(&window_info),
            Some(&mut client),
            Some(&CefString::from(cfg.url.as_str())),
            Some(&browser_settings),
            None,
            None,
        )
        .ok_or("CEF could not create the offscreen program browser")?;
        if let Some(host) = browser.host() {
            // Audio is a v1 non-goal.
            host.set_audio_muted(1);
        }
        self.browser = Some(browser);
        Ok(())
    }

    fn host(&self) -> Option<BrowserHost> {
        self.browser.as_ref().and_then(|b| b.host())
    }

    /// Mode A: one external begin-frame (called on the UI thread).
    pub fn begin_frame(&self) {
        if let Some(h) = self.host() {
            h.send_external_begin_frame();
        }
    }

    /// Paint probe (E-057): ask for a full-view repaint whatever the damage.
    pub fn invalidate(&self) {
        if let Some(h) = self.host() {
            h.invalidate(PaintElementType::VIEW);
        }
    }

    /// Mode B promotion/demotion: `ceil(fps)` when active, 10 when standby.
    pub fn set_frame_rate(&self, mode: DriveMode, active: bool, rate: clock::Rate) {
        if let Some(h) = self.host() {
            h.set_windowless_frame_rate(frame_rate(mode, active, rate));
        }
    }

    /// Run script in the program page's main frame.
    pub fn run_script(&self, code: &str) {
        if let Some(f) = self.browser.as_ref().and_then(|b| b.main_frame()) {
            f.execute_java_script(Some(&CefString::from(code)), None, 0);
        }
    }

    /// Run one slice of CEF's message loop.
    pub fn pump(&self) {
        do_message_loop_work();
    }

    pub fn has_program(&self) -> bool {
        self.browser.is_some()
    }

    /// Close the browser, let CEF finish, and shut CEF down.
    pub fn shutdown(mut self) {
        if let Some(host) = self.host() {
            host.close_browser(1);
            let deadline = Instant::now() + Duration::from_secs(3);
            while !self.shared.closed.load(Ordering::Acquire) && Instant::now() < deadline {
                do_message_loop_work();
                std::thread::sleep(Duration::from_millis(5));
            }
            if !self.shared.closed.load(Ordering::Acquire) {
                eprintln!(
                    "noplayout-renderer: browser did not close within 3 s; shutting CEF down"
                );
            }
        }
        // A few more turns let CEF release the browser before shutdown.
        for _ in 0..10 {
            do_message_loop_work();
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(self.browser.take());
        cef::shutdown();
    }
}

/// `windowless_frame_rate` per PLAN §2.4. In mode A CEF paints on begin-frames and ignores it.
fn frame_rate(mode: DriveMode, active: bool, rate: clock::Rate) -> i32 {
    match (mode, active) {
        (DriveMode::B, false) => 10,
        _ => i32::try_from(rate.ceil_fps()).unwrap_or(60),
    }
}

#[derive(Clone)]
struct RendererApp {
    wake: Option<Sender<Wake>>,
}

wrap_app! {
    struct RendererAppBuilder {
        app: RendererApp,
    }

    impl App {
        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefStringUtf16>,
            command_line: Option<&mut CommandLine>,
        ) {
            let Some(command_line) = command_line else {
                return;
            };
            for switch in ["no-startup-window", "noerrdialogs", "hide-crash-restore-bubble"] {
                command_line.append_switch(Some(&switch.into()));
            }
            // No keychain prompts from a headless renderer on macOS.
            if cfg!(target_os = "macos") {
                command_line.append_switch(Some(&"use-mock-keychain".into()));
                // No bundle copy in $TMPDIR/../X per launch (ADR 0105). Merge into any
                // --disable-features already given: the last copy of a switch wins.
                let name = CefString::from("disable-features");
                let given = CefStringUtf16::from(&command_line.switch_value(Some(&name)));
                let value = with_feature_disabled(&given.to_string(), CODE_SIGN_CLONE_FEATURE);
                command_line.append_switch_with_value(Some(&name), Some(&value.as_str().into()));
            }
            // Compositor pin (ADR 0085) and its main-thread animations (ADR 0113). Chromium
            // copies these cc switches to the renderer processes it launches; the helpers see
            // the same environment and add them too.
            for switch in pin_switches(pin_frames_from_env()) {
                command_line.append_switch(Some(&(*switch).into()));
            }
            // Background services off (ADR 0102): browser process only (empty process type);
            // Chromium hands `--disable-features` to the processes it launches itself.
            if process_type.is_none_or(|t| t.as_slice().is_none()) {
                let listed = append_quiet_switches(command_line);
                eprintln!("noplayout-renderer: chromium switches: {listed}");
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            self.app
                .wake
                .clone()
                .map(PumpScheduler::new)
        }
    }
}

/// Chromium's macOS feature (in CEF 156's chrome layer) that clones the whole app bundle (332 MB
/// for the dev renderer) into
/// `$TMPDIR/../X/org.noplayout.renderer.code_sign_clone/code_sign_clone.*` at every launch. A
/// `--type=code-sign-clone-cleanup` helper removes the clone after a normal exit only, so every
/// renderer that is killed (supervisor recycles, fault injection, test harnesses) left one behind.
const CODE_SIGN_CLONE_FEATURE: &str = "MacAppCodeSignClone";

/// `list` (a comma-separated `--disable-features` value, possibly empty) with `feature` in it.
fn with_feature_disabled(list: &str, feature: &str) -> String {
    let mut features: Vec<&str> = list.split(',').filter(|f| !f.is_empty()).collect();
    if !features.contains(&feature) {
        features.push(feature);
    }
    features.join(",")
}

impl RendererAppBuilder {
    fn build(app: RendererApp) -> App {
        Self::new(app)
    }
}

wrap_browser_process_handler! {
    struct PumpScheduler {
        wake: Sender<Wake>,
    }

    impl BrowserProcessHandler {
        // May be called from any thread; the main loop turns it into a deadline.
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            let _ = self.wake.send(Wake::Pump(delay_ms, Instant::now()));
        }
    }
}

wrap_render_handler! {
    struct OsrHandler {
        shared: Arc<Shared>,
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
            let painted_at = clock::mono_ns();
            if type_ != PaintElementType::VIEW || buffer.is_null() || width <= 0 || height <= 0 {
                return;
            }
            let s = &self.shared;
            s.paints.fetch_add(1, Ordering::Relaxed);
            s.last_paint_ns.store(painted_at, Ordering::Relaxed);
            let (w, h) = (width as u32, height as u32);
            let len = w as usize * h as usize * 4;
            let mut ring = s.ring.lock().unwrap_or_else(|p| p.into_inner());
            let Some(writer) = ring.as_mut() else {
                return; // no Configure yet (self-test): counting is all
            };
            // CEF's buffer is BGRA, premultiplied, upper-left origin, tightly packed, and only
            // valid inside this callback: the one mandatory copy goes straight into the ring.
            if writer.slot_len() < len {
                s.paints_dropped.fetch_add(1, Ordering::Relaxed);
                return;
            }
            let Some(mut slot) = writer.begin() else {
                s.paints_dropped.fetch_add(1, Ordering::Relaxed);
                return;
            };
            // SAFETY: CEF guarantees `width * height * 4` readable bytes at `buffer`.
            let src = unsafe { std::slice::from_raw_parts(buffer, len) };
            slot.pixels()[..len].copy_from_slice(src);
            // The ring stamp is taken *after* the copy, right before publish (ADR 0085): the
            // selector's guard (`painted_at ≤ T_k − 1 ms`) then means the paint is READY when
            // the pacer looks at `T_k`. Stamped at entry, a 1080p copy of 1–2 ms could leave a
            // paint "in time" but not yet published, and the slot would hold for nothing.
            // `last_paint_ns` above keeps the entry time for this process's own diagnostics.
            slot.publish(clock::mono_ns(), w, h, w * 4);
        }
    }
}

wrap_life_span_handler! {
    struct Lifespan {
        shared: Arc<Shared>,
    }

    impl LifeSpanHandler {
        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            self.shared.closed.store(true, Ordering::Release);
        }
    }
}

wrap_load_handler! {
    struct Loads {
        shared: Arc<Shared>,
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
            // Hand the page its identity once, by script, never in the URL (E-046). The
            // token's alphabet was checked in `open_program`.
            let launch = self.shared.launch.lock().unwrap_or_else(|p| p.into_inner()).take();
            if let Some((inc, token)) = launch {
                let code = format!(
                    "window.noplayoutLaunch && window.noplayoutLaunch({{inc:{inc},token:\"{token}\"}})"
                );
                frame.execute_java_script(Some(&CefString::from(code.as_str())), None, 0);
            }
            let _ = self.shared.wake.send(Wake::Event(Event::PageLoaded {
                http_status: http_status_code,
            }));
        }
    }
}

wrap_display_handler! {
    struct Console {
        shared: Arc<Shared>,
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
            let _ = self.shared.wake.send(Wake::Event(Event::Console { error, text }));
            0
        }
    }
}

wrap_request_handler! {
    struct Requests {
        shared: Arc<Shared>,
    }

    impl RequestHandler {
        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: ::std::os::raw::c_int,
            _error_string: Option<&CefString>,
        ) {
            let _ = self.shared.wake.send(Wake::Event(Event::PageTerminated {
                status: format!("{status:?} (code {error_code})"),
            }));
        }
    }
}

wrap_client! {
    struct RendererClientBuilder {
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

impl RendererClientBuilder {
    fn build(shared: Arc<Shared>) -> Client {
        Self::new(
            OsrHandler::new(shared.clone()),
            Lifespan::new(shared.clone()),
            Loads::new(shared.clone()),
            Console::new(shared.clone()),
            Requests::new(shared),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "macos")]
    fn cef_paths_use_the_inner_renderer_bundle_not_the_outer_tauri_app() {
        for app in [
            "/Applications/noPlayout.app/Contents/Frameworks/noplayout-renderer.app",
            "/scratch/noplayout-renderer.app",
        ] {
            let exe = Path::new(app).join("Contents/MacOS/noplayout-renderer");
            let (actual_app, framework) = mac_bundle_paths(&exe).unwrap();
            assert_eq!(actual_app, Path::new(app));
            assert_eq!(
                framework,
                Path::new(app).join("Contents/Frameworks/Chromium Embedded Framework.framework")
            );
        }
        assert!(mac_bundle_paths(Path::new("bin/noplayout-renderer")).is_err());
    }

    /// ADR 0113 (D-049): the pin always comes with main-thread animations, and pin off adds
    /// nothing, so the unpinned path is byte-for-byte what S7a/S7b passed at pin 0.
    #[test]
    fn pin_brings_main_thread_animations_and_pin_off_adds_nothing() {
        assert_eq!(
            pin_switches(true),
            &[
                "run-all-compositor-stages-before-draw",
                "disable-threaded-animation"
            ]
        );
        assert!(pin_switches(false).is_empty());
    }

    /// ADR 0102: `--disable-features` is merged, never replaced.
    #[test]
    fn disable_features_merge_keeps_existing_entries_and_adds_ours_once() {
        assert_eq!(
            merge_features("", QUIET_DISABLED_FEATURES),
            "OptimizationGuideModelExecution,OptimizationHints,MediaRouter,SegmentationPlatform,SegmentationPlatformUkmEngine"
        );
        assert_eq!(
            merge_features("GlicActorUi,LensOverlay", QUIET_DISABLED_FEATURES),
            "GlicActorUi,LensOverlay,OptimizationGuideModelExecution,OptimizationHints,MediaRouter,SegmentationPlatform,SegmentationPlatformUkmEngine"
        );
        // Already present (with a trial or params suffix): kept as it was, not duplicated.
        assert_eq!(
            merge_features(
                "MediaRouter<Trial, OptimizationHints:p/1,",
                &["MediaRouter", "OptimizationHints", "X"]
            ),
            "MediaRouter<Trial,OptimizationHints:p/1,X"
        );
    }

    /// ADR 0104 §Correction: the segmentation platform is disabled by its registered feature
    /// name. `SegmentationPlatformFeature` is the C++ identifier and was a silent no-op on CEF 156
    /// (the t+30 s `ExecuteDatabaseMaintenanceTasks` ran with it on the command line).
    #[test]
    fn disabled_features_use_registered_names_not_identifiers() {
        assert!(QUIET_DISABLED_FEATURES.contains(&"SegmentationPlatform"));
        assert!(QUIET_DISABLED_FEATURES.contains(&"SegmentationPlatformUkmEngine"));
        assert!(!QUIET_DISABLED_FEATURES.contains(&"SegmentationPlatformFeature"));
        for f in QUIET_DISABLED_FEATURES {
            assert!(
                !f.starts_with('k') || f.len() < 2 || !f.as_bytes()[1].is_ascii_uppercase(),
                "{f}: a `kName` C++ identifier, not a registered feature name"
            );
            assert!(
                f.bytes().all(|b| b.is_ascii_alphanumeric()),
                "{f}: one plain feature name, no trial or params suffix"
            );
        }
    }

    #[test]
    fn quiet_switches_are_plain_names() {
        for s in QUIET_SWITCHES
            .iter()
            .chain(QUIET_SWITCHES_WITH_VALUE.iter().map(|(s, _)| s))
        {
            assert!(
                s.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
                "{s}: a switch name, no `--`, no value"
            );
        }
        for pin in PIN_SWITCHES {
            assert!(!QUIET_SWITCHES.contains(pin), "{pin}: the pin stays gated");
        }
    }

    #[test]
    fn extra_switches_parse_names_values_and_optional_dashes() {
        assert_eq!(
            parse_extra_switches(""),
            Vec::<(String, Option<String>)>::new()
        );
        assert_eq!(
            parse_extra_switches(
                "--trace-startup=toplevel,cc  trace-startup-duration=200 --enable-logging"
            ),
            vec![
                ("trace-startup".into(), Some("toplevel,cc".into())),
                ("trace-startup-duration".into(), Some("200".into())),
                ("enable-logging".into(), None),
            ]
        );
    }

    #[test]
    fn the_code_sign_clone_is_added_to_disable_features_once() {
        let f = CODE_SIGN_CLONE_FEATURE;
        assert_eq!(with_feature_disabled("", f), "MacAppCodeSignClone");
        assert_eq!(with_feature_disabled("Foo", f), "Foo,MacAppCodeSignClone");
        assert_eq!(
            with_feature_disabled("Foo,,Bar,", f),
            "Foo,Bar,MacAppCodeSignClone"
        );
        assert_eq!(
            with_feature_disabled("MacAppCodeSignClone,Foo", f),
            "MacAppCodeSignClone,Foo"
        );
    }
}
