//! `noplayout-renderer --channel <id> --slot a|b --cache-dir <dir>`: the CEF offscreen renderer
//! (D-001, E-005, E-041). It links `proto`, `frames` and `cef` only; it never links the engine
//! core and never sends NDI (E-040).
//!
//! M1 (PLAN §7 task 4, §2.4): `execute_process` → `initialize` → `Hello` → on `Configure`, the
//! paint ring and a transparent OSR program browser on the engine's host page, its identity
//! injected after load; `on_paint` copies straight into the ring. Mode A posts external
//! begin-frames at `T_k − lead` (every slot active, every 6th standby); mode B free-runs at
//! `ceil(fps)` (10 fps standby). A paint probe forces a repaint after 100 ms without one
//! (E-057). The message loop runs on CEF's own schedule (`on_schedule_message_pump_work`).
//! The same executable serves as CEF's helper subprocesses (`--type=...`).
//!
//! M4 (PLAN §7 M4 task 3, ADR 0124): a standby renderer also hosts the channel's preview
//! browser (`preview.rs`): opened on `OpenPreview` once the engine has seen its program page
//! `Synced`, closed on `ClosePreview` and on `Role{active}` before the program frame rate is
//! raised; its paints become 480×270 JPEGs on the monitor-only socket under credits. The
//! preview never touches the ring, the begin-frame thread or the program browser.

mod cef_host;
mod preview;

use noplayout_frames::clock;
use noplayout_proto::{self as proto, Down, DriveMode, Event, Hello, Pong, RendererHello, Up};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long an orphaned renderer lingers before it shuts down (PLAN §4.2).
const ORPHAN_GRACE: Duration = Duration::from_secs(3);
/// Paint probe interval (E-057).
const PROBE_AFTER_NS: u64 = 100_000_000;

/// Command-line options of the browser (main) process.
#[derive(Debug, PartialEq, Eq)]
struct Options {
    channel: String,
    slot: String,
    cache_dir: PathBuf,
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut channel = None;
    let mut slot = None;
    let mut cache_dir = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |flag: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match a.as_str() {
            "--channel" => channel = Some(value("--channel")?),
            "--slot" => slot = Some(value("--slot")?),
            "--cache-dir" => cache_dir = Some(PathBuf::from(value("--cache-dir")?)),
            // Chromium may append its own switches; they are not ours to refuse.
            other if other.starts_with("--") => {}
            other => return Err(format!("unexpected argument {other}")),
        }
    }
    let usage = "usage: noplayout-renderer --channel <id> --slot a|b --cache-dir <dir>";
    let slot = slot.ok_or(usage)?;
    if slot != "a" && slot != "b" {
        return Err(format!("--slot must be a or b, not {slot}"));
    }
    Ok(Options {
        channel: channel.ok_or(usage)?,
        slot,
        cache_dir: cache_dir.ok_or(usage)?,
    })
}

/// `156.0.31+ge603d97+chromium-156.0.8078.100` → (`156.0.31`, `156.0.8078.100`).
fn split_cef_version(full: &str) -> (String, String) {
    let cef = full.split('+').next().unwrap_or(full).to_owned();
    let chromium = full
        .split('+')
        .find_map(|p| p.strip_prefix("chromium-"))
        .unwrap_or("unknown")
        .to_owned();
    (cef, chromium)
}

/// Everything that wakes the CEF main loop.
pub enum Wake {
    Down(Down),
    Closed(String),
    /// CEF asks for `do_message_loop_work` in `ms` (≤ 0: now); the instant it asked (ADR 0132:
    /// a spin line says how late its pump started against `asked + ms`).
    Pump(i64, Instant),
    /// Mode A: the begin-frame thread's deadline arrived.
    BeginFrame,
    /// A CEF callback has something for the engine.
    Event(Event),
    /// K4 probe: the task the ipc thread posted to this (the CEF UI) thread.
    UiProbe,
}

/// A main-loop iteration that held the UI thread this long is logged with what it was doing.
const UI_BUSY_LOG: Duration = Duration::from_millis(200);

fn wake_label(w: &Result<Wake, mpsc::RecvTimeoutError>) -> &'static str {
    match w {
        Ok(Wake::Down(Down::Configure(_))) => "Configure",
        Ok(Wake::Down(Down::HangUi { .. })) => "HangUi",
        Ok(Wake::Down(_)) => "control message",
        Ok(Wake::Closed(_)) => "socket closed",
        Ok(Wake::Pump(..)) => "pump request",
        Ok(Wake::BeginFrame) => "begin-frame",
        Ok(Wake::Event(_)) => "event to the engine",
        Ok(Wake::UiProbe) => "UI probe",
        Err(_) => "pump timer",
    }
}

/// K4 (§2.13.1, §4.2): the ipc thread answers every `Ping` itself and posts one task at a time
/// to the CEF UI thread (this process's main loop, which pumps CEF). The `Pong` reports the
/// larger of the last task's queue-to-run time and the age of a task still waiting, so a hung
/// UI thread shows as growing latency while the process still answers.
#[derive(Default)]
struct UiProbe {
    /// Monotonic ns when the outstanding task was posted; 0 = none outstanding.
    posted_ns: AtomicU64,
    /// The last task's queue-to-run time, µs.
    last_us: AtomicU64,
}

impl UiProbe {
    /// On the ipc thread at a `Ping`: whether to post a task now, and the latency to report.
    fn on_ping(&self, now_ns: u64) -> (bool, u64) {
        let posted = self.posted_ns.load(Ordering::Acquire);
        let post = posted == 0
            && self
                .posted_ns
                .compare_exchange(0, now_ns.max(1), Ordering::AcqRel, Ordering::Acquire)
                .is_ok();
        let waiting = if posted == 0 {
            0
        } else {
            now_ns.saturating_sub(posted) / 1000
        };
        (post, self.last_us.load(Ordering::Acquire).max(waiting))
    }

    /// On the UI thread: the posted task ran.
    fn ran(&self, now_ns: u64) {
        let posted = self.posted_ns.swap(0, Ordering::AcqRel);
        if posted != 0 {
            self.last_us
                .store(now_ns.saturating_sub(posted) / 1000, Ordering::Release);
        }
    }
}

/// Why an `OpenPreview` is refused (ADR 0124 §1/§3, R-D2 #3): the active renderer never hosts a
/// preview, whatever its `Configure` carried; a renderer configured without a preview page, or
/// not configured yet, has nothing to open. `None`: open it.
fn open_preview_refusal(active: bool, configured: bool, has_url: bool) -> Option<&'static str> {
    if active {
        Some("active renderer")
    } else if !configured {
        Some("no Configure yet")
    } else if !has_url {
        Some("this renderer was configured without a preview page (active slot)")
    } else {
        None
    }
}

/// Script for fault K3: block the page's main thread for `ms`.
fn hang_script(ms: u32) -> String {
    format!("(()=>{{const e=performance.now()+{ms};while(performance.now()<e){{}}}})()")
}

/// The begin-frame thread's hand-off to the CEF UI thread (ADR 0085). The thread raises
/// `due` at `T_k − lead` and wakes the main loop; the main loop issues the begin-frame at the
/// top of its next iteration, before any other wake, so a begin-frame never queues behind
/// engine events. Two deadlines that fall due inside one long pump collapse into one issue
/// (CEF drops a begin-frame that arrives while one is pending anyway, #4311). The issue
/// lateness against the deadline is what the page's rAF timestamp jitters by (the mode-A lag
/// band's between-steps component), so its per-second maximum is reported.
#[derive(Default)]
pub struct BeginFrameDue {
    due: AtomicBool,
    deadline_ns: AtomicU64,
    /// The next slot's deadline (mono ns), published by the begin-frame thread before it waits,
    /// so the UI loop can keep a `cef.pump()` away from it (see [`PUMP_GUARD`]).
    next_deadline_ns: AtomicU64,
    pub collapsed: AtomicU64,
    pub late_max_ns: AtomicU64,
    pub issued: AtomicU64,
    /// Pumps deferred because a begin-frame was due inside [`PUMP_GUARD`].
    pub pumps_deferred: AtomicU64,
    /// Pumps run inside the guard anyway because the last pump was [`PUMP_STARVED`] ago
    /// (a loaded host; 0 on a healthy row).
    pub pumps_forced: AtomicU64,
}

/// The guard never defers a pump past this since the last one: twice the external-pump
/// fallback (`PUMP_FALLBACK` 33 ms), so paint delivery (inside the pump) is bounded on a host
/// whose begin-frame thread runs chronically late. On a healthy row a deferral delays a pump by
/// at most the guard + 0.5 ms, so the bound never fires (`pumps forced` stays 0).
const PUMP_STARVED: Duration = Duration::from_millis(66);

/// Keep `cef.pump()` (`CefDoMessageLoopWork`) this far away from the next begin-frame
/// deadline when the guard is on. On macOS a pump holds the UI thread for exactly ~10.0 ms in
/// about one second of four (an idle wait inside the message pump, not a traced task; every
/// late begin-frame of a traced dev-box row sat on a `pump … took 10 00x us`), and nothing
/// else in the loop is that long. Deferring the pump by up to this much is inside the
/// external-pump contract (the application schedules the pump; [`cef_host::PUMP_FALLBACK`] is
/// 33 ms).
///
/// **On by default** (ADR 0106; `NOPLAYOUT_CEF_PUMP_GUARD_US` unset → this value, `0` → off,
/// another value → that guard). A deferred pump also defers paint delivery
/// (`OnAcceleratedPaint` runs inside the pump): a paint that finishes more than
/// `P − PUMP_GUARD` after its begin-frame is delivered at the next begin-frame and misses the
/// output's cut-off (hold + skip pair). Dev-box A/B, 4-minute A 59.94 rows, Aqua: guard off, 9
/// late begin-frames and 13 held slots; guard on, 0 late begin-frames and 1 and 3 held slots
/// (two rows), all three of the new kind. Mini A/B on the D-038 row (S1b run 5, two 10-minute
/// 1080p59.94 A rows under `tc-pacer+pin`, kit m1-152): guard off, 4 late begin-frames
/// (+4.3–7.0 ms, the 15 s cadence) → 6 step errors and a 7.13 ms lag band; guard on, 0 late
/// begin-frames, 0 step errors, band 1.72 ms, 0 held slots, 0 events. The kit's variant token
/// `+noguard` turns it off for an A/B (`+guard` stays as the explicit on).
const PUMP_GUARD: Duration = Duration::from_micros(10_500);

fn pump_guard() -> Duration {
    pump_guard_from(std::env::var("NOPLAYOUT_CEF_PUMP_GUARD_US").ok().as_deref())
}

/// `NOPLAYOUT_CEF_PUMP_GUARD_US` → the guard: unset → [`PUMP_GUARD`]; a number → that many
/// µs (0 = off); anything else → the default, with a note.
fn pump_guard_from(value: Option<&str>) -> Duration {
    match value {
        Some(v) => match v.trim().parse::<u64>() {
            Ok(us) => Duration::from_micros(us),
            Err(_) => {
                eprintln!(
                    "noplayout-renderer: NOPLAYOUT_CEF_PUMP_GUARD_US={v:?} ignored, default {} us",
                    PUMP_GUARD.as_micros()
                );
                PUMP_GUARD
            }
        },
        None => PUMP_GUARD,
    }
}

/// What put the pending pump on the schedule (ADR 0132). The earliest request wins; a guard
/// deferral moves the pump later but keeps its trigger, so a spin is charged to what asked for
/// the pump, not to the guard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PumpTrigger {
    /// `OnScheduleMessagePumpWork(delay_ms)` with `delay_ms > 0`: a delayed Chromium task.
    Hint,
    /// `OnScheduleMessagePumpWork(delay_ms ≤ 0)`: work to do now.
    HintNow,
    /// Nobody asked: [`cef_host::PUMP_FALLBACK`] after the last pump (and the first pump).
    Fallback,
    /// The paint probe (E-057) wants its invalidate delivered.
    Probe,
}

impl PumpTrigger {
    const ALL: [PumpTrigger; 4] = [Self::Hint, Self::HintNow, Self::Fallback, Self::Probe];

    fn label(self) -> &'static str {
        match self {
            Self::Hint => "hint+",
            Self::HintNow => "hint0",
            Self::Fallback => "fallback",
            Self::Probe => "probe",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// The pending pump: when it runs, what asked for it, and for a hint the delay CEF gave and
/// when it asked.
#[derive(Clone, Copy, Debug)]
struct PumpPlan {
    at: Instant,
    trigger: PumpTrigger,
    hint: Option<(i64, Instant)>,
}

impl PumpPlan {
    fn new(at: Instant, trigger: PumpTrigger) -> Self {
        Self {
            at,
            trigger,
            hint: None,
        }
    }

    /// Ask for a pump at `at`: it replaces the plan only if it is earlier (the old
    /// `next_pump = next_pump.min(at)`), and then it owns the trigger.
    fn request(&mut self, at: Instant, trigger: PumpTrigger, hint: Option<(i64, Instant)>) {
        if at < self.at {
            *self = Self { at, trigger, hint };
        }
    }

    /// CEF's `OnScheduleMessagePumpWork(ms)` received now, at `now`: the pump it asks for.
    fn hint(&mut self, ms: i64, asked: Instant, now: Instant, round_up: bool) {
        let trigger = if ms > 0 {
            PumpTrigger::Hint
        } else {
            PumpTrigger::HintNow
        };
        self.request(now + hint_delay(ms, round_up), trigger, Some((ms, asked)));
    }
}

/// The delay to pump after for CEF's hint `ms` (ADR 0132, Robin's fix 2). CEF passes
/// `delta.InMilliseconds()` (truncated), so a pump at `now + ms` usually starts before the
/// delayed task is ripe; the run loop then goes idle with that task due inside the external
/// pump's 10 ms slice, and `MessagePumpExternal::Run` spins out the slice (its `Quit()` is a
/// no-op). Rounding a positive hint up by 1 ms lets the task run on the pump it asked for.
/// `ms ≤ 0` stays "now".
fn hint_delay(ms: i64, round_up: bool) -> Duration {
    let ms = ms.max(0) as u64;
    Duration::from_millis(if round_up && ms > 0 { ms + 1 } else { ms })
}

/// Rounding the pump hint up is **off** by default until the mini A/B decides (ADR 0132):
/// `NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP` unset → this, `1` → on, `0` → off. Kit tokens
/// `+hintceil` / `+nohintceil`.
const PUMP_HINT_ROUND_UP: bool = false;

fn hint_round_up() -> bool {
    hint_round_up_from(
        std::env::var("NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP")
            .ok()
            .as_deref(),
    )
}

/// `NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP` → on/off: unset → [`PUMP_HINT_ROUND_UP`]; `1`/`0` → on/off;
/// anything else → the default, with a note.
fn hint_round_up_from(value: Option<&str>) -> bool {
    match value.map(str::trim) {
        None => PUMP_HINT_ROUND_UP,
        Some("1") => true,
        Some("0") => false,
        Some(v) => {
            eprintln!(
                "noplayout-renderer: NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP={v:?} ignored, default {}",
                if PUMP_HINT_ROUND_UP { "on" } else { "off" }
            );
            PUMP_HINT_ROUND_UP
        }
    }
}

/// A pump this long is the external pump's spin (Robin, 2026-12-05: `MessagePumpExternal`
/// spins out its 0.01 s slice). The mini's `pump max` is bimodal: under 2 ms or 10.000 ms and
/// more, nothing between 2 and 9.9 ms in 1,203 seconds, so this threshold separates them.
const PUMP_SPIN_MIN: Duration = Duration::from_micros(9_900);

/// Pumps and spins per trigger since the renderer started (ADR 0132), for the 1 Hz line.
#[derive(Default, Debug, PartialEq, Eq)]
struct PumpTally {
    pumps: [u64; 4],
    spins: [u64; 4],
}

impl PumpTally {
    /// Count a pump; `true` when it was a spin.
    fn record(&mut self, trigger: PumpTrigger, took: Duration) -> bool {
        let i = trigger.index();
        self.pumps[i] += 1;
        let spin = took >= PUMP_SPIN_MIN;
        if spin {
            self.spins[i] += 1;
        }
        spin
    }

    /// `hint+ 1200/31, hint0 5000/2, fallback 40/9, probe 0/0` (pumps/spins, cumulative).
    fn summary(&self) -> String {
        PumpTrigger::ALL
            .iter()
            .map(|t| {
                let i = t.index();
                format!("{} {}/{}", t.label(), self.pumps[i], self.spins[i])
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// How a spun pump's start sat against its hint: `hint 4 ms, started +620 us after asked+4 ms`
/// (negative: before the hinted time).
fn spin_hint_detail(hint: Option<(i64, Instant)>, started: Instant) -> String {
    match hint {
        Some((ms, asked)) => {
            let due = asked + Duration::from_millis(ms.max(0) as u64);
            let off_us = if started >= due {
                (started - due).as_micros() as i128
            } else {
                -((due - started).as_micros() as i128)
            };
            format!(
                " (hint {ms} ms, started {off_us:+} us after asked+{} ms)",
                ms.max(0)
            )
        }
        None => String::new(),
    }
}

impl BeginFrameDue {
    /// On the begin-frame thread: slot `k`'s deadline arrived.
    fn raise(&self, deadline_ns: u64) {
        self.deadline_ns.store(deadline_ns, Ordering::Relaxed);
        if self.due.swap(true, Ordering::AcqRel) {
            self.collapsed.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// On the begin-frame thread, before waiting for the next slot: when it is due.
    fn announce(&self, next_deadline_ns: u64) {
        self.next_deadline_ns
            .store(next_deadline_ns, Ordering::Relaxed);
    }

    /// On the begin-frame thread: the slot being waited for will not be raised (standby), so
    /// pumps need not keep away from it.
    fn announce_none(&self) {
        self.next_deadline_ns.store(0, Ordering::Relaxed);
    }

    /// On the UI thread: nanoseconds until the next announced deadline (0 when it has passed,
    /// `u64::MAX` before any was announced).
    fn until_next(&self, now_ns: u64) -> u64 {
        match self.next_deadline_ns.load(Ordering::Relaxed) {
            0 => u64::MAX,
            d => d.saturating_sub(now_ns),
        }
    }

    /// On the UI thread: take a pending begin-frame, recording how late it is issued. Returns
    /// the issue lateness (ns after the deadline) when one was pending.
    fn take(&self, now_ns: u64) -> Option<u64> {
        if !self.due.swap(false, Ordering::AcqRel) {
            return None;
        }
        let late = now_ns.saturating_sub(self.deadline_ns.load(Ordering::Relaxed));
        self.late_max_ns.fetch_max(late, Ordering::Relaxed);
        self.issued.fetch_add(1, Ordering::Relaxed);
        Some(late)
    }
}

/// `NOPLAYOUT_RENDERER_STATS` evidence (ADR 0102): one stderr line per begin-frame issued more
/// than P/4 after its deadline, at most [`LineBudget::PER_SECOND`] lines in any one-second
/// window; the rest are counted and reported in the next 1 Hz stats line. P/4 is the mode-A
/// step check's allowance (PLAN §5.5), so every line is an event the oracle can see.
struct LateLines {
    threshold_ns: u64,
    budget: LineBudget,
}

impl LateLines {
    fn new(period_ns: u64) -> Self {
        Self {
            threshold_ns: period_ns / 4,
            budget: LineBudget::default(),
        }
    }

    /// Whether a begin-frame issued `late_ns` after its deadline gets a line at `now_ns`.
    fn admit(&mut self, late_ns: u64, now_ns: u64) -> bool {
        late_ns > self.threshold_ns && self.budget.admit(now_ns)
    }

    /// Lines suppressed since the last call (for the 1 Hz stats line).
    fn take_suppressed(&mut self) -> u64 {
        self.budget.take_suppressed()
    }
}

/// At most [`LineBudget::PER_SECOND`] stderr lines of one kind in any one-second window; the
/// rest are counted for the 1 Hz line (late begin-frame lines, ADR 0102; spin lines, ADR 0132).
#[derive(Default)]
struct LineBudget {
    window_start_ns: u64,
    in_window: u32,
    suppressed: u64,
}

impl LineBudget {
    const PER_SECOND: u32 = 20;

    fn admit(&mut self, now_ns: u64) -> bool {
        if now_ns.saturating_sub(self.window_start_ns) >= 1_000_000_000 {
            self.window_start_ns = now_ns;
            self.in_window = 0;
        }
        if self.in_window < Self::PER_SECOND {
            self.in_window += 1;
            true
        } else {
            self.suppressed += 1;
            false
        }
    }

    fn take_suppressed(&mut self) -> u64 {
        std::mem::take(&mut self.suppressed)
    }
}

/// Unix time in milliseconds, the wall-clock stamp of the stats lines (`@<utc_ms>`, the form
/// ADR 0101 uses), so a log reader can place a renderer line beside the engine's timestamps.
fn utc_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `NOPLAYOUT_RENDERER_DIAG` (ADR 0177): on when set and not `0`. Read once at start.
fn diag_from(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() != "0")
}

/// Where the diagnostics lines go (ADR 0177): this renderer's stderr (the engine's, so the
/// kit's `app.log`), one `write_all` per line like the `stats:` line, each line prefixed
/// `noplayout-renderer: diag ch <channel> slot <slot> <active|standby>: ` so
/// `scripts/k2g-attribute.py` can tell the renderers apart.
struct DiagLog {
    channel: String,
    slot: String,
}

impl DiagLog {
    fn line(&self, active: bool, body: &str) -> String {
        format!(
            "noplayout-renderer: diag ch {} slot {} {}: {body}\n",
            self.channel,
            self.slot,
            if active { "active" } else { "standby" }
        )
    }

    fn write(&self, active: bool, body: &str) {
        let line = self.line(active, body);
        let _ = std::io::Write::write_all(&mut std::io::stderr().lock(), line.as_bytes());
    }
}

/// `<ms> ms ago` for the diag lines, or `none` before the first paint (`last_paint_ns` is 0
/// then, and "since boot" would be nonsense).
fn ago(now_ns: u64, last_paint_ns: u64) -> String {
    if last_paint_ns == 0 {
        "none".to_owned()
    } else {
        format!(
            "{} ms ago",
            now_ns.saturating_sub(last_paint_ns) / 1_000_000
        )
    }
}

/// A main-loop iteration that held the UI thread this long gets a diag line (ADR 0177); the
/// existing [`UI_BUSY_LOG`] line is unchanged and takes over from there.
const DIAG_BUSY_LOG: Duration = Duration::from_millis(50);

/// Probe accounting for the diagnostics knob (ADR 0177), beside the probe itself (which it
/// never changes): when the probe fires, a record opens unless one is already open (the oldest
/// is kept); the first paint after it answers it, and its latency is `last_paint − probe`.
/// `probe-paints` per second are the answered records; `content-paints` are the rest.
#[derive(Default, Debug)]
struct ProbeDiag {
    open: Option<OpenProbe>,
    probes: u64,
    probe_paints: u64,
    probe_paint_max_ns: u64,
}

#[derive(Debug)]
struct OpenProbe {
    seq: u64,
    probe_ns: u64,
    probe_utc_ms: u128,
    paints: u64,
    warned: bool,
}

/// What one loop iteration's probe check wants said.
#[derive(Debug, PartialEq, Eq)]
enum ProbeNote {
    /// Answered after at least [`ProbeDiag::ANSWER_LOG_NS`].
    Answered {
        seq: u64,
        latency_ns: u64,
        probe_utc_ms: u128,
    },
    /// Open for [`ProbeDiag::UNANSWERED_NS`] (said once per record; before the 250 ms K2g).
    Unanswered { seq: u64, open_ns: u64 },
}

impl ProbeDiag {
    const ANSWER_LOG_NS: u64 = 50_000_000;
    const UNANSWERED_NS: u64 = 150_000_000;

    /// The probe fired (`seq` from the ring, 0 without one) with `paints` painted so far.
    fn probe(&mut self, seq: u64, now_ns: u64, utc_ms: u128, paints: u64) {
        self.probes += 1;
        if self.open.is_none() {
            self.open = Some(OpenProbe {
                seq,
                probe_ns: now_ns,
                probe_utc_ms: utc_ms,
                paints,
                warned: false,
            });
        }
    }

    /// Once per loop iteration.
    fn tick(&mut self, now_ns: u64, paints: u64, last_paint_ns: u64) -> Option<ProbeNote> {
        let open = self.open.as_mut()?;
        if paints > open.paints {
            let latency_ns = last_paint_ns.saturating_sub(open.probe_ns);
            self.probe_paints += 1;
            self.probe_paint_max_ns = self.probe_paint_max_ns.max(latency_ns);
            let note = (latency_ns >= Self::ANSWER_LOG_NS).then_some(ProbeNote::Answered {
                seq: open.seq,
                latency_ns,
                probe_utc_ms: open.probe_utc_ms,
            });
            self.open = None;
            return note;
        }
        let open_ns = now_ns.saturating_sub(open.probe_ns);
        if !open.warned && open_ns >= Self::UNANSWERED_NS {
            open.warned = true;
            return Some(ProbeNote::Unanswered {
                seq: open.seq,
                open_ns,
            });
        }
        None
    }

    /// `(probes, probe-paints, probe-paint-max ns)` since the last call.
    fn take_second(&mut self) -> (u64, u64, u64) {
        (
            std::mem::take(&mut self.probes),
            std::mem::take(&mut self.probe_paints),
            std::mem::take(&mut self.probe_paint_max_ns),
        )
    }
}

/// Mode A begin-frame thread (PLAN §2.4, §5.2): deadlines `T_k − lead` from the output epoch,
/// every slot while active, every 6th while standby. Runs under the timing-thread policy
/// variant (ADR 0087; `qos` by default).
fn spawn_begin_frames(
    cfg: &proto::RendererConfig,
    active: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    due: Arc<BeginFrameDue>,
    wake: mpsc::Sender<Wake>,
) -> std::io::Result<()> {
    let rate = clock::Rate {
        num: cfg.format.rate_num,
        den: cfg.format.rate_den,
    };
    let (epoch, lead) = (cfg.epoch_mono_ns, cfg.lead_ns);
    std::thread::Builder::new()
        .name("begin-frame".into())
        .spawn(move || {
            let policy = clock::RtPolicy::from_env();
            let got = clock::elevate_timing_thread(
                policy,
                clock::TimingThread::BeginFrame,
                rate.period_ns(),
            );
            eprintln!(
                "noplayout-renderer: begin-frame thread policy variant {} -> {got}",
                policy.name()
            );
            let mut k = clock::k_at_or_after(epoch, clock::mono_ns() + lead, rate);
            while !stop.load(Ordering::Relaxed) {
                let deadline = clock::t_k(epoch, k, rate).saturating_sub(lead);
                let raising = active.load(Ordering::Relaxed) || k.is_multiple_of(6);
                if raising {
                    // The UI loop keeps pumps away from this deadline (PUMP_GUARD). Only slots
                    // that will be raised are announced: a standby renderer (one begin-frame in
                    // six) must keep pumping between its slots.
                    due.announce(deadline);
                } else {
                    due.announce_none();
                }
                clock::wait_until(deadline);
                if raising {
                    due.raise(deadline);
                    if wake.send(Wake::BeginFrame).is_err() {
                        return;
                    }
                }
                // Never burst: after a stall, continue from the next future slot.
                k = (k + 1).max(clock::k_at_or_after(epoch, clock::mono_ns() + lead, rate));
            }
        })
        .map(|_| ())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if cef_host::is_subprocess(&args) {
        return cef_host::run_subprocess();
    }
    match run(&args[1..]) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("noplayout-renderer: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let opts = parse_options(args)?;
    let name = std::env::var(proto::ENV_IPC_NAME).map_err(|_| {
        format!(
            "{} is not set: the renderer is started by noplayout-engine",
            proto::ENV_IPC_NAME
        )
    })?;
    let token = std::env::var(proto::ENV_IPC_TOKEN)
        .map_err(|_| format!("{} is not set", proto::ENV_IPC_TOKEN))?;
    let monitor_name = std::env::var(proto::ENV_MONITOR_NAME).ok();

    use interprocess::local_socket::{Stream, prelude::*};
    let socket = proto::socket_name(&name).map_err(|e| format!("bad socket name {name}: {e}"))?;
    let stream = Arc::new(
        Stream::connect(socket).map_err(|e| format!("cannot reach the engine at {name}: {e}"))?,
    );
    let reader = stream.clone();
    // `&Stream` is both Read and Write: the reader thread and this loop share one stream.
    let mut tx = &*stream;

    let (wake_tx, wake) = mpsc::channel::<Wake>();
    // ADR 0177: diagnostics only; every code path it adds is behind this flag.
    let diag_on = diag_from(std::env::var("NOPLAYOUT_RENDERER_DIAG").ok().as_deref());
    eprintln!(
        "noplayout-renderer: diag (NOPLAYOUT_RENDERER_DIAG) {}",
        if diag_on { "on" } else { "off" }
    );
    let mut cef = cef_host::Cef::start(&opts.cache_dir, wake_tx.clone(), diag_on)?;
    let (cef_version, chromium_version) = split_cef_version(cef_host::CEF_VERSION_FULL);
    let hello = Up::Hello(Hello::Renderer(RendererHello {
        proto: proto::PROTO_VERSION,
        renderer_version: env!("CARGO_PKG_VERSION").into(),
        cef_version,
        chromium_version,
        pid: std::process::id(),
        token: token.clone(),
    }));
    proto::write_frame(&mut tx, &hello).map_err(|e| format!("hello failed: {e}"))?;
    // The preview monitor's socket (ADR 0124): connected at start with this launch's token
    // (the engine checks it at `Hello`); frames flow only while a preview browser paints.
    let preview_shared = preview::PreviewShared::new(wake_tx.clone());
    match &monitor_name {
        Some(name) => {
            if let Err(e) = preview::start_monitor(
                preview_shared.clone(),
                name,
                token,
                proto::MonitorConfig::default(),
            ) {
                eprintln!("noplayout-renderer: preview monitor socket not connected: {e}");
            }
        }
        None => eprintln!("noplayout-renderer: no monitor socket; the preview sends no frames"),
    }
    eprintln!(
        "noplayout-renderer: channel {} slot {} up on CEF {}",
        opts.channel,
        opts.slot,
        cef_host::CEF_VERSION_FULL
    );

    let rx_wake = wake_tx.clone();
    // Both this loop and the ipc thread write frames; one lock keeps them whole.
    let write_lock = Arc::new(std::sync::Mutex::new(()));
    let ui = Arc::new(UiProbe::default());
    let (rx_lock, rx_ui, rx_shared) = (write_lock.clone(), ui.clone(), cef.shared.clone());
    std::thread::Builder::new()
        .name("control-rx".into())
        .spawn(move || {
            let mut rx = &*reader;
            let mut tx = &*reader;
            loop {
                match proto::read_frame::<_, Down>(&mut rx) {
                    Ok(Down::Ping { seq }) => {
                        let (post, ui_latency_us) = rx_ui.on_ping(clock::mono_ns());
                        if post && rx_wake.send(Wake::UiProbe).is_err() {
                            return;
                        }
                        let pong = Up::Pong(Pong {
                            seq,
                            last_paint_seq: rx_shared.paints.load(Ordering::Relaxed),
                            ui_latency_us,
                        });
                        let _g = rx_lock.lock().unwrap_or_else(|p| p.into_inner());
                        let t = Instant::now();
                        if let Err(e) = proto::write_frame(&mut tx, &pong) {
                            eprintln!("noplayout-renderer: send failed: {e}");
                        }
                        if t.elapsed() >= UI_BUSY_LOG {
                            eprintln!(
                                "noplayout-renderer: a Pong write to the engine took {} ms",
                                t.elapsed().as_millis()
                            );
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
        .map_err(|e| format!("cannot start the control reader: {e}"))?;

    let active = Arc::new(AtomicBool::new(false));
    let mut stop = Arc::new(AtomicBool::new(false));
    let due = Arc::new(BeginFrameDue::default());
    eprintln!(
        "noplayout-renderer: compositor pin ({}) {}",
        cef_host::ENV_CEF_PIN_FRAMES,
        if cef_host::pin_frames_from_env() {
            format!("on: {}", cef_host::PIN_SWITCHES.join(" + "))
        } else {
            "off".to_owned()
        }
    );
    let mut config: Option<proto::RendererConfig> = None;
    // The preview browser (standby only, ADR 0124); `None` when closed or never opened.
    let mut preview_browser: Option<preview::Preview> = None;
    let mut orphaned_at: Option<Instant> = None;
    let mut next_pump = PumpPlan::new(Instant::now(), PumpTrigger::Fallback);
    let pump_guard = pump_guard();
    let hint_round_up = hint_round_up();
    eprintln!(
        "noplayout-renderer: pump guard (NOPLAYOUT_CEF_PUMP_GUARD_US) {}",
        if pump_guard.is_zero() {
            "off".to_string()
        } else {
            format!(
                "on: {} us (reference {})",
                pump_guard.as_micros(),
                PUMP_GUARD.as_micros()
            )
        }
    );
    eprintln!(
        "noplayout-renderer: pump hint round-up (NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP) {} (default {})",
        if hint_round_up { "on" } else { "off" },
        if PUMP_HINT_ROUND_UP { "on" } else { "off" }
    );
    // ADR 0132: pumps and 10 ms spins per trigger, and one line per spin (stats on).
    let mut pump_tally = PumpTally::default();
    let mut spin_lines = LineBudget::default();
    let mut last_probe_ns = 0u64;
    let mut probe_gap_logged = u64::MAX;
    // NOPLAYOUT_RENDERER_STATS=1: paint/probe counters every second on stderr (CI diagnosis).
    let stats_every = std::env::var_os("NOPLAYOUT_RENDERER_STATS").map(|_| Duration::from_secs(1));
    let mut last_stats = Instant::now();
    let mut last_probe_seq = 0u64;
    // Late begin-frame lines (ADR 0102): armed on Configure when the stats are on.
    let mut late_lines: Option<LateLines> = None;
    let mut last_handled = Duration::ZERO;
    let mut last_pump = Instant::now();
    // How long the last `cef.pump()` (CefDoMessageLoopWork: Chromium's browser UI-thread tasks)
    // held this thread. A begin-frame late by about this much was held by a Chromium task; late
    // with a short pump, the thread was not scheduled (ADR 0102 follow-up: the two cases need
    // different fixes and run 3 on the M2 mini could not tell them apart).
    let mut last_pump_took = Duration::ZERO;
    let mut pump_max_this_second = Duration::ZERO;
    // When the pump now pending was first deferred by the guard (None: never deferred).
    let mut deferred_since: Option<Instant> = None;
    // ADR 0177 (diag on): the page's console lines forwarded to stderr, probe accounting, the
    // 1 Hz `second` line (its own deltas: the `stats:` counters are never reset here).
    let diag = diag_on.then(|| DiagLog {
        channel: opts.channel.clone(),
        slot: opts.slot.clone(),
    });
    let mut probe_diag = ProbeDiag::default();
    let mut diag_last_second = Instant::now();
    let mut diag_paints_prev = 0u64;
    let mut diag_issued_prev = 0u64;
    let send = |tx: &mut &interprocess::local_socket::Stream, up: &Up| {
        let _g = write_lock.lock().unwrap_or_else(|p| p.into_inner());
        let t = Instant::now();
        if let Err(e) = proto::write_frame(tx, up) {
            eprintln!("noplayout-renderer: send failed: {e}");
        }
        if t.elapsed() >= UI_BUSY_LOG {
            eprintln!(
                "noplayout-renderer: a write to the engine took {} ms",
                t.elapsed().as_millis()
            );
        }
    };

    let code = loop {
        let timeout = next_pump.at.saturating_duration_since(Instant::now());
        let woke = wake.recv_timeout(timeout);
        let t_iter = Instant::now();
        // A due begin-frame goes first, whatever woke the loop (ADR 0085).
        let now_ns = clock::mono_ns();
        if let Some(late_ns) = due.take(now_ns) {
            cef.begin_frame();
            // Formatted only after the begin-frame is on its way (ADR 0102).
            if let Some(ll) = late_lines.as_mut()
                && ll.admit(late_ns, now_ns)
            {
                eprintln!(
                    "noplayout-renderer: late begin-frame: +{} us after due @{}, last iteration \
                     handled {} ms, pump {} ms ago took {} us",
                    late_ns / 1000,
                    utc_ms(),
                    last_handled.as_millis(),
                    last_pump.elapsed().as_millis(),
                    last_pump_took.as_micros()
                );
            }
        }
        let what = wake_label(&woke);
        match woke {
            Ok(Wake::Pump(ms, asked)) => {
                next_pump.hint(ms, asked, Instant::now(), hint_round_up);
            }
            Ok(Wake::BeginFrame) => {} // issued above, before anything else
            Ok(Wake::Event(ev)) => {
                match &ev {
                    Event::PageTerminated { status } => {
                        eprintln!("noplayout-renderer: program page terminated: {status}");
                    }
                    Event::PreviewTerminated { status } => {
                        // Not on air: the engine asks for a new one; drop the dead browser.
                        eprintln!("noplayout-renderer: preview page terminated: {status}");
                        if let Some(p) = preview_browser.take() {
                            p.close();
                        }
                    }
                    Event::PreviewLoaded { http_status } => {
                        eprintln!("noplayout-renderer: preview page loaded ({http_status})");
                    }
                    Event::Console { text, .. } => {
                        // ADR 0177: the page's diag lines land in this process's stderr with a
                        // receipt stamp (the page's own `@` stamp is its start; receipt is late
                        // during a stall). The event still goes to the engine unchanged below.
                        if let Some(d) = &diag
                            && let Some(rest) = text.strip_prefix("noplayout-diag ")
                        {
                            d.write(
                                active.load(Ordering::Relaxed),
                                &format!("{rest} recv@{}", utc_ms()),
                            );
                        }
                    }
                    _ => {}
                }
                send(&mut tx, &Up::Event(ev));
            }
            Ok(Wake::UiProbe) => ui.ran(clock::mono_ns()),
            Ok(Wake::Down(Down::Ping { .. })) => {} // answered on the ipc thread
            Ok(Wake::Down(Down::Configure(cfg))) => {
                // A replaced begin-frame thread stops at its next deadline.
                stop.store(true, Ordering::Relaxed);
                stop = Arc::new(AtomicBool::new(false));
                active.store(cfg.active, Ordering::Relaxed);
                // A reconfigure replaces the browsers; the preview is reopened on request.
                if let Some(p) = preview_browser.take() {
                    p.close();
                }
                match cef.open_program(&cfg) {
                    Ok(()) => {
                        eprintln!(
                            "noplayout-renderer: program page {} mode {:?} {} (begin-frame lead {} us)",
                            cfg.url,
                            cfg.mode,
                            if cfg.active { "active" } else { "standby" },
                            cfg.lead_ns / 1000
                        );
                        if stats_every.is_some() {
                            let rate = clock::Rate {
                                num: cfg.format.rate_num,
                                den: cfg.format.rate_den,
                            };
                            late_lines = Some(LateLines::new(rate.period_ns()));
                        }
                        if cfg.mode == DriveMode::A
                            && let Err(e) = spawn_begin_frames(
                                &cfg,
                                active.clone(),
                                stop.clone(),
                                due.clone(),
                                wake_tx.clone(),
                            )
                        {
                            send(
                                &mut tx,
                                &Up::Event(Event::ConfigureFailed {
                                    why: format!("begin-frame thread: {e}"),
                                }),
                            );
                        }
                        config = Some(cfg);
                    }
                    Err(why) => {
                        eprintln!("noplayout-renderer: configure failed: {why}");
                        send(&mut tx, &Up::Event(Event::ConfigureFailed { why }));
                    }
                }
            }
            Ok(Wake::Down(Down::Role { active: a })) => {
                // ADR 0124 §3: the new active closes its preview BEFORE its frame rate rises;
                // the active renderer never hosts a preview.
                if a && let Some(p) = preview_browser.take() {
                    p.close();
                    eprintln!("noplayout-renderer: preview browser closed (Role active)");
                    send(&mut tx, &Up::Event(Event::PreviewClosed));
                }
                active.store(a, Ordering::Relaxed);
                if let Some(cfg) = &config {
                    let rate = clock::Rate {
                        num: cfg.format.rate_num,
                        den: cfg.format.rate_den,
                    };
                    cef.set_frame_rate(cfg.mode, a, rate);
                }
            }
            Ok(Wake::Down(Down::OpenPreview)) => {
                let url = config.as_ref().and_then(|c| c.preview_url.clone());
                if let Some(why) = open_preview_refusal(
                    active.load(Ordering::Relaxed),
                    config.is_some(),
                    url.is_some(),
                ) {
                    eprintln!("noplayout-renderer: open preview refused: {why}");
                    send(
                        &mut tx,
                        &Up::Event(Event::PreviewFailed { why: why.into() }),
                    );
                } else if let Some(url) = url {
                    // The engine only re-asks when it believes the preview is not up (a lost
                    // PreviewLoaded, a non-2xx page): an open browser is closed and reopened
                    // rather than reported "already open" (R-D2 #6).
                    if let Some(p) = preview_browser.take() {
                        p.close();
                        eprintln!("noplayout-renderer: preview browser reopened on request");
                    }
                    {
                        let (w, h) = config
                            .as_ref()
                            .map_or((1920, 1080), |c| (c.format.width, c.format.height));
                        match preview::Preview::open(preview_shared.clone(), &url, w, h) {
                            Ok(p) => {
                                eprintln!("noplayout-renderer: preview browser open on {url}");
                                preview_browser = Some(p);
                            }
                            Err(why) => {
                                eprintln!("noplayout-renderer: open preview failed: {why}");
                                send(&mut tx, &Up::Event(Event::PreviewFailed { why }));
                            }
                        }
                    }
                }
            }
            Ok(Wake::Down(Down::ClosePreview)) => {
                if let Some(p) = preview_browser.take() {
                    p.close();
                    eprintln!("noplayout-renderer: preview browser closed (ClosePreview)");
                }
                send(&mut tx, &Up::Event(Event::PreviewClosed));
            }
            Ok(Wake::Down(
                Down::Activate { .. } | Down::ConfigureOutput(_) | Down::NdiCheckAgain,
            )) => {
                eprintln!("noplayout-renderer: output-only message ignored");
            }
            Ok(Wake::Down(Down::HangPage { ms })) => {
                eprintln!("noplayout-renderer: hanging the program page for {ms} ms (fault K3)");
                cef.run_script(&hang_script(ms));
            }
            Ok(Wake::Down(Down::HangUi { ms })) => {
                eprintln!("noplayout-renderer: hanging the CEF UI thread for {ms} ms (fault K4)");
                std::thread::sleep(Duration::from_millis(u64::from(ms)));
            }
            Ok(Wake::Down(Down::Shutdown)) => break ExitCode::SUCCESS,
            Ok(Wake::Closed(why)) => {
                eprintln!(
                    "noplayout-renderer: control socket closed ({why}); shutting down in {} s",
                    ORPHAN_GRACE.as_secs()
                );
                orphaned_at = Some(Instant::now());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break ExitCode::FAILURE,
        }
        let handled = t_iter.elapsed();
        last_handled = handled;
        // ADR 0177: how long this iteration's pump took, for the diag busy line (0: no pump).
        let mut pumped = Duration::ZERO;
        if Instant::now() >= next_pump.at {
            // A pump can hold this thread ~10 ms; not with a begin-frame due inside the guard.
            // The guard yields to the external-pump contract: a pump is never deferred past
            // PUMP_STARVED since the last one (a late begin-frame thread on a loaded host
            // otherwise keeps `until` at 0 and starves paint delivery — the conformance static
            // scene's false K2g on the dev box, ADR 0106).
            let until = due.until_next(clock::mono_ns());
            let inside_guard = until <= pump_guard.as_nanos() as u64
                && !pump_guard.is_zero()
                && !due.due.load(Ordering::Relaxed);
            if inside_guard && last_pump.elapsed() < PUMP_STARVED {
                due.pumps_deferred.fetch_add(1, Ordering::Relaxed);
                // Remember the first deferral of this pump: if the pump then delivers a paint,
                // that paint was held back by the guard (D-043 run 2: a paint whose pump is
                // requested just inside the guard lands ~2.5 ms after the output's cut-off).
                if deferred_since.is_none() {
                    deferred_since = Some(Instant::now());
                }
                // The pump keeps its trigger: the guard only moves it later.
                next_pump.at =
                    Instant::now() + Duration::from_nanos(until) + Duration::from_micros(500);
            } else {
                if inside_guard {
                    due.pumps_forced.fetch_add(1, Ordering::Relaxed);
                }
                let paints_before = cef.shared.paints.load(Ordering::Relaxed);
                let t_pump = Instant::now();
                cef.pump();
                last_pump = Instant::now();
                last_pump_took = last_pump - t_pump;
                pumped = last_pump_took;
                pump_max_this_second = pump_max_this_second.max(last_pump_took);
                let ran = next_pump;
                next_pump =
                    PumpPlan::new(last_pump + cef_host::PUMP_FALLBACK, PumpTrigger::Fallback);
                if pump_tally.record(ran.trigger, last_pump_took)
                    && stats_every.is_some()
                    && spin_lines.admit(clock::mono_ns())
                {
                    // One write(2), like the stats line (shared stderr).
                    let line = format!(
                        "noplayout-renderer: pump spin ({}): took {} us, trigger {}{}, deferred {} us \
                         by the guard @{}\n",
                        opts.slot,
                        last_pump_took.as_micros(),
                        ran.trigger.label(),
                        spin_hint_detail(ran.hint, t_pump),
                        deferred_since
                            .map_or(0, |s| t_pump.saturating_duration_since(s).as_micros()),
                        utc_ms(),
                    );
                    let _ =
                        std::io::Write::write_all(&mut std::io::stderr().lock(), line.as_bytes());
                }
                if let Some(since) = deferred_since.take() {
                    let painted = cef
                        .shared
                        .paints
                        .load(Ordering::Relaxed)
                        .saturating_sub(paints_before);
                    if painted > 0 && stats_every.is_some() {
                        // One write(2), like the stats line (shared stderr).
                        let line = format!(
                            "noplayout-renderer: deferred pump carried {painted} paint(s): deferred \
                             {} us by the guard, pump took {} us @{}\n",
                            (last_pump - since)
                                .saturating_sub(last_pump_took)
                                .as_micros(),
                            last_pump_took.as_micros(),
                            utc_ms(),
                        );
                        let _ = std::io::Write::write_all(
                            &mut std::io::stderr().lock(),
                            line.as_bytes(),
                        );
                    }
                }
            }
        }
        // Paint probe (E-057): no paint for 100 ms → full-view invalidate, recorded in the ring.
        if stats_every.is_some_and(|e| last_stats.elapsed() >= e) && cef.has_program() {
            last_stats = Instant::now();
            // One write(2): the engine's tracing lines share this stderr (see
            // noplayout-output's `late::whole_line`); `eprintln!` would let one land mid-line.
            let mut line = format!(
                "noplayout-renderer: stats: paints {}, dropped {}, last paint {} ms ago, \
                 probe seq {last_probe_seq}, last probe {} ms ago, begin-frames issued {} \
                 (late max {} us this second, collapsed {}), pump max {} us, pumps deferred {} forced {}, \
                 late lines suppressed {} @{}\n\
                 noplayout-renderer: pump triggers ({} {}): {} (pumps/spins of {} us or more since start), \
                 hint round-up {}, spin lines suppressed {} @{}\n",
                cef.shared.paints.load(Ordering::Relaxed),
                cef.shared.paints_dropped.load(Ordering::Relaxed),
                clock::mono_ns().saturating_sub(cef.shared.last_paint_ns.load(Ordering::Relaxed))
                    / 1_000_000,
                clock::mono_ns().saturating_sub(last_probe_ns) / 1_000_000,
                due.issued.load(Ordering::Relaxed),
                due.late_max_ns.swap(0, Ordering::Relaxed) / 1000,
                due.collapsed.load(Ordering::Relaxed),
                std::mem::take(&mut pump_max_this_second).as_micros(),
                due.pumps_deferred.load(Ordering::Relaxed),
                due.pumps_forced.load(Ordering::Relaxed),
                late_lines.as_mut().map_or(0, LateLines::take_suppressed),
                utc_ms(),
                opts.slot,
                if active.load(Ordering::Relaxed) {
                    "active"
                } else {
                    "standby"
                },
                pump_tally.summary(),
                PUMP_SPIN_MIN.as_micros(),
                if hint_round_up { "on" } else { "off" },
                spin_lines.take_suppressed(),
                utc_ms(),
            );
            if preview_browser.is_some() {
                line.push_str(&format!(
                    "noplayout-renderer: preview stats: paints {} skipped {} sent {} last {} ms ago @{}\n",
                    preview_shared.paints.load(Ordering::Relaxed),
                    preview_shared.skipped.load(Ordering::Relaxed),
                    preview_shared.sent.load(Ordering::Relaxed),
                    preview_shared.ms_since_paint(),
                    utc_ms(),
                ));
            }
            let _ = std::io::Write::write_all(&mut std::io::stderr().lock(), line.as_bytes());
        }
        if cef.has_program() {
            let now = clock::mono_ns();
            let last = cef.shared.last_paint_ns.load(Ordering::Relaxed);
            if now.saturating_sub(last) >= PROBE_AFTER_NS
                && now.saturating_sub(last_probe_ns) >= PROBE_AFTER_NS
            {
                last_probe_ns = now;
                cef.invalidate();
                let seq = cef
                    .shared
                    .ring
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .map(|w| w.record_probe(now));
                if let Some(s) = seq {
                    last_probe_seq = s;
                }
                if diag.is_some() {
                    probe_diag.probe(
                        seq.unwrap_or(0),
                        now,
                        utc_ms(),
                        cef.shared.paints.load(Ordering::Relaxed),
                    );
                }
                // A paint gap over 1 s is a K2g in progress or a fault: say what the probe saw
                // once a gap, for a K2g that does not fire (CI linux).
                if last != 0
                    && last != probe_gap_logged
                    && now.saturating_sub(last) >= 1_000_000_000
                {
                    probe_gap_logged = last;
                    eprintln!(
                        "noplayout-renderer: paint probe {seq:?}: no paint for {} ms \
                         (paints {}, dropped {})",
                        now.saturating_sub(last) / 1_000_000,
                        cef.shared.paints.load(Ordering::Relaxed),
                        cef.shared.paints_dropped.load(Ordering::Relaxed),
                    );
                }
                // The probe deadline may be sooner than CEF's next scheduled pump.
                next_pump.request(
                    Instant::now() + Duration::from_millis(1),
                    PumpTrigger::Probe,
                    None,
                );
            }
        }
        // ADR 0177 (diag on): probe answers/unanswered records and the 1 Hz `second` line.
        if let Some(d) = &diag
            && cef.has_program()
        {
            let is_active = active.load(Ordering::Relaxed);
            let now = clock::mono_ns();
            let paints = cef.shared.paints.load(Ordering::Relaxed);
            let last_paint = cef.shared.last_paint_ns.load(Ordering::Relaxed);
            match probe_diag.tick(now, paints, last_paint) {
                Some(ProbeNote::Answered {
                    seq,
                    latency_ns,
                    probe_utc_ms,
                }) => d.write(
                    is_active,
                    &format!(
                        "probe {seq} answered +{} ms (probe @{probe_utc_ms})",
                        latency_ns / 1_000_000
                    ),
                ),
                Some(ProbeNote::Unanswered { seq, open_ns }) => d.write(
                    is_active,
                    &format!(
                        "probe {seq} unanswered for {} ms, last paint {} @{}",
                        open_ns / 1_000_000,
                        ago(now, last_paint),
                        utc_ms()
                    ),
                ),
                None => {}
            }
            if diag_last_second.elapsed() >= Duration::from_secs(1) {
                diag_last_second = Instant::now();
                let issued = due.issued.load(Ordering::Relaxed);
                let (probes, probe_paints, probe_paint_max_ns) = probe_diag.take_second();
                let paints_delta = paints.saturating_sub(diag_paints_prev);
                d.write(
                    is_active,
                    &format!(
                        "second paints {paints_delta} probes {probes} probe-paints {probe_paints} \
                         content-paints {} probe-paint-max {} begin-frames {} last-paint {} @{}",
                        paints_delta.saturating_sub(probe_paints),
                        probe_paint_max_ns / 1_000_000,
                        issued.saturating_sub(diag_issued_prev),
                        ago(now, last_paint),
                        utc_ms()
                    ),
                );
                diag_paints_prev = paints;
                diag_issued_prev = issued;
            }
        }
        // K4 reads this thread's latency: name what held it for 200 ms or more (CI diagnosis).
        let total = t_iter.elapsed();
        if let Some(d) = &diag
            && total >= DIAG_BUSY_LOG
            && total < UI_BUSY_LOG
        {
            d.write(
                active.load(Ordering::Relaxed),
                &format!(
                    "ui-thread busy {} ms ({what}: {} ms; pump {} us) @{}",
                    total.as_millis(),
                    handled.as_millis(),
                    pumped.as_micros(),
                    utc_ms()
                ),
            );
        }
        if total >= UI_BUSY_LOG {
            eprintln!(
                "noplayout-renderer: UI thread busy {} ms ({what}: {} ms; CEF work and probe: {} ms)",
                total.as_millis(),
                handled.as_millis(),
                total.saturating_sub(handled).as_millis()
            );
        }
        if orphaned_at.is_some_and(|t| t.elapsed() >= ORPHAN_GRACE) {
            break ExitCode::from(4);
        }
    };
    stop.store(true, Ordering::Relaxed);
    preview_shared.stop();
    // `cef::shutdown` needs every browser closed: the preview first, then the program.
    if let Some(p) = preview_browser.take() {
        p.close_and_wait(|| cef.pump());
    }
    cef.shutdown();
    eprintln!("noplayout-renderer: stopped");
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// ADR 0106: the pump guard is on by default; `0` turns it off, a number sets it, junk
    /// falls back to the default rather than silently disabling it.
    #[test]
    fn pump_guard_is_on_by_default_and_zero_turns_it_off() {
        assert_eq!(pump_guard_from(None), PUMP_GUARD);
        assert_eq!(pump_guard_from(Some("0")), Duration::ZERO);
        assert_eq!(
            pump_guard_from(Some(" 8000 ")),
            Duration::from_micros(8_000)
        );
        assert_eq!(pump_guard_from(Some("ten")), PUMP_GUARD);
    }

    /// ADR 0132: CEF's truncated hint is rounded up by 1 ms only when it is positive and the knob
    /// is on; "now" stays now.
    #[test]
    fn hint_round_up_adds_one_ms_to_positive_hints_only() {
        assert_eq!(hint_delay(4, false), Duration::from_millis(4));
        assert_eq!(hint_delay(4, true), Duration::from_millis(5));
        assert_eq!(hint_delay(0, true), Duration::ZERO);
        assert_eq!(hint_delay(-3, true), Duration::ZERO);
        assert_eq!(hint_delay(-3, false), Duration::ZERO);
        assert_eq!(hint_round_up_from(None), PUMP_HINT_ROUND_UP);
        assert!(hint_round_up_from(Some("1")));
        assert!(hint_round_up_from(Some(" 1 ")));
        assert!(!hint_round_up_from(Some("0")));
        assert_eq!(hint_round_up_from(Some("yes")), PUMP_HINT_ROUND_UP);
    }

    /// ADR 0132: the earliest request owns the pending pump's trigger; a later one changes
    /// nothing (the old `next_pump.min(at)`), and a hint's delay follows the knob.
    #[test]
    fn pump_plan_keeps_the_earliest_request_and_its_trigger() {
        let t0 = Instant::now();
        let mut p = PumpPlan::new(t0 + cef_host::PUMP_FALLBACK, PumpTrigger::Fallback);
        p.hint(40, t0, t0, false);
        assert_eq!(
            p.trigger,
            PumpTrigger::Fallback,
            "a hint after the fallback loses"
        );
        assert_eq!(p.at, t0 + cef_host::PUMP_FALLBACK);
        p.hint(4, t0, t0, false);
        assert_eq!(
            (p.trigger, p.at),
            (PumpTrigger::Hint, t0 + Duration::from_millis(4))
        );
        assert_eq!(p.hint, Some((4, t0)));
        p.request(t0 + Duration::from_millis(1), PumpTrigger::Probe, None);
        assert_eq!((p.trigger, p.hint), (PumpTrigger::Probe, None));
        p.hint(0, t0, t0, true);
        assert_eq!(
            (p.trigger, p.at),
            (PumpTrigger::HintNow, t0),
            "hint 0 is now"
        );
        // Equal time: the plan already holding that time keeps its trigger.
        p.request(t0, PumpTrigger::Probe, None);
        assert_eq!(p.trigger, PumpTrigger::HintNow);

        let mut q = PumpPlan::new(t0 + cef_host::PUMP_FALLBACK, PumpTrigger::Fallback);
        q.hint(4, t0, t0, true);
        assert_eq!(q.at, t0 + Duration::from_millis(5), "rounded up");
    }

    /// ADR 0132: a pump of 9.9 ms or more is a spin, counted under the trigger that asked for it.
    #[test]
    fn pump_tally_counts_spins_per_trigger() {
        let mut t = PumpTally::default();
        assert!(!t.record(PumpTrigger::Hint, Duration::from_micros(1_200)));
        assert!(t.record(PumpTrigger::Hint, Duration::from_micros(10_003)));
        assert!(!t.record(PumpTrigger::Fallback, Duration::from_micros(9_899)));
        assert!(t.record(PumpTrigger::Fallback, PUMP_SPIN_MIN));
        assert!(t.record(PumpTrigger::Probe, Duration::from_micros(23_611)));
        assert!(!t.record(PumpTrigger::HintNow, Duration::from_micros(300)));
        assert_eq!(t.summary(), "hint+ 2/1, hint0 1/0, fallback 2/1, probe 1/1");
    }

    #[test]
    fn spin_hint_detail_signs_the_start_against_the_hinted_time() {
        let t0 = Instant::now();
        assert_eq!(spin_hint_detail(None, t0), "");
        assert_eq!(
            spin_hint_detail(Some((4, t0)), t0 + Duration::from_micros(4_620)),
            " (hint 4 ms, started +620 us after asked+4 ms)"
        );
        assert_eq!(
            spin_hint_detail(Some((4, t0)), t0 + Duration::from_micros(3_500)),
            " (hint 4 ms, started -500 us after asked+4 ms)"
        );
        assert_eq!(
            spin_hint_detail(Some((-1, t0)), t0 + Duration::from_micros(80)),
            " (hint -1 ms, started +80 us after asked+0 ms)"
        );
    }

    /// ADR 0177: the knob is on when set and not `0`.
    #[test]
    fn diag_knob_is_on_when_set_and_not_zero() {
        assert!(!diag_from(None));
        assert!(!diag_from(Some("0")));
        assert!(!diag_from(Some(" 0 ")));
        assert!(diag_from(Some("1")));
        assert!(diag_from(Some("")));
        assert!(diag_from(Some("yes")));
    }

    /// ADR 0177: a diag line names the renderer and its role, one line, newline-terminated.
    #[test]
    fn diag_log_line_names_channel_slot_and_role() {
        let d = DiagLog {
            channel: "2".into(),
            slot: "b".into(),
        };
        assert_eq!(
            d.line(true, "second paints 12 probes 0"),
            "noplayout-renderer: diag ch 2 slot b active: second paints 12 probes 0\n"
        );
        assert_eq!(
            d.line(false, "x"),
            "noplayout-renderer: diag ch 2 slot b standby: x\n"
        );
    }

    /// ADR 0177: one open record at a time (the oldest), answered by the first paint after it;
    /// a fast answer is counted but not said, a slow one is said with its latency, and an open
    /// record is reported unanswered once at 150 ms (before the 250 ms K2g).
    #[test]
    fn probe_diag_opens_one_record_answers_it_and_warns_once() {
        const MS: u64 = 1_000_000;
        let mut p = ProbeDiag::default();
        assert_eq!(p.tick(5 * MS, 3, 4 * MS), None, "nothing open");
        // Probe at 100 ms with 3 paints; a paint at 120 ms answers it in 20 ms: counted, not said.
        p.probe(7, 100 * MS, 1_000, 3);
        assert_eq!(p.tick(110 * MS, 3, 0), None);
        assert_eq!(p.tick(121 * MS, 4, 120 * MS), None);
        assert!(p.open.is_none());
        // A slow answer: probe at 200 ms, paint at 260 ms → said with +60 ms and the probe stamp.
        p.probe(8, 200 * MS, 2_000, 4);
        // A second probe while one is open keeps the oldest record (and counts the probe).
        p.probe(9, 300 * MS, 3_000, 4);
        assert_eq!(p.open.as_ref().map(|o| o.seq), Some(8));
        assert_eq!(
            p.tick(261 * MS, 5, 260 * MS),
            Some(ProbeNote::Answered {
                seq: 8,
                latency_ns: 60 * MS,
                probe_utc_ms: 2_000
            })
        );
        assert_eq!(p.take_second(), (3, 2, 60 * MS));
        assert_eq!(p.take_second(), (0, 0, 0), "deltas");
        // Unanswered: open at 400 ms, nothing by 550 ms → one warning, none after, then answered.
        p.probe(10, 400 * MS, 4_000, 5);
        assert_eq!(p.tick(540 * MS, 5, 390 * MS), None);
        assert_eq!(
            p.tick(551 * MS, 5, 390 * MS),
            Some(ProbeNote::Unanswered {
                seq: 10,
                open_ns: 151 * MS
            })
        );
        assert_eq!(ago(551 * MS, 390 * MS), "161 ms ago");
        assert_eq!(ago(551 * MS, 0), "none", "no paint yet");
        assert_eq!(p.tick(600 * MS, 5, 390 * MS), None, "said once");
        assert_eq!(
            p.tick(701 * MS, 6, 700 * MS),
            Some(ProbeNote::Answered {
                seq: 10,
                latency_ns: 300 * MS,
                probe_utc_ms: 4_000
            })
        );
        assert_eq!(p.take_second(), (1, 1, 300 * MS));
    }

    #[test]
    fn ui_probe_reports_queue_time_and_the_age_of_a_waiting_task() {
        let p = UiProbe::default();
        assert_eq!(p.on_ping(1_000_000), (true, 0), "first ping posts a task");
        assert_eq!(
            p.on_ping(101_000_000),
            (false, 100_000),
            "still waiting: age reported, no second task"
        );
        p.ran(121_000_000);
        assert_eq!(p.on_ping(201_000_000), (true, 120_000), "last queue time");
        p.ran(201_500_000);
        assert_eq!(p.on_ping(301_000_000), (true, 500));
        // A hung UI thread: latency grows past K4's 500 ms while the ipc thread still answers.
        assert_eq!(p.on_ping(901_000_000).1, 600_000);
    }

    /// ADR 0085: a begin-frame raised while one is still pending collapses into it, and the
    /// issue lateness is measured against the deadline that was raised.
    #[test]
    fn begin_frame_due_collapses_and_measures_issue_lateness() {
        let d = BeginFrameDue::default();
        assert!(d.take(10).is_none());
        d.raise(1_000);
        d.raise(2_000);
        assert_eq!(d.collapsed.load(Ordering::Relaxed), 1);
        assert_eq!(
            d.take(2_300),
            Some(300),
            "lateness against the raised deadline"
        );
        assert!(d.take(2_400).is_none(), "taken once");
        assert_eq!(d.issued.load(Ordering::Relaxed), 1);
        assert_eq!(d.late_max_ns.swap(0, Ordering::Relaxed), 300);
        d.raise(5_000);
        assert_eq!(d.take(5_010), Some(10));
        assert_eq!(d.late_max_ns.load(Ordering::Relaxed), 10);
    }

    /// ADR 0102: a late line only past P/4, at most 20 per one-second window, the rest counted.
    #[test]
    fn late_lines_apply_the_p4_rule_and_the_20_per_second_limit() {
        const P: u64 = 16_683_333; // 59.94 Hz
        let mut ll = LateLines::new(P);
        assert!(!ll.admit(P / 4, 1_000), "exactly P/4 is not late");
        assert!(ll.admit(P / 4 + 1, 1_000), "just over P/4 is");
        assert!(!ll.admit(0, 1_000));
        // 19 more fill the window (the first admitted one counts), the 21st is suppressed.
        for i in 0..19 {
            assert!(ll.admit(P, 2_000 + i), "line {} of 20", i + 2);
        }
        assert!(!ll.admit(P, 500_000_000), "21st in the window");
        assert!(!ll.admit(P, 999_999_999));
        assert_eq!(ll.take_suppressed(), 2);
        assert_eq!(ll.take_suppressed(), 0, "reported once");
        // A new second: lines flow again.
        assert!(ll.admit(P, 1_000 + 1_000_000_000));
        assert_eq!(ll.take_suppressed(), 0);
    }

    /// R-D2 #3: the active renderer never opens a preview, even one configured as the standby
    /// that was promoted (its `preview_url` is still `Some`).
    #[test]
    fn open_preview_is_refused_while_active_or_without_a_page() {
        assert_eq!(
            open_preview_refusal(true, true, true),
            Some("active renderer")
        );
        assert_eq!(
            open_preview_refusal(false, false, false),
            Some("no Configure yet")
        );
        assert!(open_preview_refusal(false, true, false).is_some());
        assert_eq!(open_preview_refusal(false, true, true), None);
    }

    #[test]
    fn parses_engine_arguments() {
        let o = parse_options(&args(&[
            "--channel",
            "1",
            "--slot",
            "b",
            "--cache-dir",
            "/c",
        ]))
        .unwrap();
        assert_eq!(
            o,
            Options {
                channel: "1".into(),
                slot: "b".into(),
                cache_dir: PathBuf::from("/c"),
            }
        );
        assert!(
            parse_options(&args(&[
                "--channel",
                "1",
                "--slot",
                "c",
                "--cache-dir",
                "/c"
            ]))
            .is_err()
        );
        assert!(parse_options(&args(&["--channel", "1"])).is_err());
    }

    #[test]
    fn splits_the_cef_version_string() {
        assert_eq!(
            split_cef_version("156.0.31+ge603d97+chromium-156.0.8078.100"),
            ("156.0.31".to_owned(), "156.0.8078.100".to_owned())
        );
        assert_eq!(
            split_cef_version("1.2.3"),
            ("1.2.3".to_owned(), "unknown".to_owned())
        );
    }

    #[test]
    fn compiled_cef_matches_the_pin() {
        let (cef, _) = split_cef_version(cef_host::CEF_VERSION_FULL);
        assert_eq!(
            cef, "156.0.31",
            "cef crate pin is =156.7.0+156.0.31 (PLAN §3)"
        );
    }
}
