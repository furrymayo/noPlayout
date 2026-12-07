//! `noplayout-engine`: the headless engine (E-001).
//!
//! ```text
//! noplayout-engine [--port N]   run the engine (default port 8686, loopback only in M0)
//! noplayout-engine --self-test  launch an output process and a renderer, check them, exit
//! ```

use noplayout_core::children::{self, Kind, Launch};
use noplayout_core::health::HealthState;
use noplayout_core::http::{self, ApiState};
use noplayout_core::instance::InstanceLock;
use noplayout_core::supervisor::{self, Supervisor};
use noplayout_core::{DEFAULT_PORT, ENV_UI_TOKEN, logging, paths, selftest};
use std::process::ExitCode;
use std::sync::Arc;
use tokio::sync::Notify;

/// Exit status when another engine holds the lock.
const EXIT_ALREADY_RUNNING: u8 = 3;

const USAGE: &str =
    "usage: noplayout-engine [--port N] | --self-test | --version | ctl <op> … (ctl --help)";

#[derive(Debug)]
enum Mode {
    Run { port: u16 },
    SelfTest,
    Version,
    Ctl(Vec<String>),
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Mode, String> {
    let mut port = DEFAULT_PORT;
    let mut self_test = false;
    let mut it = args.into_iter().peekable();
    if it.peek().is_some_and(|a| a == "ctl") {
        return Ok(Mode::Ctl(it.skip(1).collect()));
    }
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--self-test" => self_test = true,
            "--version" | "-V" => return Ok(Mode::Version),
            "--port" => {
                let v = it.next().ok_or("--port needs a value")?;
                port = v.parse().map_err(|_| format!("--port {v}: not a port"))?;
            }
            "--help" | "-h" => return Err(USAGE.into()),
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    Ok(if self_test {
        Mode::SelfTest
    } else {
        Mode::Run { port }
    })
}

fn main() -> ExitCode {
    let mode = match parse_args(std::env::args().skip(1)) {
        Ok(m) => m,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("noplayout-engine: could not start the async runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    match mode {
        Mode::Ctl(args) => ctl(&args),
        Mode::Version => {
            println!("noplayout-engine {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Mode::SelfTest => rt.block_on(self_test()),
        Mode::Run { port } => {
            // ADR 0073: on Windows the supervisor must outrank the renderers it judges.
            if !noplayout_frames::clock::elevate_current_process() {
                eprintln!("noplayout-engine: could not raise the process priority class");
            }
            match rt.block_on(run(port)) {
                Ok(code) => code,
                Err(e) => {
                    eprintln!("noplayout-engine: {e:#}");
                    tracing::error!("{e:#}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

/// `noplayout-engine ctl …`: one dev-control request to a running engine (M1 task 3).
fn ctl(args: &[String]) -> ExitCode {
    let (port, req) = match noplayout_core::ctl::parse(args) {
        Ok(r) => r,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let Some(token) = std::env::var(ENV_UI_TOKEN).ok().filter(|t| !t.is_empty()) else {
        eprintln!(
            "noplayout-engine ctl: set {ENV_UI_TOKEN} to the token the engine was started with"
        );
        return ExitCode::from(2);
    };
    let port = port.unwrap_or(DEFAULT_PORT);
    match noplayout_core::client::post_ctl(port, &token, &req, std::time::Duration::from_secs(20)) {
        Ok(body) => {
            println!("{}", body.trim());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("noplayout-engine ctl: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn self_test() -> ExitCode {
    let root = std::env::temp_dir().join(format!(
        "noplayout-selftest-{}-{}",
        std::process::id(),
        noplayout_core::new_token()
    ));
    let output = children::default_exe(Kind::Output);
    let renderer = children::default_exe(Kind::Renderer);
    println!("self-test: output   {}", output.display());
    println!("self-test: renderer {}", renderer.display());
    let report = selftest::run(output, renderer, &root).await;
    for c in &report.checks {
        println!(
            "self-test: {} {:<30} {}",
            if c.ok { "PASS" } else { "FAIL" },
            c.name,
            c.detail
        );
    }
    if let Ok(json) = serde_json::to_string(&report) {
        println!("self-test: json {json}");
    }
    let _ = std::fs::remove_dir_all(&root);
    if report.ok {
        println!("self-test: PASS");
        ExitCode::SUCCESS
    } else {
        println!("self-test: FAIL");
        ExitCode::FAILURE
    }
}

async fn run(port: u16) -> anyhow::Result<ExitCode> {
    let data = paths::data_dir()?;
    let mut lock = match InstanceLock::acquire(&data) {
        Ok(lock) => lock,
        Err(e @ noplayout_core::instance::LockError::Held { .. }) => {
            eprintln!("noplayout-engine: {e}");
            return Ok(ExitCode::from(EXIT_ALREADY_RUNNING));
        }
        Err(e) => return Err(e.into()),
    };
    let _log_guard = logging::init(&paths::log_dir(&data), "engine")?;

    let listener = http::bind(port).await?;
    let bound = listener.local_addr()?;
    lock.record(bound.port())?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        data = %data.display(),
        lock = %lock.path().display(),
        "engine starting"
    );
    // Machine-readable line for supervisors and tests (port 0 picks a free port).
    println!("noplayout-engine: listening on http://{bound}");

    let health = HealthState::new();
    let stop = Arc::new(Notify::new());
    let channel = "1";
    let time = noplayout_core::time::TimeSource::new();
    let run_id = time.run().to_string();
    // Paint rings of a crashed engine outlive it on Unix; sweep them before creating new ones.
    let rings = noplayout_frames::shm::Registry::new(data.join("rings.txt"));
    match rings.sweep() {
        Ok(0) => {}
        Ok(n) => tracing::warn!("removed {n} paint ring(s) left by an earlier engine"),
        Err(e) => tracing::warn!("cannot sweep old paint rings: {e}"),
    }
    // TODO(M4): shows/<show-id>.onair.jsonl per open show; M1 journals the dev show. Lines are
    // flushed per record and fsynced on a 200 ms debounce by the writer thread.
    let (onair, _onair_thread) =
        noplayout_core::hostbus::onair::OnAirLog::open(data.join("shows").join("dev.onair.jsonl"))?;
    let (bus_events, mut bus_rx) = tokio::sync::mpsc::unbounded_channel();
    let library = noplayout_core::library::Library::open(data.join("library"))?;
    // ADR 0111: an unsupported NOPLAYOUT_SIZE is a refusal to start (plain message on stderr).
    let format = noplayout_core::program::format_from_env()?;
    tracing::info!(
        width = format.width,
        height = format.height,
        rate = format!("{}/{}", format.rate_num, format.rate_den),
        "channel format"
    );
    // D-050: the host bus tells every graphic the channel's format (`renderCharacteristics`).
    let bus = noplayout_core::hostbus::HostBus::start_with_format(
        &[channel],
        time,
        Some(onair),
        Some(bus_events),
        Some(library.clone()),
        format,
    );
    let (faults, mut fault_rx) = tokio::sync::mpsc::unbounded_channel();
    let (outputs, mut outputs_rx) = tokio::sync::mpsc::unbounded_channel();
    // M2: NDI output and monitor tap from the environment (M2-D2); the settings store is M4.
    let output_config = noplayout_core::outputs::output_config_from_env(channel);
    health.add_channel(noplayout_core::outputs::ChannelOutputs::new(
        channel,
        format,
        output_config.clone(),
    ));
    let monitor = noplayout_core::monitor::Hub::new();
    let tap = match monitor.listen(channel) {
        Ok(tap) => Some(tap),
        Err(e) => {
            tracing::error!("cannot open the monitor socket; the program monitor stays dark: {e}");
            monitor.add_channel(channel);
            None
        }
    };
    let state = Arc::new(ApiState {
        library: Some(library),
        health: health.clone(),
        ui_token: std::env::var(ENV_UI_TOKEN).ok().filter(|t| !t.is_empty()),
        shutdown: stop.clone(),
        hostbus: Some(bus.clone()),
        host_dir: paths::host_dir(),
        faults: Some(faults),
        monitor: Some(monitor),
        outputs: Some(outputs),
    });
    let server_stop = Arc::new(Notify::new());
    let server = tokio::spawn(http::serve(listener, state, server_stop.clone()));

    // Spawn order per PLAN §4.2: the output process first, then the renderers (supervisor).
    let output_spec = Launch {
        kind: Kind::Output,
        exe: children::default_exe(Kind::Output),
        args: vec!["--channel".into(), channel.into()],
        env_remove: vec![],
        monitor: tap,
    };
    let output = children::launch(output_spec.clone(), health.output())
        .await
        .ok();
    let epoch_mono_ns = match output.as_ref().map(|o| &o.hello) {
        Some(noplayout_proto::Hello::Output(h)) => {
            // Every action's ts.slot names the output slot after it (§4.3).
            if let Some(ch) = bus.channel(channel) {
                ch.set_slot_clock(Some(noplayout_core::time::SlotClock {
                    epoch_mono_ns: h.epoch.mono_ns,
                    rate: noplayout_frames::clock::Rate {
                        num: format.rate_num,
                        den: format.rate_den,
                    },
                }))
                .await;
            }
            h.epoch.mono_ns
        }
        // TODO(M6): deliberate M1 limit. Without an output process (it failed to start) the
        // renderers pace from the engine's own clock and actions carry no ts.slot; handling a
        // failed output start is hardening (§7 M6 task 1, STATUS.md).
        _ => noplayout_frames::clock::mono_ns(),
    };
    let respawn = output.is_some().then_some(output_spec);
    let mut sup = Supervisor::new(
        supervisor::Env {
            channel: channel.into(),
            run: run_id,
            port: bound.port(),
            data: data.clone(),
            format,
            mode: noplayout_core::program::drive_mode_from_env(),
            epoch_mono_ns,
            bus: bus.clone(),
            rings: rings.clone(),
            output: respawn,
            output_config,
        },
        health.clone(),
        output,
    );
    sup.start().await;

    let term = terminate_signal();
    tokio::pin!(term);
    loop {
        tokio::select! {
            _ = stop.notified() => { tracing::info!("stopping: API request"); break; }
            signal = &mut term => { tracing::info!("stopping: {signal}"); break; }
            Some(f) = fault_rx.recv() => sup.fault(f).await,
            Some(r) = outputs_rx.recv() => match r {
                noplayout_core::outputs::Request::NdiCheckAgain { channel: ch, reply } => {
                    let result = if ch == channel {
                        sup.send_output(noplayout_proto::Down::NdiCheckAgain).await
                    } else {
                        Err(format!("no channel {ch}"))
                    };
                    let _ = reply.send(result);
                }
            },
            Some(ev) = bus_rx.recv() => match ev {
                noplayout_core::hostbus::BusEvent::KillIncarnation { inc, .. } => {
                    tracing::warn!(inc, "a superseded incarnation tried to register; killing it");
                    sup.kill_incarnation(inc).await;
                }
            },
            w = sup.wait() => sup.handle(w).await,
        }
    }
    drop(bus);

    sup.shutdown().await;
    let _ = rings.sweep();
    server_stop.notify_one();
    match server.await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => tracing::error!("HTTP server: {e}"),
        Err(e) => tracing::error!("HTTP server task: {e}"),
    }
    tracing::info!("engine stopped");
    Ok(ExitCode::SUCCESS)
}

/// Resolves on Ctrl+C, and on Unix also on SIGTERM (what launchd and systemd send). If a
/// handler can't be installed, that source never fires instead of stopping the engine at once.
async fn terminate_signal() -> &'static str {
    let interrupt = async {
        match tokio::signal::ctrl_c().await {
            Ok(()) => "interrupt",
            Err(e) => {
                tracing::error!("cannot listen for Ctrl+C: {e}");
                std::future::pending().await
            }
        }
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => tokio::select! {
                s = interrupt => s,
                _ = term.recv() => "SIGTERM",
            },
            Err(e) => {
                tracing::error!("cannot listen for SIGTERM: {e}");
                interrupt.await
            }
        }
    }
    #[cfg(not(unix))]
    interrupt.await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_modes() {
        assert!(matches!(
            parse_args(args(&[])),
            Ok(Mode::Run { port: DEFAULT_PORT })
        ));
        assert!(matches!(
            parse_args(args(&["--port", "9001"])),
            Ok(Mode::Run { port: 9001 })
        ));
        assert!(matches!(
            parse_args(args(&["--self-test"])),
            Ok(Mode::SelfTest)
        ));
        assert!(parse_args(args(&["--port"])).is_err());
        assert!(parse_args(args(&["--port", "x"])).is_err());
        assert!(parse_args(args(&["--bogus"])).is_err());
    }
}
