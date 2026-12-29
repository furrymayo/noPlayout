//! `noplayout-output --channel <id> [--rate 60000/1001] [--dump-paints <dir> [--frames N]
//! [--dump-crop x,y,w,h]...]`: one per channel; owns the channel clock and the NDI senders
//! (E-040). It never links CEF. `--bench-timer`, `--bench-s2` and `--bench-monitor` are the
//! kit's probes (S1/S2/S3) and exit at once.
//!
//! M1 (PLAN §7 task 5, §2.4a, §5): `Hello{epoch}` on the machine-wide monotonic clock, then a
//! pacer thread that at each `T_k` takes the newest paint of the active ring (`Activate`),
//! converts it once, stamps `tc(k)` and hands it to one sender thread per plane (`DumpSink`
//! with `--dump-paints`, else a counting sink); a 10 Hz monitor raises
//! `SenderStall`/`SenderStuck`, the pacer raises `PaintStall` (K2g). Dump options may also come
//! from `NOPLAYOUT_DUMP_PAINTS`, `NOPLAYOUT_DUMP_FRAMES`, `NOPLAYOUT_DUMP_CROP` (`;`-separated
//! rectangles) and `NOPLAYOUT_DUMP_AFTER` (dump once that file exists), so the engine's
//! children inherit them. If the control socket closes without a `Shutdown`, exit after 3 s
//! (orphan rule, PLAN §4.2).
//!
//! M2 (§7 M2 tasks 1, 3, 5; M2-D2…D6): NDI runtime detection at start (`Event::NdiRuntime`),
//! `Down::ConfigureOutput` adds `NdiSink` lanes beside the dump lanes (and replaces them on a
//! change), `Down::NdiCheckAgain` re-runs detection in this process, and the program monitor
//! tap sends JPEGs on the socket named by `NOPLAYOUT_MONITOR_NAME` under credits.
// TODO(M6): divergence thread and `ReplicaDiverged` (§2.4a, §2.13.4; §7 M6 task 1). (STATUS.md)

mod bench;
mod fault;
mod late;
mod ndi_sink;
mod pacer;
mod select;
mod sink;
mod tap;

use interprocess::local_socket::{Stream, prelude::*};
use noplayout_frames::clock::{self, Rate};
use noplayout_proto::{self as proto, Down, Epoch, Event, Hello, OutputHello, Pong, Up};
use sink::{DumpSink, FrameSink, NullSink, Plane};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long an orphaned output process lingers before exiting (PLAN §4.2).
const ORPHAN_GRACE: Duration = Duration::from_secs(3);
/// A control write this slow, or a Ping gap twice this, is logged (CI diagnosis of K6).
const SLOW_IO_LOG: Duration = Duration::from_millis(200);

#[derive(Debug, PartialEq, Eq)]
struct Options {
    channel: String,
    rate: Rate,
    dump: Option<PathBuf>,
    frames: Option<u64>,
    start_after: Option<PathBuf>,
    crop: sink::Crop,
    /// K6/K5 respawn (§5.1): keep the slot phase of the previous process's epoch, so mode A
    /// renderers' begin-frame deadlines stay aligned; `k` and the timecode epoch start anew.
    phase_ns: Option<u64>,
    /// K6/K5 respawn: the respawn count; a dump goes to `<dump>/g<N>` so it never overwrites
    /// the previous process's dump.
    generation: u32,
}

fn parse_rate(s: &str) -> Result<Rate, String> {
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    let num = n.parse::<u32>().map_err(|_| format!("bad rate {s}"))?;
    let den = d.parse::<u32>().map_err(|_| format!("bad rate {s}"))?;
    if num == 0 || den == 0 {
        return Err(format!("bad rate {s}"));
    }
    Ok(Rate { num, den })
}

fn parse_options(args: &[String], env: impl Fn(&str) -> Option<String>) -> Result<Options, String> {
    let mut o = Options {
        channel: String::new(),
        rate: Rate::P5994,
        dump: env("NOPLAYOUT_DUMP_PAINTS").map(PathBuf::from),
        frames: None,
        start_after: env("NOPLAYOUT_DUMP_AFTER").map(PathBuf::from),
        crop: Vec::new(),
        phase_ns: None,
        generation: 0,
    };
    // ADR 0111: the same parser as the engine's `format_from_env`, so the two processes never
    // disagree about `NOPLAYOUT_RATE` (junk warned and ignored) or `NOPLAYOUT_SIZE` (an
    // unsupported size is refused here too; the engine has already refused to start on it).
    // Geometry itself reaches this process with each paint (the ring's `PaintMeta`), so only
    // the rate is taken from the format.
    let (format, warnings) = proto::Format::with_overrides(
        env(proto::Format::ENV_RATE).as_deref(),
        env(proto::Format::ENV_SIZE).as_deref(),
    )
    .map_err(|e| e.to_string())?;
    for w in warnings {
        eprintln!("noplayout-output: {w}");
    }
    o.rate = Rate {
        num: format.rate_num,
        den: format.rate_den,
    };
    if let Some(n) = env("NOPLAYOUT_DUMP_FRAMES") {
        o.frames = Some(
            n.parse()
                .map_err(|_| format!("bad NOPLAYOUT_DUMP_FRAMES {n}"))?,
        );
    }
    if let Some(c) = env("NOPLAYOUT_DUMP_CROP") {
        for r in c.split(';').filter(|r| !r.is_empty()) {
            o.crop.push(sink::parse_crop(r)?);
        }
    }
    let mut channel = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--channel" => channel = Some(value()?),
            "--rate" => o.rate = parse_rate(&value()?)?,
            "--dump-paints" => o.dump = Some(PathBuf::from(value()?)),
            "--frames" => {
                let v = value()?;
                o.frames = Some(v.parse().map_err(|_| format!("bad --frames {v}"))?);
            }
            "--dump-crop" => o.crop.push(sink::parse_crop(&value()?)?),
            "--phase-ns" => {
                let v = value()?;
                o.phase_ns = Some(v.parse().map_err(|_| format!("bad --phase-ns {v}"))?);
            }
            "--generation" => {
                let v = value()?;
                o.generation = v.parse().map_err(|_| format!("bad --generation {v}"))?;
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    o.channel = channel.ok_or(
        "usage: noplayout-output --channel <id> [--rate n/d] \
         [--dump-paints <dir> [--frames N] [--dump-crop x,y,w,h]...]",
    )?;
    Ok(o)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("noplayout-output: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The channel clock epoch (PLAN §5.1): machine-wide monotonic ns, so renderers compute the
/// same `T_k`, and UTC in NDI's 100 ns units. With `phase_ns` (a respawn), the new epoch is the
/// first slot boundary of the old timeline at or after now.
fn epoch(rate: Rate, phase_ns: Option<u64>) -> Epoch {
    let now = clock::mono_ns();
    let mono_ns = phase_ns.map_or(now, |p| aligned(p, now, rate));
    let utc_100ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_nanos() / 100).unwrap_or(i64::MAX))
        .unwrap_or(0);
    Epoch { mono_ns, utc_100ns }
}

/// `phase + T(k)` for the smallest slot `k` with `phase + T(k) ≥ now` (`T(k) = ⌊k·den·10⁹/num⌋`).
fn aligned(phase: u64, now: u64, rate: Rate) -> u64 {
    if now <= phase {
        return phase;
    }
    let (num, den) = (u128::from(rate.num), u128::from(rate.den) * 1_000_000_000);
    let elapsed = u128::from(now - phase);
    let mut k = elapsed * num / den;
    if k * den / num < elapsed {
        k += 1;
    }
    phase + u64::try_from(k * den / num).unwrap_or(u64::MAX - phase)
}

fn run() -> Result<ExitCode, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--bench-timer") {
        println!("{}", bench::timer());
        return Ok(ExitCode::SUCCESS);
    }
    if args.first().is_some_and(|a| a == "--bench-s2") {
        println!("{}", bench::run(120)?);
        return Ok(ExitCode::SUCCESS);
    }
    if args.first().is_some_and(|a| a == "--bench-monitor") {
        println!("{}", bench::monitor(120)?);
        return Ok(ExitCode::SUCCESS);
    }
    let opts = parse_options(&args, |k| std::env::var(k).ok())?;
    // ADR 0073: on Windows the output's control thread keeps answering Pings while the
    // renderers saturate the CPU (the pacer thread is already time-critical).
    if !clock::elevate_current_process() {
        eprintln!("noplayout-output: could not raise the process priority class");
    }
    let fault = fault::from_env()?;
    let channel = opts.channel.clone();
    let name = std::env::var(proto::ENV_IPC_NAME).map_err(|_| {
        format!(
            "{} is not set: the output process is started by noplayout-engine",
            proto::ENV_IPC_NAME
        )
    })?;
    let token = std::env::var(proto::ENV_IPC_TOKEN)
        .map_err(|_| format!("{} is not set", proto::ENV_IPC_TOKEN))?;
    let monitor_name = std::env::var(proto::ENV_MONITOR_NAME).ok();
    let socket = proto::socket_name(&name).map_err(|e| format!("bad socket name {name}: {e}"))?;
    let stream = Arc::new(
        Stream::connect(socket).map_err(|e| format!("cannot reach the engine at {name}: {e}"))?,
    );

    let ep = epoch(opts.rate, opts.phase_ns);
    // One writer thread owns the socket's send side, so frames never interleave.
    let (up_tx, up_rx) = mpsc::channel::<Up>();
    let writer = stream.clone();
    std::thread::Builder::new()
        .name("control-tx".into())
        .spawn(move || {
            let mut tx = &*writer;
            for up in up_rx {
                let t = std::time::Instant::now();
                if let Err(e) = proto::write_frame(&mut tx, &up) {
                    noplayout_proto::stderr_line!("noplayout-output: send failed: {e}");
                    return;
                }
                if t.elapsed() >= SLOW_IO_LOG {
                    noplayout_proto::stderr_line!(
                        "noplayout-output: a write to the engine took {} ms",
                        t.elapsed().as_millis()
                    );
                }
            }
        })
        .map_err(|e| format!("cannot start the control writer: {e}"))?;
    up_tx
        .send(Up::Hello(Hello::Output(OutputHello {
            proto: proto::PROTO_VERSION,
            version: env!("CARGO_PKG_VERSION").into(),
            pid: std::process::id(),
            token: token.clone(),
            epoch: ep,
        })))
        .map_err(|_| "control writer stopped".to_owned())?;
    noplayout_proto::stderr_line!("noplayout-output: channel {channel} connected");

    let mut sinks: Vec<(Plane, Box<dyn FrameSink>)> = Vec::new();
    let dump = opts.dump.as_ref().map(|d| match opts.generation {
        0 => d.clone(),
        g => d.join(format!("g{g}")),
    });
    for plane in [Plane::Fill, Plane::Key] {
        let s: Box<dyn FrameSink> = match &dump {
            Some(dir) => Box::new(
                DumpSink::create(dir, plane, opts.crop.clone())
                    .map_err(|e| format!("cannot create dump in {}: {e}", dir.display()))?,
            ),
            None => Box::new(NullSink),
        };
        sinks.push((plane, s));
    }
    if let Some(dir) = &dump {
        // The slot clock, so a harness can time a dumped slot `k` on the shared monotonic
        // clock: `T_k = monoNs + ⌊k·den·10⁹/num⌋` (S7a's t1, PLAN §2.13.1).
        let epoch = format!(
            "{{\"monoNs\":{},\"utc100ns\":{},\"rateNum\":{},\"rateDen\":{}}}\n",
            ep.mono_ns, ep.utc_100ns, opts.rate.num, opts.rate.den
        );
        std::fs::write(dir.join("epoch.json"), epoch)
            .map_err(|e| format!("cannot write {}/epoch.json: {e}", dir.display()))?;
    }
    let (ev_tx, ev_rx) = mpsc::channel::<Event>();
    let fwd = up_tx.clone();
    std::thread::Builder::new()
        .name("events".into())
        .spawn(move || {
            for ev in ev_rx {
                if fwd.send(Up::Event(ev)).is_err() {
                    return;
                }
            }
        })
        .map_err(|e| format!("cannot start the event forwarder: {e}"))?;
    let pacer = pacer::start(
        pacer::Config {
            rate: opts.rate,
            epoch_mono_ns: ep.mono_ns,
            u0_100ns: ep.utc_100ns,
            frames: opts.frames,
            start_after: opts.start_after.clone(),
            fault: fault.filter(|f| !matches!(f.kind, fault::Kind::ConfigureSleep(_))),
            clock: Arc::new(pacer::RealClock),
        },
        sinks,
        ev_tx.clone(),
    )
    .map_err(|e| format!("cannot start the pacer: {e}"))?;

    // The program monitor tap (M2-D6): only with a monitor socket to send to.
    match &monitor_name {
        Some(mn) => {
            if let Err(e) = tap::start_client(pacer.tap.clone(), mn, token, pacer.stats.clone()) {
                noplayout_proto::stderr_line!(
                    "noplayout-output: monitor socket {mn}: {e}; no monitor frames"
                );
            }
        }
        None => noplayout_proto::stderr_line!(
            "noplayout-output: {} not set; no monitor frames",
            proto::ENV_MONITOR_NAME
        ),
    }

    // NDI (M2-D3, M2-D4): detect the runtime now and report it; senders come with
    // `ConfigureOutput`. Written straight to the up channel, not through the event forwarder
    // thread, so the report is on the wire before the first Pong (the engine and the control
    // test read it at start; through the forwarder it could land after Pongs on a loaded host).
    // ADR 0112 §4: `NOPLAYOUT_NDI_LIBRARY` pins detection to one explicit path (a test facility
    // for the missing-runtime path; never set by the product).
    let grafton = noplayout_ndi::Grafton::from_env();
    if grafton.is_explicit() {
        noplayout_proto::stderr_line!(
            "noplayout-output: NDI detection pinned by {} (test facility, ADR 0112)",
            noplayout_ndi::Grafton::ENV_LIBRARY
        );
    }
    let mut ndi = ndi_sink::NdiState::new(
        Arc::new(grafton),
        opts.rate,
        pacer.lanes.clone(),
        pacer.fixed.clone(),
        pacer.stats.clone(),
        fault,
        pacer.block_k.clone(),
    );
    let _ = up_tx.send(Up::Event(ndi.detect()));

    let mut rx = &*stream;
    let mut last_ping = std::time::Instant::now();
    let code = loop {
        match proto::read_frame::<_, Down>(&mut rx) {
            Ok(Down::Ping { seq }) => {
                // The engine pings every 100 ms: a long gap is the engine, the socket or this
                // host stalling, not the pacer (CI diagnosis of K6).
                if last_ping.elapsed() >= SLOW_IO_LOG * 2 {
                    noplayout_proto::stderr_line!(
                        "noplayout-output: no Ping for {} ms (seq {seq})",
                        last_ping.elapsed().as_millis()
                    );
                }
                last_ping = std::time::Instant::now();
                let pong = Up::Pong(Pong {
                    seq,
                    last_paint_seq: pacer.stats.last_paint_seq.load(Ordering::Relaxed),
                    ui_latency_us: 0,
                });
                let _ = up_tx.send(pong);
            }
            Ok(Down::Activate { ring, inc, mode }) => {
                *pacer
                    .control
                    .activate
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = Some((ring, inc, mode));
            }
            Ok(
                Down::HangPage { .. }
                | Down::HangUi { .. }
                | Down::Configure(_)
                | Down::Role { .. }
                | Down::OpenPreview
                | Down::ClosePreview,
            ) => {
                noplayout_proto::stderr_line!("noplayout-output: renderer-only message ignored");
            }
            Ok(Down::ConfigureOutput(cfg)) => {
                fault::before_configure(fault);
                for ev in configure_output(&mut ndi, &pacer.tap, cfg) {
                    let _ = ev_tx.send(ev);
                }
            }
            Ok(Down::NdiCheckAgain) => {
                for ev in ndi.check_again() {
                    let _ = ev_tx.send(ev);
                }
            }
            Ok(Down::Shutdown) => {
                noplayout_proto::stderr_line!("noplayout-output: channel {channel} shutting down");
                break ExitCode::SUCCESS;
            }
            Err(e) => {
                noplayout_proto::stderr_line!(
                    "noplayout-output: control socket closed ({e}); exiting in {} s",
                    ORPHAN_GRACE.as_secs()
                );
                std::thread::sleep(ORPHAN_GRACE);
                break ExitCode::from(4);
            }
        }
    };
    pacer.control.stop.store(true, Ordering::Relaxed);
    ndi.stop();
    pacer.lanes.stop_all();
    pacer.tap.stop();
    // Let the sender threads close their sinks.
    std::thread::sleep(Duration::from_millis(100));
    Ok(code)
}

/// Apply and acknowledge only on the configure path; the per-frame path is unchanged.
fn configure_output(
    ndi: &mut ndi_sink::NdiState,
    tap: &tap::TapSlot,
    cfg: proto::OutputConfig,
) -> Vec<Event> {
    let mut events = ndi.configure(cfg.ndi.clone());
    let why = ndi.configuration_error();
    if why.is_none() {
        tap.configure(cfg.monitor);
    }
    events.push(Event::OutputConfigured {
        config: cfg,
        ok: why.is_none(),
        why,
    });
    events
}

#[cfg(test)]
mod ndi_oracle_tests;
#[cfg(test)]
mod ndi_tests;
#[cfg(test)]
mod oracle_tests;
#[cfg(test)]
mod select_tests;
#[cfg(test)]
mod tests;
