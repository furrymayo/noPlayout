//! Snapshots, per-plane sender threads and sinks (PLAN §2.4a, §5.4).
//!
//! The pacer converts a paint once per needed row into an immutable [`Snapshot`] and offers it
//! to each plane's [`Lane`]: a one-deep queue, newest wins. Each lane's thread owns one
//! [`FrameSink`] and is the only caller of `submit`; the pacer never calls a sink, so a blocked
//! sink cannot delay the clock or the other plane. M1's [`DumpSink`] and M2's
//! [`crate::ndi_sink::NdiSink`] sit behind the same lanes (M2-D3).

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

pub use noplayout_pixels::{Converted, FillType, Layout};

/// One of M2-D1's conversion rows.
pub type Row = (Layout, FillType);

/// M1's dump/oracle path: FILL straight BGRX + 1-bpp KEY, unchanged (M2-D1).
pub const DUMP_ROW: Row = (Layout::FillKey, FillType::Unshaped);

/// How long a lane waits for a snapshot before giving its sink an `idle` call (M2-D3: the NDI
/// sender polls `connection_count` on a 1 s idle timeout).
pub const IDLE_POLL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    Fill,
    Key,
    /// Fill + Alpha: the one BGRA plane.
    FillAlpha,
}

impl Plane {
    pub fn label(self) -> &'static str {
        match self {
            Plane::Fill => "fill",
            Plane::Key => "key",
            Plane::FillAlpha => "fill-alpha",
        }
    }

    /// This plane's bytes of a converted row.
    pub fn bytes(self, c: &Converted) -> &[u8] {
        match self {
            Plane::Fill | Plane::FillAlpha => &c.fill,
            Plane::Key => c.key.as_deref().unwrap_or(&[]),
        }
    }

    /// Bytes per pixel in [`Self::bytes`].
    pub fn bpp(self) -> usize {
        match self {
            Plane::Fill | Plane::FillAlpha => 4,
            Plane::Key => 1,
        }
    }
}

/// Counters shared by the pacer, the lanes and the snapshots.
#[derive(Debug, Default)]
pub struct Counters {
    pub submit_blocked: AtomicU64,
    pub pair_partial: AtomicU64,
}

/// One output slot: `k`, `tc(k)` and the paint it carries, converted once per row (§5.4).
#[derive(Debug)]
pub struct Snapshot {
    pub k: u64,
    pub tc_100ns: i64,
    pub inc: u64,
    pub paint_seq: u64,
    pub painted_at_ns: u64,
    /// Resent because no newer paint was ready (§5.3).
    pub held: bool,
    pub width: u32,
    pub height: u32,
    /// The rows the active lanes need (normally one), each converted once.
    pub rows: Rows,
    /// Planes this snapshot was dropped from (displaced before `submit`).
    dropped: AtomicU8,
    planes: u8,
    counters: Arc<Counters>,
}

/// The converted rows of one paint.
pub type Rows = Arc<Vec<(Row, Arc<Converted>)>>;

impl Snapshot {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        k: u64,
        tc_100ns: i64,
        meta: noplayout_frames::PaintMeta,
        held: bool,
        rows: Rows,
        planes: u8,
        counters: Arc<Counters>,
    ) -> Self {
        Self {
            k,
            tc_100ns,
            inc: meta.inc,
            paint_seq: meta.paint_seq,
            painted_at_ns: meta.painted_at_ns,
            held,
            width: meta.width,
            height: meta.height,
            rows,
            dropped: AtomicU8::new(0),
            planes,
            counters,
        }
    }

    /// The converted pixels of `row`. A row the snapshot was not converted for (a lane set
    /// changed while the previous paint is held) falls back to the first row it has.
    pub fn converted(&self, row: Row) -> &Converted {
        self.rows
            .iter()
            .find(|(r, _)| *r == row)
            .or_else(|| self.rows.first())
            .map(|(_, c)| c.as_ref())
            .expect("a snapshot carries at least one converted row")
    }

    #[cfg(test)]
    pub fn plane(&self, row: Row, p: Plane) -> &[u8] {
        p.bytes(self.converted(row))
    }
}

impl Drop for Snapshot {
    /// A slot that reached some planes but not all is a partial pair (§5.4).
    fn drop(&mut self) {
        let d = *self.dropped.get_mut();
        if d > 0 && d < self.planes {
            self.counters.pair_partial.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// M1's conversion, premultiplied BGRA (CEF) → FILL + KEY ([`DUMP_ROW`]): a thin call into
/// `noplayout-pixels` (S2 measures it; the dump bytes are unchanged from M1).
pub fn convert(src: &[u8], width: u32, height: u32, stride: u32) -> Converted {
    noplayout_pixels::convert(src, width, height, stride, DUMP_ROW.0, DUMP_ROW.1)
}

/// Where a plane's frames go. `submit` may block; only its lane's thread calls it.
pub trait FrameSink: Send {
    fn submit(&mut self, plane: Plane, snap: &Snapshot) -> io::Result<()>;
    /// Nothing was queued for [`IDLE_POLL`]; a sink may poll its own state here (M2-D3).
    fn idle(&mut self) {}
    /// Flush and close; called once when the lane stops.
    fn finish(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// K5 report state the 10 Hz monitor keeps per lane (§5.4).
#[derive(Debug, Default)]
pub struct K5State {
    pub slow_reported: bool,
    pub stuck_reported: bool,
    /// `in_flight_since` of the submit last reported as a `SenderStall`.
    pub stalled_at: u64,
}

/// A plane's one-deep queue and its thread's progress (§5.4).
#[derive(Debug, Default)]
pub struct Lane {
    /// What `SenderStall`/`SenderStuck` name: the plane for a dump lane, the NDI source name
    /// for an NDI lane (PLAN §4.2).
    pub label: String,
    queue: Mutex<LaneQueue>,
    cv: Condvar,
    /// `mono_ns` when the current `submit` started; 0 while idle.
    pub in_flight_since: AtomicU64,
    pub last_submit_k: AtomicU64,
    pub submitted: AtomicU64,
    /// The last completed `submit` that took at least `SENDER_SLOW_NS`: `(started, took_ns)`.
    /// The monitor reports it if its sampling missed the submit while in flight.
    pub slow_done: Mutex<Option<(u64, u64)>>,
    /// Every completed `submit` that took at least `SENDER_SLOW_NS` (`slow_done` keeps only the
    /// last). Tests only: the oracle self-test bounds the monitor's `SenderStall` reports by it.
    #[cfg(test)]
    pub slow_submits: AtomicU64,
    /// Tests only: set under the queue lock when `take` hands the thread a snapshot, cleared
    /// once its `submit` has returned, so [`Lane::is_idle`] has no gap between the dequeue and
    /// `in_flight_since` (t_bc254e09 review R1).
    #[cfg(test)]
    in_hand: std::sync::atomic::AtomicBool,
    pub k5: Mutex<K5State>,
    /// Snapshots this lane displaced from its own queue (newest wins) — the per-lane share of
    /// `Counters::submit_blocked`. The sender thread reads it across each `submit` to log a
    /// blocked send with its duration and the frames it cost.
    pub displaced: AtomicU64,
    /// `mono_ns` of the last blocked-send line, so a wedged sink logs once a second, not per slot.
    blocked_log_ns: AtomicU64,
    /// Of `displaced`: the share that happened while this lane's thread was inside `submit`
    /// (the SDK's send call held it) …
    pub displaced_in_submit: AtomicU64,
    /// … and the share that happened while the thread was between submits, waiting in `take`
    /// (it was not blocked; it was not running: a scheduling hole or a late wake). S1b run 4's
    /// 1080p59.94 B row displaced 3 slots with no blocked-send line, so the two are told apart.
    pub displaced_waiting: AtomicU64,
}

/// A blocked send: the SDK's send call held the lane's thread while at least one later slot
/// was offered and displaced (S1b run 2: ~50–65 ms, 3 frames, in 2160p59.94 A and 1080p59.94 B).
/// Logged by the sender thread; `blocked_send_line` is the text so tests can read it.
pub fn blocked_send_line(label: &str, plane: Plane, k: u64, took_ns: u64, dropped: u64) -> String {
    format!(
        "noplayout-output: blocked send: lane {label} plane {} slot {k} took {:.1} ms, {dropped} frame{} displaced",
        plane.label(),
        took_ns as f64 / 1e6,
        if dropped == 1 { "" } else { "s" },
    )
}

/// A late lane wake: slots were offered and displaced while the lane's thread was between
/// submits (in `take`), so the sender was not in the SDK; `waited_ns` is the time from the end
/// of its previous submit to this take. Logged by the sender thread, rate-limited with the
/// blocked-send line.
pub fn late_wake_line(label: &str, plane: Plane, k: u64, waited_ns: u64, dropped: u64) -> String {
    format!(
        "noplayout-output: late lane wake: lane {label} plane {} slot {k} waited {:.1} ms, {dropped} frame{} displaced before take",
        plane.label(),
        waited_ns as f64 / 1e6,
        if dropped == 1 { "" } else { "s" },
    )
}

#[derive(Debug, Default)]
struct LaneQueue {
    next: Option<Arc<Snapshot>>,
    stop: bool,
}

/// What a lane's thread got from its queue.
pub enum Take {
    Snap(Arc<Snapshot>),
    Idle,
    Stop,
}

impl Lane {
    pub fn new(label: impl Into<String>) -> Self {
        Lane {
            label: label.into(),
            ..Lane::default()
        }
    }

    /// Newest wins: a snapshot still queued is dropped from this plane only.
    pub fn offer(&self, snap: Arc<Snapshot>, counters: &Counters) {
        let mut q = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(old) = q.next.replace(snap) {
            counters.submit_blocked.fetch_add(1, Ordering::Relaxed);
            self.displaced.fetch_add(1, Ordering::Relaxed);
            old.dropped.fetch_add(1, Ordering::Relaxed);
        }
        self.cv.notify_one();
    }

    /// Nothing queued, nothing taken and not yet submitted, and nothing in `submit` (tests pace
    /// a virtual clock on it): no queued or taken snapshot is still waiting for its `submit` to
    /// return (a snapshot displaced from the queue is never submitted).
    #[cfg(test)]
    pub fn is_idle(&self) -> bool {
        let q = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        q.next.is_none()
            && !self.in_hand.load(Ordering::Acquire)
            && self.in_flight_since.load(Ordering::Acquire) == 0
    }

    pub fn stop(&self) {
        let mut q = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        q.stop = true;
        self.cv.notify_one();
    }

    /// The next snapshot, `Idle` after `idle` without one, `Stop` once stopped and drained.
    pub fn take(&self, idle: Duration) -> Take {
        let mut q = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        let deadline = std::time::Instant::now() + idle;
        loop {
            if let Some(s) = q.next.take() {
                #[cfg(test)]
                self.in_hand.store(true, Ordering::Release);
                return Take::Snap(s);
            }
            if q.stop {
                return Take::Stop;
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                return Take::Idle;
            }
            q = self
                .cv
                .wait_timeout(q, deadline - now)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }

    /// The sender thread: elevated, takes the newest snapshot, submits it, records progress.
    pub fn spawn(
        self: &Arc<Self>,
        plane: Plane,
        mut sink: Box<dyn FrameSink>,
        hook: Option<crate::fault::SubmitHook>,
    ) -> io::Result<std::thread::JoinHandle<io::Result<()>>> {
        let lane = self.clone();
        let name = if lane.label.is_empty() {
            format!("sender-{}", plane.label())
        } else {
            format!("sender-{}", lane.label)
        };
        std::thread::Builder::new().name(name).spawn(move || {
            noplayout_frames::clock::elevate_current_thread();
            let mut idle_from = noplayout_frames::clock::mono_ns();
            // `displaced` as of the end of this thread's last submit (0 before the first: slots
            // displaced before the thread ever ran were displaced while it was not running).
            let mut displaced_idle = 0u64;
            loop {
                let snap = match lane.take(IDLE_POLL) {
                    Take::Snap(s) => s,
                    Take::Idle => {
                        sink.idle();
                        continue;
                    }
                    Take::Stop => break,
                };
                let since = noplayout_frames::clock::mono_ns().max(1);
                lane.in_flight_since.store(since, Ordering::Release);
                let displaced_before = lane.displaced.load(Ordering::Relaxed);
                // Slots displaced while this thread was between submits (waiting in `take`):
                // the sender was not held by the SDK, it was not running. Counted and logged
                // apart from a blocked send so a run's counters say which one it was.
                let dropped_waiting = displaced_before.saturating_sub(displaced_idle);
                if dropped_waiting > 0 {
                    lane.displaced_waiting
                        .fetch_add(dropped_waiting, Ordering::Relaxed);
                    let last = lane.blocked_log_ns.load(Ordering::Relaxed);
                    if since.saturating_sub(last) >= 1_000_000_000 {
                        lane.blocked_log_ns.store(since, Ordering::Relaxed);
                        noplayout_proto::stderr_line!(
                            "{}",
                            late_wake_line(
                                &lane.label,
                                plane,
                                snap.k,
                                since.saturating_sub(idle_from),
                                dropped_waiting
                            )
                        );
                    }
                }
                if let Some(h) = &hook {
                    h(plane, snap.k);
                }
                let r = sink.submit(plane, &snap);
                lane.in_flight_since.store(0, Ordering::Release);
                #[cfg(test)]
                lane.in_hand.store(false, Ordering::Release);
                let now = noplayout_frames::clock::mono_ns();
                idle_from = now;
                let took = now.saturating_sub(since);
                if took >= crate::pacer::SENDER_SLOW_NS {
                    #[cfg(test)]
                    lane.slow_submits.fetch_add(1, Ordering::Relaxed);
                    *lane.slow_done.lock().unwrap_or_else(|p| p.into_inner()) = Some((since, took));
                }
                // A blocked send: later slots were offered and displaced while this `submit`
                // held the thread. Log it with the duration, the lane and what it cost, at most
                // once a second per lane (the 1 Hz counters carry the rest).
                let dropped = lane
                    .displaced
                    .load(Ordering::Relaxed)
                    .saturating_sub(displaced_before);
                displaced_idle = displaced_before + dropped;
                if dropped > 0 {
                    lane.displaced_in_submit
                        .fetch_add(dropped, Ordering::Relaxed);
                    let last = lane.blocked_log_ns.load(Ordering::Relaxed);
                    if now.saturating_sub(last) >= 1_000_000_000 {
                        lane.blocked_log_ns.store(now, Ordering::Relaxed);
                        noplayout_proto::stderr_line!(
                            "{}",
                            blocked_send_line(&lane.label, plane, snap.k, took, dropped)
                        );
                    }
                }
                lane.last_submit_k.store(snap.k, Ordering::Relaxed);
                lane.submitted.fetch_add(1, Ordering::Relaxed);
                if let Err(e) = r {
                    noplayout_proto::stderr_line!("noplayout-output: {} sink: {e}", lane.label);
                }
            }
            sink.finish()
        })
    }
}

/// One lane as the pacer and the monitor see it: its plane, the conversion row its sink
/// reads, and the NDI sender report it feeds (none for a dump lane).
#[derive(Debug, Clone)]
pub struct LaneEntry {
    #[cfg_attr(not(test), allow(dead_code))]
    pub plane: Plane,
    pub row: Row,
    pub lane: Arc<Lane>,
}

/// The current lane set, replaced whole when `ConfigureOutput` changes the senders (M2-D2).
/// The pacer takes a reference per slot; nothing holds the lock across a `submit`.
#[derive(Debug, Default)]
pub struct Lanes {
    current: Mutex<Arc<Vec<LaneEntry>>>,
}

impl Lanes {
    pub fn get(&self) -> Arc<Vec<LaneEntry>> {
        self.current
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn set(&self, lanes: Vec<LaneEntry>) {
        *self.current.lock().unwrap_or_else(|p| p.into_inner()) = Arc::new(lanes);
    }

    /// Stop every lane (shutdown).
    pub fn stop_all(&self) {
        for e in self.get().iter() {
            e.lane.stop();
        }
    }
}

/// Rectangles to keep from each frame (`x,y,w,h`); empty keeps the whole frame.
pub type Crop = Vec<[u32; 4]>;

pub fn parse_crop(s: &str) -> Result<[u32; 4], String> {
    let v: Vec<u32> = s
        .split(',')
        .map(|p| p.trim().parse::<u32>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("bad crop {s}: expected x,y,w,h"))?;
    <[u32; 4]>::try_from(v).map_err(|_| format!("bad crop {s}: expected x,y,w,h"))
}

/// Writes each slot to `<dir>/<plane>/<k>.raw` plus one JSON line in `<dir>/<plane>.jsonl`
/// (`k`, `tc`, the paint, `held`, geometry). FILL is BGRA, KEY one byte per pixel. With a crop
/// list, only those rectangles are written, row by row in list order.
///
/// The files are written on the sink's own thread behind a bounded queue of [`DUMP_QUEUE`]
/// slots: a file system that is slow to create or close a file (the real-time scan on Windows
/// CI) does not read as a stalled sender. A queue that stays full still blocks `submit`, so a
/// dump that cannot keep up is still seen as one (ADR 0070 §4).
pub struct DumpSink {
    tx: Option<std::sync::mpsc::SyncSender<DumpJob>>,
    writer: Option<std::thread::JoinHandle<io::Result<()>>>,
    /// Tests only: the one-time writer pause, if any ([`DumpSink::create_stalling`]).
    #[cfg(test)]
    stall: Option<Arc<WriterStall>>,
    /// Tests only: jobs queued and not yet written ([`DumpSink::pending_jobs`]).
    #[cfg(test)]
    pending: Arc<AtomicU64>,
}

/// Slots a dump may run behind its sender before `submit` blocks.
pub const DUMP_QUEUE: usize = 16;

struct DumpJob {
    k: u64,
    tc_100ns: i64,
    inc: u64,
    paint_seq: u64,
    painted_at_ns: u64,
    held: bool,
    width: u32,
    height: u32,
    pixels: Arc<Converted>,
    /// Tests only: counts this job in [`DumpSink::pending_jobs`] until it is dropped.
    #[cfg(test)]
    _pending: PendingJob,
}

/// Tests only: one job in its sink's pending count, from `submit` until the job is dropped:
/// by the writer once its file and index line are written (the end of that loop pass, or a
/// write error), or with a send that failed.
#[cfg(test)]
struct PendingJob(Arc<AtomicU64>);

#[cfg(test)]
impl PendingJob {
    fn new(n: &Arc<AtomicU64>) -> Self {
        n.fetch_add(1, Ordering::AcqRel);
        Self(n.clone())
    }
}

#[cfg(test)]
impl Drop for PendingJob {
    fn drop(&mut self) {
        // Release: the job's file and index line are written before the count drops.
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl DumpSink {
    pub fn create(dir: &Path, plane: Plane, crop: Crop) -> io::Result<Self> {
        Self::create_with(dir, plane, crop, std::time::Duration::ZERO)
    }

    /// `slow`: extra time each file takes, standing in for a slow file system (tests).
    pub(crate) fn create_with(
        dir: &Path,
        plane: Plane,
        crop: Crop,
        slow: std::time::Duration,
    ) -> io::Result<Self> {
        std::fs::create_dir_all(dir.join(plane.label()))?;
        let index = BufWriter::new(File::create(dir.join(format!("{}.jsonl", plane.label())))?);
        let dir = dir.join(plane.label());
        let (tx, rx) = std::sync::mpsc::sync_channel::<DumpJob>(DUMP_QUEUE);
        let writer = std::thread::Builder::new()
            .name(format!("dump-{}", plane.label()))
            .spawn(move || write_dump(&dir, plane, &crop, index, &rx, slow))?;
        Ok(Self {
            tx: Some(tx),
            writer: Some(writer),
            #[cfg(test)]
            stall: None,
            #[cfg(test)]
            pending: Arc::new(AtomicU64::new(0)),
        })
    }

    /// Tests only: the jobs `submit` has queued that the writer has not finished (file and
    /// index line written). A harness clock waits for it to reach 0 before the next slot, so
    /// the queue never fills behind a slow file (t_b2316526).
    #[cfg(test)]
    pub(crate) fn pending_jobs(&self) -> Arc<AtomicU64> {
        self.pending.clone()
    }

    /// Tests only: [`DumpSink::create`] whose writer pauses for `stall` once, before creating
    /// its `file`-th file (1-based): a file system that pauses mid-run (Windows CI,
    /// t_1b194f86). The pause starts once the queue behind that file is full and the next
    /// `submit` is blocking, as it is on Windows CI where the writer trails the pacer, so the
    /// whole `stall` lands on that `submit` however fast the pacer runs. A harness whose clock
    /// waits for the writer never fills the queue; the pause then starts after
    /// [`WRITER_STALL_FILL_WAIT`], as it also would behind a pacer too slow to queue
    /// `DUMP_QUEUE` + 1 jobs in that time. The writer prints which it was.
    #[cfg(test)]
    pub(crate) fn create_stalling(
        dir: &Path,
        plane: Plane,
        crop: Crop,
        file: u64,
        stall: Duration,
    ) -> io::Result<Self> {
        let s = Arc::new(WriterStall {
            file,
            stall,
            written: AtomicU64::new(0),
            submitted: AtomicU64::new(0),
            fired: std::sync::atomic::AtomicBool::new(false),
        });
        let plane_dir = dir.join(plane.label());
        {
            let mut v = WRITER_STALLS.lock().unwrap_or_else(|p| p.into_inner());
            v.retain(|(d, _)| *d != plane_dir);
            v.push((plane_dir, s.clone()));
        }
        let mut sink = Self::create(dir, plane, crop)?;
        sink.stall = Some(s);
        Ok(sink)
    }

    /// Tests only: whether the [`DumpSink::create_stalling`] pause for `plane` under `dir` has
    /// been taken; forgets it either way.
    #[cfg(test)]
    pub(crate) fn take_writer_stall(dir: &Path, plane: Plane) -> bool {
        let plane_dir = dir.join(plane.label());
        let mut v = WRITER_STALLS.lock().unwrap_or_else(|p| p.into_inner());
        let fired = v
            .iter()
            .any(|(d, s)| *d == plane_dir && s.fired.load(Ordering::Acquire));
        v.retain(|(d, _)| *d != plane_dir);
        fired
    }

    /// Stop the writer and return its result (the first write error, if any).
    fn join(&mut self) -> io::Result<()> {
        self.tx = None;
        match self.writer.take().map(std::thread::JoinHandle::join) {
            None => Ok(()),
            Some(Ok(r)) => r,
            Some(Err(_)) => Err(io::Error::other("the dump writer panicked")),
        }
    }
}

/// Tests only: a one-time pause a dump writer takes before one file create
/// ([`DumpSink::create_stalling`]), found by the writer through [`WRITER_STALLS`].
#[cfg(test)]
struct WriterStall {
    /// The file (1-based, in submit order) the pause comes before.
    file: u64,
    stall: Duration,
    /// Files this writer has started.
    written: AtomicU64,
    /// Jobs this sink's `submit` has queued or is queueing.
    submitted: AtomicU64,
    fired: std::sync::atomic::AtomicBool,
}

/// Tests only: the pending [`WriterStall`]s by plane directory, so parallel tests don't share
/// one.
#[cfg(test)]
static WRITER_STALLS: Mutex<Vec<(std::path::PathBuf, Arc<WriterStall>)>> = Mutex::new(Vec::new());

/// Tests only: how long a stalling writer waits for its queue to fill before it pauses anyway.
#[cfg(test)]
pub(crate) const WRITER_STALL_FILL_WAIT: Duration = Duration::from_secs(5);

/// Tests only: take this writer's pause if the file about to be created is the stalled one.
#[cfg(test)]
fn writer_stall(dir: &Path) {
    let Some(s) = WRITER_STALLS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .find(|(d, _)| d == dir)
        .map(|(_, s)| s.clone())
    else {
        return;
    };
    if s.written.fetch_add(1, Ordering::AcqRel) + 1 != s.file {
        return;
    }
    // This writer holds job `file`; the queue is full once `DUMP_QUEUE` more are queued, and
    // the `submit` after those is the one that blocks.
    let blocking = s.file + DUMP_QUEUE as u64 + 1;
    let until = std::time::Instant::now() + WRITER_STALL_FILL_WAIT;
    let mut filled = false;
    while std::time::Instant::now() < until {
        // `submitted` counts a job before its send; with one producer, `blocking` counted means
        // jobs up to `blocking - 1` are sent, the queue is full, and `submit` `blocking` (in
        // flight since before it counted) cannot return until this file is written.
        if s.submitted.load(Ordering::Acquire) >= blocking {
            filled = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    // Which way it went, for a failing run's output: a full queue puts the pause on a
    // `submit`; a drained one (a clock that waits for the writer) puts it on the clock.
    eprintln!(
        "noplayout-output test: {} writer stall {} ms before file {}: {}",
        dir.display(),
        s.stall.as_millis(),
        s.file,
        if filled {
            "queue full, a submit is blocked"
        } else {
            "fill wait expired before a blocked submit was seen"
        }
    );
    std::thread::sleep(s.stall);
    s.fired.store(true, Ordering::Release);
}

fn write_dump(
    dir: &Path,
    plane: Plane,
    crop: &Crop,
    mut index: BufWriter<File>,
    rx: &std::sync::mpsc::Receiver<DumpJob>,
    slow: std::time::Duration,
) -> io::Result<()> {
    let bpp = plane.bpp();
    for s in rx {
        if !slow.is_zero() {
            std::thread::sleep(slow);
        }
        #[cfg(test)]
        writer_stall(dir);
        let data = plane.bytes(&s.pixels);
        let (w, h) = (s.width as usize, s.height as usize);
        let mut f = BufWriter::new(File::create(dir.join(format!("{:08}.raw", s.k)))?);
        if crop.is_empty() {
            f.write_all(data)?;
        } else {
            for &[x, y, cw, ch] in crop {
                let (x, y) = (x as usize, y as usize);
                let cw = (cw as usize).min(w.saturating_sub(x));
                let ch = (ch as usize).min(h.saturating_sub(y));
                for row in y..y + ch {
                    let start = (row * w + x) * bpp;
                    f.write_all(&data[start..start + cw * bpp])?;
                }
            }
        }
        f.flush()?;
        drop(f);
        writeln!(
            index,
            "{{\"k\":{},\"tc\":{},\"inc\":{},\"paintSeq\":{},\"paintedAt\":{},\"held\":{},\"width\":{},\"height\":{},\"bpp\":{},\"crop\":{:?}}}",
            s.k,
            s.tc_100ns,
            s.inc,
            s.paint_seq,
            s.painted_at_ns,
            s.held,
            s.width,
            s.height,
            bpp,
            crop
        )?;
        // Per line, so a harness can follow the dump while it is written (S7a).
        index.flush()?;
    }
    index.flush()
}

impl FrameSink for DumpSink {
    fn submit(&mut self, _plane: Plane, s: &Snapshot) -> io::Result<()> {
        let pixels = s
            .rows
            .iter()
            .find(|(r, _)| *r == DUMP_ROW)
            .or_else(|| s.rows.first())
            .map(|(_, c)| c.clone())
            .ok_or_else(|| io::Error::other("snapshot without pixels"))?;
        let job = DumpJob {
            k: s.k,
            tc_100ns: s.tc_100ns,
            inc: s.inc,
            paint_seq: s.paint_seq,
            painted_at_ns: s.painted_at_ns,
            held: s.held,
            width: s.width,
            height: s.height,
            pixels,
            #[cfg(test)]
            _pending: PendingJob::new(&self.pending),
        };
        #[cfg(test)]
        if let Some(st) = &self.stall {
            st.submitted.fetch_add(1, Ordering::AcqRel);
        }
        let sent = self.tx.as_ref().map(|tx| tx.send(job));
        match sent {
            Some(Ok(())) => Ok(()),
            // The writer stopped on an error: report it.
            _ => match self.join() {
                Ok(()) => Err(io::Error::other("the dump writer stopped")),
                Err(e) => Err(e),
            },
        }
    }

    fn finish(&mut self) -> io::Result<()> {
        self.join()
    }
}

impl Drop for DumpSink {
    fn drop(&mut self) {
        let _ = self.join();
    }
}

/// Counts submissions only (no dump requested): keeps the lanes and monitor real.
pub struct NullSink;

impl FrameSink for NullSink {
    fn submit(&mut self, _plane: Plane, _snap: &Snapshot) -> io::Result<()> {
        Ok(())
    }
}
