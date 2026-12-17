//! Acceptance-only persistent co-load receiver. Original receiver/analyze rules, no product code.
use noplayout_frames::clock;
use noplayout_ndi::{Grafton, ReceivedFrame, Runtime};
use noplayout_oracle::{
    analyze::{Mode, Spec},
    receiver::{self, Fill, FillFrame, KeyFrame, Layout, Options, ReceiverFields, ReceiverReport},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[path = "m5_coload_transport_controls/controls.rs"]
mod controls;
#[path = "m5_capture_pair/receipt_io.rs"]
mod receipt_io;
const MAX_FACTS: usize = 150_000;
const MAX_SECONDS: u64 = 2100;

fn wall() -> Result<u64, String> {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis(),
    )
    .map_err(|e| e.to_string())
}
fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value[key]
        .as_str()
        .ok_or_else(|| format!("missing co-load {key}"))
}
fn options(group: &Value) -> Result<Options, String> {
    let name = text(group, "name")?;
    if !name.starts_with("NOPLAYOUT M5 ") || name.len() > 256 || name.chars().any(char::is_control)
    {
        return Err("unowned co-load source refused before network activity".into());
    }
    let layout = match text(group, "layout")? {
        "fill-key" => Layout::FillKey,
        "fill-alpha" => Layout::FillAlpha,
        _ => return Err("unknown co-load layout".into()),
    };
    let fill = match text(group, "fill")? {
        "shaped" => Fill::Shaped,
        "unshaped" => Fill::Unshaped,
        _ => return Err("unknown co-load fill type".into()),
    };
    let mut opts = Options::new(
        Spec {
            mode: Mode::A,
            num: 60_000,
            den: 1001,
            warmup: 120,
            first_air: false,
            width: None,
            height: None,
        },
        name,
        layout,
    );
    opts.fill = fill;
    let exact = layout.sources(name);
    let expected: Vec<&str> = group["sources"]
        .as_array()
        .ok_or("missing exact source names")?
        .iter()
        .map(|s| s.as_str().ok_or("invalid exact source name"))
        .collect::<Result<_, _>>()?;
    if exact.iter().map(String::as_str).collect::<Vec<_>>() != expected {
        return Err("co-load configured source set mismatch".into());
    }
    Ok(opts)
}
struct Facts {
    opts: Options,
    fills: Vec<FillFrame>,
    keys: Vec<KeyFrame>,
    fill_wall: Vec<u64>,
    key_wall: Vec<u64>,
    lead_in: usize,
    watchdog: noplayout_oracle::watchdog::Watchdog,
}
impl Facts {
    fn new(opts: Options) -> Self {
        let watchdog = noplayout_oracle::watchdog::Watchdog::new(
            Instant::now(),
            opts.layout == Layout::FillKey,
            opts.lead_in_timeout,
            opts.frame_timeout,
        );
        Self {
            opts,
            fills: Vec::with_capacity(MAX_FACTS),
            keys: Vec::with_capacity(MAX_FACTS),
            fill_wall: Vec::with_capacity(MAX_FACTS),
            key_wall: Vec::with_capacity(MAX_FACTS),
            lead_in: 0,
            watchdog,
        }
    }
    fn observe(&mut self, decoded: Decoded, stamp: u64) -> Result<(), String> {
        match decoded {
            Decoded::Key(decoded) => {
                if self.keys.len() >= MAX_FACTS {
                    return Err("co-load decoded KEY memory cap".into());
                }
                if self
                    .keys
                    .last()
                    .is_some_and(|k| k.tc_100ns > decoded.tc_100ns)
                {
                    return Err("co-load KEY timecode regressed".into());
                }
                self.keys.push(*decoded);
                self.key_wall.push(stamp);
            }
            Decoded::Fill(decoded) => {
                if self.fills.is_empty() && decoded.a.is_none() {
                    self.lead_in += 1;
                    return Ok(());
                }
                if self.fills.len() >= MAX_FACTS {
                    return Err("co-load decoded FILL memory cap".into());
                }
                if self
                    .fills
                    .last()
                    .is_some_and(|f| f.tc_100ns > decoded.tc_100ns)
                {
                    return Err("co-load FILL timecode regressed".into());
                }
                if self.fills.is_empty() {
                    let before = self.keys.partition_point(|k| k.tc_100ns < decoded.tc_100ns);
                    self.keys.drain(..before);
                    self.key_wall.drain(..before);
                }
                self.fills.push(*decoded);
                self.fill_wall.push(stamp);
            }
        }
        Ok(())
    }
    fn final_snapshot(&self, runtime: &str) -> Result<(ReceiverReport, u64), String> {
        // Closure has no unsettled-prefix exception: every retained fact goes
        // to the original judge, including a last FILL with no exact KEY.
        if self.fills.len() < self.opts.spec.warmup + self.opts.frames {
            return Err("co-load original warmup/frame minimum not reached at close".into());
        }
        let mut stamp = *self.fill_wall.last().ok_or("co-load no final FILL")?;
        if self.opts.layout == Layout::FillKey {
            stamp = stamp.min(*self.key_wall.last().ok_or("co-load no final KEY")?);
        }
        let fields = ReceiverFields {
            source: self.opts.name.clone(),
            runtime_version: runtime.into(),
            sources_found: self.opts.layout.sources(&self.opts.name),
            lead_in: self.lead_in,
            ..ReceiverFields::default()
        };
        Ok((
            receiver::judge(&self.opts, &self.fills, &self.keys, fields),
            stamp,
        ))
    }
    fn snapshot(&self, runtime: &str) -> Result<(ReceiverReport, u64), String> {
        let fill = self.fills.last().ok_or("co-load no readable FILL")?;
        let watermark = if self.opts.layout == Layout::FillKey {
            fill.tc_100ns
                .min(self.keys.last().ok_or("co-load no KEY")?.tc_100ns)
        } else {
            fill.tc_100ns
        };
        // Include EVERY earlier fact, matched or not. Only the unsettled suffix
        // waits for its opposite-plane frontier. No best-match filtering.
        let nf = self.fills.partition_point(|f| f.tc_100ns <= watermark);
        let nk = self.keys.partition_point(|k| k.tc_100ns <= watermark);
        if nf < self.opts.spec.warmup + self.opts.frames {
            return Err("co-load original warmup/frame minimum not reached".into());
        }
        let mut stamp = *self
            .fill_wall
            .get(nf - 1)
            .ok_or("co-load missing FILL watermark")?;
        if self.opts.layout == Layout::FillKey {
            stamp = stamp.min(
                *self
                    .key_wall
                    .get(nk.checked_sub(1).ok_or("co-load missing settled KEY")?)
                    .ok_or("co-load missing KEY watermark")?,
            );
        }
        let fields = ReceiverFields {
            source: self.opts.name.clone(),
            runtime_version: runtime.into(),
            sources_found: self.opts.layout.sources(&self.opts.name),
            lead_in: self.lead_in,
            ..ReceiverFields::default()
        };
        Ok((
            receiver::judge(&self.opts, &self.fills[..nf], &self.keys[..nk], fields),
            stamp,
        ))
    }
}
enum Decoded {
    Fill(Box<FillFrame>),
    Key(Box<KeyFrame>),
}
impl Decoded {
    fn frame(layout: Layout, key: bool, at: u64, frame: &ReceivedFrame) -> Result<Self, String> {
        if frame.width > 1920
            || frame.height > 1080
            || frame.data.len() != frame.width as usize * frame.height as usize * 4
        {
            return Err("co-load invalid received raster extent".into());
        }
        Ok(if key {
            Self::Key(Box::new(receiver::decode_key(at, frame)))
        } else {
            Self::Fill(Box::new(receiver::decode_fill(at, frame, layout)))
        })
    }
    fn json(&self) -> Value {
        match self {
            Self::Fill(f) => {
                json!({"plane":"FILL","arrivalNs":f.arrival_ns,"timecode":f.tc_100ns,"width":f.width,"height":f.height,"fourcc":f.fourcc,"rateNum":f.rate_num,"rateDen":f.rate_den,"a":f.a,"b":f.b,"alpha":f.alpha,"rampColour":f.ramp_colour,"rampAlpha":f.ramp_alpha})
            }
            Self::Key(k) => {
                json!({"plane":"KEY","arrivalNs":k.arrival_ns,"timecode":k.tc_100ns,"width":k.width,"height":k.height,"fourcc":k.fourcc,"rateNum":k.rate_num,"rateDen":k.rate_den,"alphaN":k.alpha_n,"rampErrors":k.ramp_errors,"rampAlpha":k.ramp_alpha})
            }
        }
    }
}
struct Got {
    group: usize,
    wall: u64,
    arrival: Instant,
    decoded: Decoded,
}
// Stop prevents a NEW capture, not delivery of a frame already returned by an
// in-flight capture. This matches receiver.rs receive_thread's stop boundary.
// The shutdown coordinator lets KEY reach the quiesced FILL frontier under the
// original watchdog and outer close bounds. No resampling or replacement pair.
fn receive_frames(
    mut capture: impl FnMut() -> Result<Option<ReceivedFrame>, String>,
    group: usize,
    key: bool,
    layout: Layout,
    stop: &AtomicBool,
    failed: &AtomicBool,
    tx: &mpsc::SyncSender<Got>,
) {
    while !stop.load(Ordering::Relaxed) {
        match capture() {
            Ok(Some(frame)) => {
                let arrival = Instant::now();
                let at = clock::mono_ns();
                let Ok(wall) = wall() else {
                    failed.store(true, Ordering::Relaxed);
                    return;
                };
                let Ok(decoded) = Decoded::frame(layout, key, at, &frame) else {
                    failed.store(true, Ordering::Relaxed);
                    return;
                };
                if tx
                    .try_send(Got {
                        group,
                        wall,
                        arrival,
                        decoded,
                    })
                    .is_err()
                {
                    failed.store(true, Ordering::Relaxed);
                    return;
                }
            }
            Ok(None) => {}
            Err(_) => {
                failed.store(true, Ordering::Relaxed);
                return;
            }
        }
    }
}
fn retain(got: Got, facts: &mut [Facts], log: &mut fs::File) -> Result<(), String> {
    use std::io::Write;
    if log.metadata().map_err(|e| e.to_string())?.len() >= 512 * 1024 * 1024 {
        return Err("co-load decoded evidence disk cap".into());
    }
    writeln!(
        log,
        "{}",
        json!({"group":got.group,"frameUnixMs":got.wall,"decoded":got.decoded.json()})
    )
    .and_then(|()| log.flush())
    .map_err(|e| e.to_string())?;
    let (plane, readable) = match &got.decoded {
        Decoded::Fill(f) => (noplayout_oracle::watchdog::Plane::Fill, f.a.is_some()),
        Decoded::Key(_) => (noplayout_oracle::watchdog::Plane::Key, true),
    };
    facts[got.group]
        .watchdog
        .observe(plane, got.arrival, readable);
    facts[got.group].observe(got.decoded, got.wall)
}
fn envelope(
    plan: &Value,
    facts: &[Facts],
    runtime: &str,
    phase: &str,
    seq: u64,
    closed: bool,
) -> Result<(Value, bool), String> {
    let mut sources = Vec::new();
    let mut stamp = u64::MAX;
    let mut pass = true;
    for fact in facts {
        let (report, watermark) = if closed {
            fact.final_snapshot(runtime)?
        } else {
            fact.snapshot(runtime)?
        };
        stamp = stamp.min(watermark);
        pass &= report.report.pass;
        for name in fact.opts.layout.sources(&fact.opts.name) {
            sources.push(json!({"source":name,"rateNum":60_000,"rateDen":1001,"report":report}));
        }
    }
    let value = json!({"runId":text(plan,"runId")?,"phase":phase,"requestSeq":seq,"writtenUnixMs":stamp,"sources":sources});
    if serde_json::to_vec(&value).map_err(|e| e.to_string())?.len() > 256 * 1024 {
        return Err("co-load full oracle report exceeds consumer bound".into());
    }
    Ok((value, pass))
}
struct OwnedReceiver {
    group: usize,
    key: bool,
    stop: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}
fn drain_pending(
    rx: &mpsc::Receiver<Got>,
    facts: &mut [Facts],
    log: &mut fs::File,
) -> Result<(), String> {
    // At most 1024 queued facts. After FILL joins, this includes EVERY remaining
    // captured FILL even if continuing KEY workers append during the drain.
    for _ in 0..1024 {
        let Ok(got) = rx.try_recv() else {
            break;
        };
        retain(got, facts, log)?;
    }
    Ok(())
}
fn shutdown_receivers(
    mut workers: Vec<OwnedReceiver>,
    rx: &mpsc::Receiver<Got>,
    facts: &mut [Facts],
    log: &mut fs::File,
    failed: &AtomicBool,
    graceful: bool,
) -> Result<(), String> {
    // Original target-completion order: fix the ACTUAL last captured FILL
    // first; do not cancel KEY merely because no capture was in flight.
    for worker in workers.iter().filter(|w| !w.key) {
        worker.stop.store(true, Ordering::Relaxed);
    }
    let coordinated = (|| {
        if !graceful {
            return Err("co-load work failed before graceful shutdown".into());
        }
        while workers.iter().any(|w| !w.key) {
            if failed.load(Ordering::Relaxed) {
                return Err("co-load receiver failure while quiescing FILL".into());
            }
            if let Some(stall) = facts.iter().find_map(|f| f.watchdog.check(Instant::now())) {
                return Err(format!("co-load original watchdog at shutdown: {stall:?}"));
            }
            let mut i = 0;
            while i < workers.len() {
                if !workers[i].key && workers[i].thread.is_finished() {
                    workers
                        .swap_remove(i)
                        .thread
                        .join()
                        .map_err(|_| "co-load FILL thread failed")?;
                } else {
                    i += 1;
                }
            }
            if workers.iter().any(|w| !w.key) {
                if let Ok(got) = rx.recv_timeout(Duration::from_millis(10)) {
                    retain(got, facts, log)?;
                }
                drain_pending(rx, facts, log)?;
            }
        }
        drain_pending(rx, facts, log)?;
        let frontiers = facts
            .iter()
            .map(|f| {
                f.fills
                    .last()
                    .map(|last| last.tc_100ns)
                    .ok_or("co-load no FILL frontier at shutdown")
            })
            .collect::<Result<Vec<_>, _>>()?;
        use noplayout_oracle::watchdog::Plane;
        for fact in facts.iter_mut() {
            fact.watchdog.mark_done(Plane::Fill);
        }
        loop {
            for (group, fact) in facts.iter_mut().enumerate() {
                if fact.opts.layout == Layout::FillKey
                    && fact
                        .keys
                        .last()
                        .is_some_and(|k| k.tc_100ns >= frontiers[group])
                {
                    fact.watchdog.mark_done(Plane::Key);
                    for worker in workers.iter().filter(|w| w.key && w.group == group) {
                        worker.stop.store(true, Ordering::Relaxed);
                    }
                }
            }
            if failed.load(Ordering::Relaxed) {
                return Err("co-load receiver failure during KEY frontier drain".into());
            }
            if facts.iter().all(|f| f.watchdog.complete()) {
                return Ok(());
            }
            if let Some(stall) = facts.iter().find_map(|f| f.watchdog.check(Instant::now())) {
                return Err(format!(
                    "co-load original watchdog at KEY frontier: {stall:?}"
                ));
            }
            if workers
                .iter()
                .any(|w| w.key && !facts[w.group].watchdog.complete() && w.thread.is_finished())
            {
                return Err("co-load KEY thread ended before FILL frontier".into());
            }
            match rx.recv_timeout(Duration::from_millis(10)) {
                Ok(got) => retain(got, facts, log)?,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("co-load KEY drain disconnected before frontier".into());
                }
            }
            drain_pending(rx, facts, log)?;
        }
    })();
    // Always stop/join only owned receivers and retain returned in-flight facts.
    // The unchanged Python two-second outer close still owns forced cleanup;
    // this helper grants no fresh timeout or acceptance grace.
    for worker in &workers {
        worker.stop.store(true, Ordering::Relaxed);
    }
    let mut panicked = false;
    for worker in workers {
        panicked |= worker.thread.join().is_err();
    }
    while let Ok(got) = rx.try_recv() {
        retain(got, facts, log)?;
    }
    if panicked {
        return Err("co-load receiving thread failed".into());
    }
    if failed.load(Ordering::Relaxed) {
        return Err("co-load owned receiver/session failed; no replacement baseline".into());
    }
    coordinated
}
fn run(plan: &Value, root: &Path) -> Result<(), String> {
    let groups = plan["groups"].as_array().ok_or("missing co-load groups")?;
    if groups.len() != 2 {
        return Err("co-load requires exactly two channels".into());
    }
    let mut facts = groups
        .iter()
        .map(|g| options(g).map(Facts::new))
        .collect::<Result<Vec<_>, _>>()?;
    let names: Vec<String> = facts
        .iter()
        .flat_map(|f| f.opts.layout.sources(&f.opts.name))
        .collect();
    if names.iter().collect::<std::collections::HashSet<_>>().len() != names.len() {
        return Err("co-load duplicate owned sources".into());
    }
    // All names/options are validated BEFORE loading/initializing the network SDK.
    let runtime = Grafton::new()
        .detect_runtime()
        .map_err(|_| "co-load NDI runtime unavailable; no override permitted".to_string())?;
    // Find every exact source before starting ANY capture worker; discovery of a
    // later plane must not stall/drain an earlier receiver into a queue failure.
    let find_started = Instant::now();
    let mut discovered = Vec::new();
    for (group, fact) in facts.iter().enumerate() {
        for (plane, name) in fact.opts.layout.sources(&fact.opts.name).iter().enumerate() {
            let source = runtime
                .find_source(
                    name,
                    fact.opts
                        .find_timeout
                        .saturating_sub(find_started.elapsed())
                        .max(Duration::from_millis(500)),
                )
                .map_err(|_| "co-load source discovery failed")?
                .ok_or("co-load exact owned source absent")?;
            if !noplayout_ndi::source_matches(source.name(), name) {
                return Err("co-load finder did not match exact owned sender name".into());
            }
            discovered.push((group, plane == 1, fact.opts.layout, source));
        }
    }
    let failed = Arc::new(AtomicBool::new(false));
    // Only decoded facts cross this bounded channel. Four raw rasters maximum
    // (one per worker), 1024 queued facts, 150000 facts per plane, <=512 MiB log.
    let (tx, rx) = mpsc::sync_channel::<Got>(1024);
    let mut threads = Vec::new();
    let mut log = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("decoded.jsonl"))
        .map_err(|e| e.to_string())?;
    let work = (|| {
        let start = Instant::now();
        for fact in &mut facts {
            fact.watchdog = noplayout_oracle::watchdog::Watchdog::new(
                start,
                fact.opts.layout == Layout::FillKey,
                fact.opts.lead_in_timeout,
                fact.opts.frame_timeout,
            );
        }
        for (group, key, layout, source) in discovered {
            let receiver = runtime
                .receiver(source)
                .map_err(|_| "co-load receiver creation failed")?;
            let stop = Arc::new(AtomicBool::new(false));
            let worker_stop = stop.clone();
            let (tx, failed) = (tx.clone(), failed.clone());
            let diagnostics = root.to_path_buf();
            let worker = thread::spawn(move || {
                receive_frames(
                    || {
                        receiver
                            .capture_video(Duration::from_millis(100))
                            .map_err(|e| e.to_string())
                    },
                    group,
                    key,
                    layout,
                    &stop,
                    &failed,
                    &tx,
                );
                let counters = match receiver.inner().connection_stats() {
                    Ok(stats) => {
                        json!({"videoFramesReceived":stats.video_frames_received(),"videoFramesDropped":stats.video_frames_dropped(),"diagnosticOnly":true})
                    }
                    Err(_) => {
                        json!({"status":"UNAVAILABLE","videoFramesDropped":null,"diagnosticOnly":true})
                    }
                };
                let name = format!("sdk-{group}-{}.json", if key { "key" } else { "fill" });
                if receipt_io::json(&diagnostics, &name, &counters).is_err() {
                    failed.store(true, Ordering::Relaxed);
                }
            });
            threads.push(OwnedReceiver {
                group,
                key,
                stop: worker_stop,
                thread: worker,
            });
        }
        let mut ready = false;
        let mut published = None;
        let mut last_publish = Instant::now();
        while !root.join("stop").exists() {
            if failed.load(Ordering::Relaxed) {
                return Err(
                    "co-load receiver/session/queue failure; cumulative evidence retained".into(),
                );
            }
            if start.elapsed() > Duration::from_secs(MAX_SECONDS) {
                return Err("co-load session resource lifetime cap".into());
            }
            if let Ok(got) = rx.recv_timeout(Duration::from_millis(10)) {
                retain(got, &mut facts, &mut log)?;
            }
            // Drain already captured frames before taking a common-plane snapshot.
            for _ in 0..1024 {
                let Ok(got) = rx.try_recv() else {
                    break;
                };
                retain(got, &mut facts, &mut log)?;
            }
            if let Some(stall) = facts
                .iter()
                .find_map(|fact| fact.watchdog.check(Instant::now()))
            {
                return Err(format!(
                    "co-load original receiver watchdog incomplete: {stall:?}"
                ));
            }
            let request: Value = serde_json::from_slice(
                &fs::read(root.join("request.json")).map_err(|_| "co-load request unreadable")?,
            )
            .map_err(|_| "co-load request malformed")?;
            let seq = request["seq"]
                .as_u64()
                .ok_or("co-load request sequence missing")?;
            let phase = text(&request, "phase")?;
            if !["baseline", "edit", "after"].contains(&phase) {
                return Err("co-load request phase invalid".into());
            }
            if published.is_some_and(|old| seq < old) {
                return Err("co-load request sequence reset".into());
            }
            if published == Some(seq) || last_publish.elapsed() < Duration::from_millis(200) {
                continue;
            }
            let (value, pass) = match envelope(plan, &facts, &runtime.version(), phase, seq, false)
            {
                Ok(v) => v,
                Err(_) if !ready => continue,
                Err(e) => return Err(e),
            };
            receipt_io::json(root, "snapshot.json", &value)?;
            if !pass {
                return Err(
                    "co-load original oracle failed; session cannot restart at zero".into(),
                );
            }
            if !ready {
                receipt_io::json(
                    root,
                    "ready.json",
                    &json!({"status":"PASS","scope":"receiver startup, not co-load qualification"}),
                )?;
                ready = true;
            }
            published = Some(seq);
            last_publish = Instant::now();
        }
        Ok(())
    })();
    drop(tx);
    let shutdown = shutdown_receivers(threads, &rx, &mut facts, &mut log, &failed, work.is_ok());
    let cleanup = (|| {
        if work.is_ok() {
            let request: Value = serde_json::from_slice(
                &fs::read(root.join("request.json")).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            let (value, pass) = envelope(
                plan,
                &facts,
                &runtime.version(),
                text(&request, "phase")?,
                request["seq"]
                    .as_u64()
                    .ok_or("co-load final sequence missing")?,
                true,
            )?;
            receipt_io::json(root, "final.json", &value)?;
            if !pass {
                return Err("co-load final cumulative original oracle refused".into());
            }
        }
        Ok(())
    })();
    drop(rx);
    work.and(shutdown).and(cleanup)
}
#[test]
#[ignore = "explicit isolated kit receiver entry; never a software qualification"]
fn m5_coload_transport_entry() {
    let path = std::env::var_os("NOPLAYOUT_M5_COLOAD_PLAN").expect("owned co-load plan");
    let plan: Value = serde_json::from_slice(&fs::read(path).expect("co-load plan read"))
        .expect("co-load plan JSON");
    let root = PathBuf::from(text(&plan, "out").expect("co-load output"));
    let result = run(&plan, &root);
    receipt_io::json(&root,"exit.json",&json!({"status":if result.is_ok(){"CLOSED"}else{"FAIL"},"reason":result.as_ref().err(),"qualification":false})).expect("co-load exit receipt");
    assert!(result.is_ok(), "{}", result.unwrap_err());
}

#[test]
fn sources_are_owned_exact_and_options_are_original_strict_defaults() {
    let group = json!({"name":"NOPLAYOUT M5 unit","sources":["NOPLAYOUT M5 unit FILL","NOPLAYOUT M5 unit KEY"],"layout":"fill-key","fill":"shaped"});
    let opts = options(&group).unwrap();
    assert_eq!((opts.spec.warmup, opts.frames), (120, 600));
    assert!(!opts.spec.first_air);
    assert_eq!(opts.frame_timeout, Duration::from_secs(10));
    for name in ["NOPLAYOUT Main", "M5 unit", ""] {
        let mut bad = group.clone();
        bad["name"] = json!(name);
        assert!(options(&bad).is_err());
    }
    let mut bad = group;
    bad["sources"][1] = json!("NOPLAYOUT M5 other KEY");
    assert!(options(&bad).is_err());
}
