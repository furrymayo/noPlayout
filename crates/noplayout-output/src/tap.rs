//! The program monitor tap (M2-D6, PLAN §2.4a, §4.1, E-013): every `every_n`-th snapshot,
//! newest wins, goes to a monitor thread that composites it over a checkerboard, downscales it
//! to the monitor size, JPEG-encodes it and sends `MonitorUp::Frame` on the monitor-only local
//! socket named by `NOPLAYOUT_MONITOR_NAME`, under credits (`MONITOR_CREDITS` to start, one
//! per frame, `MonitorDown::Credit` returns them). No credit → the frame is dropped and
//! counted. The pacer only ever swaps an `Arc` into the slot: nothing here can delay it.

use crate::pacer::Stats;
use crate::sink::{FillType, Snapshot};
use interprocess::local_socket::{Stream, prelude::*};
use noplayout_pixels::monitor::{Monitor, Planes};
use noplayout_proto::{
    self as proto, MonitorConfig, MonitorDown, MonitorFrame, MonitorSource, MonitorUp,
};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// The pacer's side of the tap: a one-deep slot and the current settings.
#[derive(Debug)]
pub struct TapSlot {
    newest: Mutex<Option<Arc<Snapshot>>>,
    cv: Condvar,
    /// A client is connected and wants frames; the pacer skips the slot otherwise.
    enabled: AtomicBool,
    stop: AtomicBool,
    every_n: AtomicU32,
    config: Mutex<MonitorConfig>,
}

impl Default for TapSlot {
    fn default() -> Self {
        let cfg = MonitorConfig::default();
        TapSlot {
            newest: Mutex::new(None),
            cv: Condvar::new(),
            enabled: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            every_n: AtomicU32::new(cfg.every_n),
            config: Mutex::new(cfg),
        }
    }
}

impl TapSlot {
    /// Tap every n-th slot (0 and 1 both mean every slot).
    pub fn every_n(&self) -> u64 {
        u64::from(self.every_n.load(Ordering::Relaxed).max(1))
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// `ConfigureOutput`'s monitor half: size, quality and cadence.
    pub fn configure(&self, cfg: MonitorConfig) {
        self.every_n.store(cfg.every_n, Ordering::Relaxed);
        *self.config.lock().unwrap_or_else(|p| p.into_inner()) = cfg;
    }

    pub fn config(&self) -> MonitorConfig {
        *self.config.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Newest wins; never blocks beyond the slot's own mutex.
    pub fn offer(&self, snap: Arc<Snapshot>) {
        *self.newest.lock().unwrap_or_else(|p| p.into_inner()) = Some(snap);
        self.cv.notify_one();
    }

    fn take(&self) -> Option<Arc<Snapshot>> {
        let mut g = self.newest.lock().unwrap_or_else(|p| p.into_inner());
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
        self.enabled.store(false, Ordering::Relaxed);
        self.cv.notify_all();
    }
}

/// Connect to the engine's monitor socket `name`, send `Hello`, and run the monitor thread
/// that encodes and sends frames under credits. Returns once connected (the thread runs on).
pub fn start_client(
    slot: Arc<TapSlot>,
    name: &str,
    token: String,
    stats: Arc<Stats>,
) -> std::io::Result<()> {
    let socket = proto::socket_name(name)?;
    let stream = Arc::new(Stream::connect(socket)?);
    let credits = Arc::new(AtomicU32::new(proto::MONITOR_CREDITS));
    {
        let mut tx = &*stream;
        proto::write_frame(
            &mut tx,
            &MonitorUp::Hello {
                proto: proto::PROTO_VERSION,
                token,
                source: MonitorSource::Program,
            },
        )
        .map_err(std::io::Error::other)?;
    }
    // Credits come back on the same socket; a reader thread adds them.
    let (rx_stream, rx_credits, rx_slot) = (stream.clone(), credits.clone(), slot.clone());
    std::thread::Builder::new()
        .name("monitor-credits".into())
        .spawn(move || {
            let mut rx = &*rx_stream;
            loop {
                match proto::read_frame::<_, MonitorDown>(&mut rx) {
                    Ok(MonitorDown::Credit { n }) => {
                        rx_credits.fetch_add(n, Ordering::AcqRel);
                    }
                    Err(e) => {
                        noplayout_proto::stderr_line!(
                            "noplayout-output: monitor socket closed ({e})"
                        );
                        rx_slot.enabled.store(false, Ordering::Relaxed);
                        return;
                    }
                }
            }
        })?;
    slot.enabled.store(true, Ordering::Relaxed);
    std::thread::Builder::new()
        .name("monitor-tap".into())
        .spawn(move || run(&slot, &stream, &credits, &stats))?;
    Ok(())
}

fn run(slot: &TapSlot, stream: &Stream, credits: &AtomicU32, stats: &Stats) {
    let mut cfg = slot.config();
    let mut mon = Monitor::new(cfg.width, cfg.height, cfg.quality);
    let mut tx = stream;
    while let Some(snap) = slot.take() {
        if !slot.enabled() {
            stats.monitor_dropped.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        // Spend a credit before the encode: without one the frame is dropped unencoded.
        let got = credits
            .try_update(Ordering::AcqRel, Ordering::Acquire, |c| c.checked_sub(1))
            .is_ok();
        if !got {
            stats.monitor_dropped.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        let now = slot.config();
        if now != cfg {
            cfg = now;
            mon = Monitor::new(cfg.width, cfg.height, cfg.quality);
        }
        let Some((row, conv)) = snap.rows.first() else {
            stats.monitor_dropped.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        let planes = Planes {
            fill: &conv.fill,
            key: conv.key.as_deref(),
            premultiplied: row.1 == FillType::Shaped,
        };
        let jpeg = match mon.encode_planes(&planes, snap.width, snap.height) {
            Ok(j) => j.to_vec(),
            Err(e) => {
                noplayout_proto::stderr_line!("noplayout-output: monitor encode: {e}");
                stats.monitor_dropped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
        };
        let frame = MonitorUp::Frame(MonitorFrame {
            k: snap.k,
            width: cfg.width,
            height: cfg.height,
            jpeg,
        });
        if let Err(e) = proto::write_frame(&mut tx, &frame) {
            noplayout_proto::stderr_line!(
                "noplayout-output: monitor send failed ({e}); monitor off"
            );
            slot.enabled.store(false, Ordering::Relaxed);
            stats.monitor_dropped.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        stats.monitor_sent.fetch_add(1, Ordering::Relaxed);
    }
}
