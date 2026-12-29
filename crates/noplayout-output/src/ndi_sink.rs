//! `NdiSink` behind M1's lanes and the NDI side of the output process (M2-D3, M2-D4, PLAN
//! §2.10.1, §5.4): one sender thread per plane, three owned frames per sender (one in the SDK,
//! one queued, one being filled), `tc(k)` and the diagnostic metadata on every frame,
//! `connection_count` polled by the sender's own thread at most once a second, runtime
//! detection at start / on `ConfigureOutput` / on `NdiCheckAgain`, and the per-sender stats the
//! 1 Hz report carries. The pacer never calls the SDK.

use crate::fault::Fault;
use crate::pacer::Stats;
use crate::sink::{FillType, FrameSink, Lane, LaneEntry, Lanes, Layout, Plane, Row, Snapshot};
use noplayout_frames::clock::Rate;
use noplayout_ndi::{self as ndi, Frame, NdiApi, Runtime, RuntimeMissing, SenderConfig};
use noplayout_proto::{
    Event, NdiConfig, NdiLayout, NdiRuntime, NdiSenderStats, SenderKind, SenderState,
};
use std::io;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// `connection_count` is read at most this often per sender (M2-D3).
pub const POLL_EVERY: Duration = Duration::from_secs(1);
/// Owned frames per sender: one in the SDK, one queued, one being filled (§5.4).
pub const FRAMES_PER_SENDER: usize = 3;
/// How long `rebuild` waits for the old sender threads to finish (and drop their SDK senders)
/// before creating the new ones: a lane leaves on its next `take` once stopped, so a healthy
/// lane is gone in well under one slot; a blocked `submit` (K5) is what the bound is for.
pub const REBUILD_DRAIN: Duration = Duration::from_millis(1500);

/// One sender's live numbers, written by its lane thread, read by the 1 Hz report.
#[derive(Debug)]
pub struct NdiLaneStats {
    pub name: String,
    pub kind: SenderKind,
    pub receivers: AtomicU32,
    pub submitted: AtomicU64,
    /// Set when the sender could not be created or a submit failed; shown as `Error`.
    pub error: Mutex<Option<String>>,
}

impl NdiLaneStats {
    fn new(name: &str, kind: SenderKind, error: Option<String>) -> Arc<Self> {
        Arc::new(NdiLaneStats {
            name: name.to_owned(),
            kind,
            receivers: AtomicU32::new(0),
            submitted: AtomicU64::new(0),
            error: Mutex::new(error),
        })
    }
}

/// One configured sender as the report sees it: its numbers and, when it runs, its lane.
#[derive(Debug, Clone)]
pub struct NdiReport {
    pub stats: Arc<NdiLaneStats>,
    pub lane: Option<Arc<Lane>>,
}

impl NdiReport {
    /// The `NdiSenderStats` row (M2-D5): `Error` with its detail, else `Slow` while a submit
    /// has been in flight ≥ 250 ms, else `Sending` with receivers or `Waiting` without.
    pub fn snapshot(&self, now_ns: u64) -> NdiSenderStats {
        let error = self
            .stats
            .error
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let receivers = self.stats.receivers.load(Ordering::Relaxed);
        let in_flight = self
            .lane
            .as_ref()
            .map(|l| l.in_flight_since.load(Ordering::Acquire))
            .filter(|&s| s != 0)
            .map_or(0, |s| now_ns.saturating_sub(s));
        let (state, detail) = match error {
            Some(e) => (SenderState::Error, Some(e)),
            None if in_flight >= crate::pacer::SENDER_SLOW_NS => (
                SenderState::Slow,
                Some(slow_detail(in_flight, SystemTime::now())),
            ),
            None if receivers > 0 => (SenderState::Sending, None),
            None => (SenderState::Waiting, None),
        };
        NdiSenderStats {
            name: self.stats.name.clone(),
            kind: self.stats.kind,
            state,
            receivers,
            submitted: self.stats.submitted.load(Ordering::Relaxed),
            detail,
        }
    }
}

/// The `Slow` row's `detail` (UI.md rev 4.1 §6, ADR 0101): `A frame took ⟨n⟩ ms to send at
/// @⟨utc_ms⟩`, ⟨n⟩ the whole milliseconds the submit has been in flight and ⟨utc_ms⟩ the Unix
/// time when it started (`now` minus the in-flight time). The UI turns the marker into the
/// local clock and appends "(limit 250 ms)…" itself; nothing here formats a time zone.
pub fn slow_detail(in_flight_ns: u64, now: SystemTime) -> String {
    let started = now
        .checked_sub(Duration::from_nanos(in_flight_ns))
        .unwrap_or(now)
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    format!(
        "A frame took {} ms to send at @{started}",
        in_flight_ns / 1_000_000
    )
}

/// The plane and wire format one sender kind carries (M2-D1, M2-D3).
pub fn plane_of(kind: SenderKind) -> (Plane, ndi::PixelFormat) {
    match kind {
        SenderKind::FillAlpha => (Plane::FillAlpha, ndi::PixelFormat::Bgra),
        SenderKind::Fill => (Plane::Fill, ndi::PixelFormat::Bgrx),
        SenderKind::Key => (Plane::Key, ndi::PixelFormat::Bgrx),
    }
}

/// The conversion row an `NdiConfig` needs.
pub fn row_of(cfg: &NdiConfig) -> Row {
    let layout = match cfg.layout {
        NdiLayout::FillAlpha => Layout::FillAlpha,
        NdiLayout::FillKey => Layout::FillKey,
    };
    let fill = match cfg.fill_type {
        noplayout_proto::FillType::Shaped => FillType::Shaped,
        noplayout_proto::FillType::Unshaped => FillType::Unshaped,
    };
    (layout, fill)
}

/// One NDI sender behind a lane. Only its lane's thread touches it.
pub struct NdiSink {
    sender: Box<dyn ndi::Sender>,
    kind: SenderKind,
    format: ndi::PixelFormat,
    row: Row,
    cfg: SenderConfig,
    /// Frames the SDK has handed back, ready to fill.
    spare: Vec<Frame>,
    stats: Arc<NdiLaneStats>,
    last_poll: Option<Instant>,
}

impl NdiSink {
    pub fn new(
        sender: Box<dyn ndi::Sender>,
        kind: SenderKind,
        row: Row,
        cfg: SenderConfig,
        stats: Arc<NdiLaneStats>,
    ) -> Self {
        let (_, format) = plane_of(kind);
        NdiSink {
            sender,
            kind,
            format,
            row,
            cfg,
            spare: Vec::with_capacity(FRAMES_PER_SENDER),
            stats,
            last_poll: None,
        }
    }

    /// `connection_count`, at most once per [`POLL_EVERY`].
    fn poll(&mut self) {
        if self.last_poll.is_some_and(|t| t.elapsed() < POLL_EVERY) {
            return;
        }
        self.last_poll = Some(Instant::now());
        match self.sender.connection_count() {
            Ok(n) => self.stats.receivers.store(n, Ordering::Relaxed),
            Err(e) => noplayout_proto::stderr_line!(
                "noplayout-output: {} connection_count: {e}",
                self.cfg.name
            ),
        }
    }
}

impl FrameSink for NdiSink {
    fn submit(&mut self, _plane: Plane, s: &Snapshot) -> io::Result<()> {
        let conv = s.converted(self.row);
        let (w, h) = (s.width, s.height);
        let mut frame = self
            .spare
            .pop()
            .filter(|f| f.fits(w, h, self.format))
            .unwrap_or_else(|| Frame::new(w, h, self.format, &self.cfg));
        match self.kind {
            SenderKind::FillAlpha | SenderKind::Fill => frame.data.copy_from_slice(&conv.fill),
            // The KEY sender expands the 1-bpp key into its own frame (M2-D1): that is the copy
            // into the owned NDI frame it must make anyway.
            SenderKind::Key => {
                let key = conv.key.as_deref().unwrap_or(&[]);
                if key.len() * 4 == frame.data.len() {
                    noplayout_pixels::expand_key(key, &mut frame.data);
                } else {
                    return Err(io::Error::other(
                        "snapshot has no KEY plane for this sender",
                    ));
                }
            }
        }
        frame.timecode_100ns = s.tc_100ns;
        frame.metadata = ndi::metadata_xml(s.k, s.inc, s.paint_seq);
        match self.sender.submit(frame) {
            Ok(Some(back)) => {
                if self.spare.len() < FRAMES_PER_SENDER {
                    self.spare.push(back);
                }
            }
            Ok(None) => {}
            Err(e) => {
                *self.stats.error.lock().unwrap_or_else(|p| p.into_inner()) = Some(e.to_string());
                return Err(io::Error::other(e));
            }
        }
        self.stats.submitted.fetch_add(1, Ordering::Relaxed);
        self.poll();
        Ok(())
    }

    fn idle(&mut self) {
        self.poll();
    }

    fn finish(&mut self) -> io::Result<()> {
        // Drain the SDK so the frame it holds is released before the sender is dropped.
        let _ = self.sender.reclaim();
        Ok(())
    }
}

/// The output process's NDI state, owned by the control thread (M2-D2, M2-D4).
pub struct NdiState {
    api: Arc<dyn NdiApi>,
    runtime: Option<Box<dyn Runtime>>,
    missing: Option<RuntimeMissing>,
    config: Option<NdiConfig>,
    configure_error: Option<String>,
    /// Reapers still owning old SDK senders. Configure cannot acknowledge drop until zero.
    dropping: Arc<AtomicU64>,
    rate: Rate,
    lanes: Arc<Lanes>,
    /// The lanes that stay whatever the NDI configuration (M1 dump or counting lanes).
    fixed: Vec<LaneEntry>,
    ndi_lanes: Vec<LaneEntry>,
    joins: Vec<std::thread::JoinHandle<io::Result<()>>>,
    stats: Arc<Stats>,
    fault: Option<Fault>,
    block_k: Arc<AtomicU64>,
    /// Tests only: wraps each new NDI lane's sink (the oracle self-tests land injection 8
    /// deterministically, `oracle_tests::HoldBlocked`). Not compiled into the product.
    #[cfg(test)]
    pub(crate) wrap_sink: Option<SinkWrap>,
}

/// See [`NdiState::wrap_sink`].
#[cfg(test)]
pub(crate) type SinkWrap =
    Arc<dyn Fn(Plane, Box<dyn FrameSink>) -> Box<dyn FrameSink> + Send + Sync>;

impl NdiState {
    pub fn new(
        api: Arc<dyn NdiApi>,
        rate: Rate,
        lanes: Arc<Lanes>,
        fixed: Vec<LaneEntry>,
        stats: Arc<Stats>,
        fault: Option<Fault>,
        block_k: Arc<AtomicU64>,
    ) -> Self {
        NdiState {
            api,
            runtime: None,
            missing: None,
            config: None,
            configure_error: None,
            dropping: Arc::new(AtomicU64::new(0)),
            rate,
            lanes,
            fixed,
            ndi_lanes: Vec::new(),
            joins: Vec::new(),
            stats,
            fault,
            block_k,
            #[cfg(test)]
            wrap_sink: None,
        }
    }

    /// Run detection now (start, "Check again"). Returns the `NdiRuntime` event to send.
    pub fn detect(&mut self) -> Event {
        match self.api.detect() {
            Ok(rt) => {
                let version = rt.version();
                noplayout_proto::stderr_line!("noplayout-output: NDI runtime {version}");
                self.runtime = Some(rt);
                self.missing = None;
                Event::NdiRuntime(NdiRuntime::Found { version })
            }
            Err(m) => {
                noplayout_proto::stderr_line!("noplayout-output: {m}");
                self.runtime = None;
                self.missing = Some(m.clone());
                Event::NdiRuntime(NdiRuntime::Missing {
                    searched: m.searched,
                    detail: m.detail,
                    install_url: m.install_url.to_owned(),
                })
            }
        }
    }

    /// `Down::NdiCheckAgain` (M2-D4): detect again in this process. The senders are rebuilt only
    /// when that changes something: the runtime newly found (they could not start before) or a
    /// configured sender not running. On a healthy runtime with every configured sender live
    /// this is a no-op for the senders: the SDK refuses a second sender with a live sender's
    /// name on the same host (`NDIlib_send_create` returns null), so re-creating them would
    /// take the output off NDI (kit `RUN-BENCH` on `m1-159`: every `ctl ndi-check` after start
    /// left both senders in `error`).
    pub fn check_again(&mut self) -> Vec<Event> {
        let had_runtime = self.runtime.is_some();
        let ev = self.detect();
        let live = self.ndi_lanes.len();
        let configured = self.config.as_ref().map_or(0, |c| c.senders().len());
        if had_runtime && self.runtime.is_some() && live == configured {
            noplayout_proto::stderr_line!(
                "noplayout-output: check again: runtime present, {live} of {configured} configured NDI sender(s) running, senders kept"
            );
            return vec![ev];
        }
        self.rebuild();
        vec![ev]
    }

    /// `Down::ConfigureOutput`'s NDI half (M2-D2): idempotent; a changed `ndi` replaces the
    /// senders; `None` removes them. Detection runs (and its event is sent) when NDI is
    /// enabled and no runtime has been found yet.
    pub fn configure(&mut self, ndi: Option<NdiConfig>) -> Vec<Event> {
        let mut events = Vec::new();
        if ndi.is_some() && self.runtime.is_none() {
            events.push(self.detect());
        }
        if self.config == ndi
            && (self.runtime.is_some() || ndi.is_none())
            && !self.ndi_lanes.is_empty()
        {
            return events; // same senders, already running
        }
        self.config = ndi;
        self.rebuild();
        events
    }

    /// Stop the current NDI lanes and start the configured ones (if the runtime is there). The
    /// old lanes are given `REBUILD_DRAIN` to finish and drop their senders *before* the new
    /// ones are created: the SDK refuses a sender whose name is still live on this host, so a
    /// create-then-drop order fails every same-name sender. A lane still stuck after that (a
    /// blocked `submit`, K5's business) is reaped in the background and its name may fail to
    /// create, which the report then says.
    fn rebuild(&mut self) {
        for e in self.ndi_lanes.drain(..) {
            e.lane.stop();
        }
        let mut joins = std::mem::take(&mut self.joins);
        let deadline = std::time::Instant::now() + REBUILD_DRAIN;
        while !joins.is_empty() && std::time::Instant::now() < deadline {
            let (done, pending): (Vec<_>, Vec<_>) =
                joins.into_iter().partition(|j| j.is_finished());
            for j in done {
                let _ = j.join();
            }
            joins = pending;
            if !joins.is_empty() {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        if !joins.is_empty() {
            noplayout_proto::stderr_line!(
                "noplayout-output: {} NDI sender thread(s) still running after {:?}; reaping in the background",
                joins.len(),
                REBUILD_DRAIN
            );
        }
        // Let the stuck threads finish off their sinks without holding the control thread (a
        // stuck one is K5's business, not ours).
        if !joins.is_empty() {
            self.dropping.fetch_add(1, Ordering::Release);
            let dropping = self.dropping.clone();
            if let Err(e) = std::thread::Builder::new()
                .name("sender-reaper".into())
                .spawn(move || {
                    for j in joins {
                        let _ = j.join();
                    }
                    dropping.fetch_sub(1, Ordering::Release);
                })
            {
                // The counter deliberately stays nonzero: dropping JoinHandles is not
                // proof the SDK senders exited. K5/K6 must recycle this process.
                noplayout_proto::stderr_line!("noplayout-output: cannot start sender reaper: {e}");
            }
        }
        let mut reports = Vec::new();
        if let Some(cfg) = &self.config {
            let row = row_of(cfg);
            for (name, kind) in cfg.senders() {
                let (plane, _) = plane_of(kind);
                let Some(rt) = &self.runtime else {
                    let detail = self
                        .missing
                        .as_ref()
                        .map_or(ndi::RUNTIME_MISSING_DETAIL.to_owned(), |m| m.detail.clone());
                    reports.push(NdiReport {
                        stats: NdiLaneStats::new(&name, kind, Some(detail)),
                        lane: None,
                    });
                    continue;
                };
                let scfg = SenderConfig {
                    name: name.clone(),
                    rate_num: self.rate.num,
                    rate_den: self.rate.den,
                };
                let sender = match rt.create_sender(&scfg) {
                    Ok(s) => s,
                    Err(e) => {
                        noplayout_proto::stderr_line!("noplayout-output: {e}");
                        reports.push(NdiReport {
                            stats: NdiLaneStats::new(&name, kind, Some(e.to_string())),
                            lane: None,
                        });
                        continue;
                    }
                };
                let stats = NdiLaneStats::new(&name, kind, None);
                let sink = NdiSink::new(sender, kind, row, scfg, stats.clone());
                let lane = Arc::new(Lane::new(name.clone()));
                let hook = match self.fault.map(|f| f.kind) {
                    Some(crate::fault::Kind::Block(p, ms))
                        if p == plane || (p == Plane::Fill && plane == Plane::FillAlpha) =>
                    {
                        Some(crate::fault::submit_hook(plane, ms, self.block_k.clone()))
                    }
                    _ => None,
                };
                let sink: Box<dyn FrameSink> = Box::new(sink);
                #[cfg(test)]
                let sink = match &self.wrap_sink {
                    Some(w) => w(plane, sink),
                    None => sink,
                };
                match lane.spawn(plane, sink, hook) {
                    Ok(j) => self.joins.push(j),
                    Err(e) => {
                        noplayout_proto::stderr_line!(
                            "noplayout-output: cannot start sender {name}: {e}"
                        );
                        reports.push(NdiReport {
                            stats: NdiLaneStats::new(&name, kind, Some(e.to_string())),
                            lane: None,
                        });
                        continue;
                    }
                }
                noplayout_proto::stderr_line!(
                    "noplayout-output: NDI sender {name} ({kind:?}) started"
                );
                reports.push(NdiReport {
                    stats,
                    lane: Some(lane.clone()),
                });
                self.ndi_lanes.push(LaneEntry { plane, row, lane });
            }
        }
        let mut all = self.fixed.clone();
        all.extend(self.ndi_lanes.iter().cloned());
        self.lanes.set(all);
        self.configure_error = reports.iter().find_map(|r| {
            r.stats
                .error
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
        });
        self.stats.set_ndi_reports(reports);
    }

    /// Result of the last configure, read only on the control path (ADR 0120).
    pub fn configuration_error(&self) -> Option<String> {
        self.configure_error.clone().or_else(|| {
            (self.dropping.load(Ordering::Acquire) != 0)
                .then(|| "an old NDI sender has not stopped yet".into())
        })
    }

    /// Stop everything (shutdown).
    pub fn stop(&mut self) {
        for e in &self.ndi_lanes {
            e.lane.stop();
        }
    }
}
