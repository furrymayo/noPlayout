//! `noplayout-engine`: the headless engine (E-001).
//!
//! ```text
//! noplayout-engine [--port N]   run from settings (--port selects the harness listener only)
//! noplayout-engine --self-test  launch an output process and a renderer, check them, exit
//! ```

use noplayout_core::channels::{self, ChannelManager, ManagerChannelOps};
use noplayout_core::children::{self, Kind};
use noplayout_core::health::HealthState;
use noplayout_core::http::{self, ApiState};
use noplayout_core::instance::InstanceLock;
use noplayout_core::playout::{self, LibraryGraphics, Playout, PlayoutOptions};
use noplayout_core::rosstalk::RossTalkListener;
use noplayout_core::settings::{self, EngineResources, Scope, Server, SettingsMode, SettingsStore};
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
    /// `port` is `Some` only when `--port` was given: that selects harness mode (ADR 0121 §8).
    Run {
        port: Option<u16>,
    },
    SelfTest,
    Version,
    Ctl(Vec<String>),
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Mode, String> {
    let mut port = None;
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
                port = Some(v.parse().map_err(|_| format!("--port {v}: not a port"))?);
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
    // The override first; else the persistent token of the data directory (ADR 0136 §2).
    let token = std::env::var(ENV_UI_TOKEN)
        .ok()
        .filter(|t| !t.is_empty())
        .or_else(|| {
            paths::data_dir()
                .ok()
                .and_then(|d| noplayout_core::token::read(&d).ok())
        });
    let Some(token) = token else {
        eprintln!(
            "noplayout-engine ctl: set {ENV_UI_TOKEN}, or run with the data directory that holds engine.token"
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

async fn run(port: Option<u16>) -> anyhow::Result<ExitCode> {
    #[cfg(noplayout_m5_identity)]
    noplayout_core::m5_identity::runtime::startup().map_err(anyhow::Error::msg)?;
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

    // ADR 0121 §6/§8: any parser input in the environment, or an explicit `--port`, selects
    // harness mode (the kit scripts pass only `--port`).
    let harness = channels::harness_mode() || port.is_some();
    // Refuse an invalid harness format before opening listeners or launching any channel.
    let harness_specs = if harness {
        channels::specs_from_env()?
    } else {
        Vec::new()
    };
    // ADR 0121: ordinary renderer origins never follow the rebindable public listener.
    // Harness mode retains M2's original single loopback origin and CLI port.
    let listener = http::bind(if harness {
        port.unwrap_or(DEFAULT_PORT)
    } else {
        0
    })
    .await?;
    let bound = listener.local_addr()?;
    if harness {
        lock.record(bound.port())?;
    }
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        data = %data.display(),
        lock = %lock.path().display(),
        "engine starting"
    );
    // Machine-readable line for supervisors and tests (port 0 picks a free port).
    if harness {
        println!("noplayout-engine: listening on http://{bound}");
        tracing::info!("channels from environment (harness mode)");
    }

    let health = HealthState::new();
    let stop = Arc::new(Notify::new());

    let time = noplayout_core::time::TimeSource::new();
    let run_id = time.run().to_string();
    // Paint rings of a crashed engine outlive it on Unix; sweep them before creating new ones.
    let rings = noplayout_frames::shm::Registry::new(data.join("rings.txt"));
    match rings.sweep() {
        Ok(0) => {}
        Ok(n) => tracing::warn!("removed {n} paint ring(s) left by an earlier engine"),
        Err(e) => tracing::warn!("cannot sweep old paint rings: {e}"),
    }
    // The on-air journal follows the open show: the playout service points the bus at
    // `shows/<show-id>.onair.jsonl` once the show is open (ADR 0122 §4). Until then nothing
    // is journalled; channels have nothing on air before the show opens.
    let (bus_events, mut bus_rx) = tokio::sync::mpsc::unbounded_channel();
    let library = noplayout_core::library::Library::open(data.join("library"))?;
    // The single shared editor document actor (ADR 0155). An unopenable store disables the
    // editor routes; playout never depends on it.
    let editor = match noplayout_core::editor::EditorHandle::open(
        data.join("editor"),
        Arc::new(settings::fs::RealFs),
    )
    .await
    {
        Ok(handle) => Some(handle),
        Err(e) => {
            tracing::error!(error = %e, "editor store unavailable; editor routes disabled");
            None
        }
    };
    // ADR 0111 / 0138: ChannelManager applies each resolved spec's format to its bus actor;
    // an ordinary settings launch must not read the harness format from the environment.
    let bus = noplayout_core::hostbus::HostBus::start_with_library(
        &[],
        time.clone(),
        None,
        Some(bus_events),
        Some(library.clone()),
    );
    let (faults, mut fault_rx) = tokio::sync::mpsc::unbounded_channel();
    let (outputs, mut outputs_rx) = tokio::sync::mpsc::unbounded_channel();
    let monitor = noplayout_core::monitor::Hub::new();
    // ADR 0136 §2 (D-054 a): the launch token is persistent in `<data>/engine.token` (created
    // once, reused on every start, rotated only by `POST /api/v1/token/rotate`); the
    // `NOPLAYOUT_UI_TOKEN` override (harness scripts, `ctl`) is used as given and not persisted.
    let token = match std::env::var(ENV_UI_TOKEN).ok().filter(|t| !t.is_empty()) {
        Some(t) => {
            tracing::info!("launch token taken from {ENV_UI_TOKEN} (not persisted)");
            noplayout_core::token::LaunchToken::fixed(Some(t))
        }
        None => noplayout_core::token::LaunchToken::persistent(&data).inspect_err(|e| {
            // The logging guard belongs to run(); main logs only after that guard drops.
            tracing::error!(error = %e, "engine startup failed");
        })?,
    };
    if let Some(origin) = http::dev_origin() {
        // ADR 0136 §4: a development origin widens the gate and CORS; never set in the kit or
        // the app, so say so loudly.
        tracing::warn!(%origin, "development origin admitted to the control API ({})", http::ENV_DEV_ORIGIN);
    }
    // Hold previews closed until recovered settings are successfully applied; this also
    // prevents a saved explicit-off preference briefly opening previews during channel boot.
    let preview = noplayout_core::preview_policy::Policy::detect();
    preview.set(Some(false));
    let manager = ChannelManager::start_with_preview(
        channels::Context {
            bus: bus.clone(),
            health: health.clone(),
            monitor: monitor.clone(),
            data: data.clone(),
            run: run_id,
            port: bound.port(),
            rings: rings.clone(),
            mode: noplayout_core::program::drive_mode_from_env(),
            output_exe: children::default_exe(Kind::Output),
            renderer_exe: children::default_exe(Kind::Renderer),
        },
        preview,
    );
    // The gate lets the app and monitor WebSocket present the launch token from loopback in
    // place of the document's access token (ADR 0115). Health follows the listener's status
    // (ADR 0125 §8).
    let (http_server, publisher) = http::RebindableServer::with_token(token.clone());
    // Health's "Remote control" block counts the public listener's requests (GAP-H5).
    let http_server = http_server.with_remote_stats(health.remote());
    let listener_status = http_server.status();
    let settings_slot = Arc::new(std::sync::OnceLock::new());
    let playout_slot = Arc::new(std::sync::OnceLock::new());
    let preview = editor.as_ref().map(|_| {
        noplayout_core::editor::preview::PreviewHandle::start(
            noplayout_core::editor::preview::PreviewConfig::new(
                children::default_exe(Kind::Renderer),
                data.join("cef-cache").join("editor"),
            )
            .with_port(bound.port()),
            Box::new(noplayout_core::editor::preview::SysinfoMeter::default()),
            Arc::new(noplayout_core::editor::preview::OsPriority),
            health.clone(),
        )
    });
    let state = Arc::new(ApiState {
        library: Some(library.clone()),
        health: health.clone(),
        token: token.clone(),
        shutdown: stop.clone(),
        hostbus: Some(bus.clone()),
        host_dir: paths::host_dir(),
        faults: Some(faults),
        monitor: Some(monitor),
        outputs: Some(outputs),
        playout: playout_slot.clone(),
        channels: Some(manager.clone()),
        settings: settings_slot.clone(),
        listener: Some(listener_status.clone()),
        data: Some(data.clone()),
        event_sockets: Arc::default(),
        editor: editor.clone(),
        // Save = publication: fresh clean lossless capture, or the existing refusal with
        // revision/library unchanged. No thumbnail fallback or program-renderer involvement.
        saver: editor.clone().map(|handle| {
            Arc::new(noplayout_core::editor::save::Saver::new(
                handle,
                library.clone(),
                data.join("editor").join("staging"),
                noplayout_core::editor::runtime::RuntimeArtifact::embedded(),
                Arc::new(noplayout_core::editor::save::ProductionThumbnailer::new(
                    preview.clone(),
                    data.join("editor"),
                    noplayout_core::editor::runtime::RuntimeArtifact::embedded(),
                )),
                playout_slot.clone(),
            ))
        }),
        // The editor preview supervisor (ADR 0145): its own renderer tree, niced below air,
        // 1 Hz memory guard, torn down whole; never a channel's renderer.
        preview,
        // Reference images (ADR 0162 §D4, D4.3): a contained store beside the document records,
        // never the library's runtime assets, never exported. Unopenable → routes withheld.
        references: editor.as_ref().and_then(|_| {
            match noplayout_core::editor::references::ReferenceStore::open(
                &data.join("editor"),
                Arc::new(settings::fs::RealFs),
            ) {
                Ok(store) => Some(store),
                Err(e) => {
                    tracing::error!(reason = %e, "editor reference store unavailable");
                    None
                }
            }
        }),
    });
    let app = http::router_with_settings(state.clone());
    let server_stop = Arc::new(Notify::new());
    // The private loopback origin serves the user routes behind the document's access token
    // (ADR 0125 §8); the policy follows the settings document once it is loaded.
    let private_policy = Arc::new(std::sync::RwLock::new(starting_private_policy()));
    let saver = state.saver.clone();
    let preview = state.preview.clone();
    let internal_app = if harness {
        app.clone()
    } else {
        http::private_router(state, private_policy.clone(), bound.port())
    };
    let server = tokio::spawn(http::serve_router(
        listener,
        internal_app,
        server_stop.clone(),
    ));

    let startup = async {
        if harness {
            for spec in harness_specs {
                manager.add(spec).await?;
            }
        }
        let adapter = ManagerChannelOps::new(manager.clone()).await?;
        let (handle, report) = SettingsStore::open_in_mode(
            data.clone(),
            Arc::new(settings::fs::RealFs),
            EngineResources::new(
                http_server,
                adapter,
                // The RossTalk listener may bind during the settings startup apply, before
                // the playout actor exists (ADR 0127 §8): it shares the API's playout slot,
                // and commands until the slot is set are dropped with a log line.
                RossTalkListener::new(health.clone(), playout_slot.clone()),
            ),
            if harness {
                SettingsMode::Harness
            } else {
                SettingsMode::Ordinary
            },
        )
        .await?;
        let _ = settings_slot.set(handle.clone());
        if let Ok(mut p) = private_policy.write() {
            *p = handle.snapshot().document.server.clone();
        }
        publisher.set_router(app);
        Ok::<_, anyhow::Error>((handle, report))
    }
    .await;
    let (settings, report) = match startup {
        Ok(started) => started,
        Err(e) => {
            let _ = manager.shutdown().await;
            let _ = rings.sweep();
            server_stop.notify_one();
            let _ = server.await;
            return Err(e);
        }
    };
    // The playout engine (ADR 0122/0123): opens the last show, reads its journal for the
    // restore offer and swaps the bus's journal to the show's file. Channels are up by now, so
    // the offer can tell running channels from stopped ones.
    let playout = Playout::start(playout::Config {
        time: time.clone(),
        data: data.clone(),
        fs: Arc::new(settings::fs::RealFs),
        bus: bus.clone(),
        gate: Arc::new(manager.clone()),
        graphics: Arc::new(LibraryGraphics::new(library.clone())),
        health: health.clone(),
        options: PlayoutOptions::from(&settings.snapshot().document.ui),
    })
    .await;
    // `/api/v1`, `/ograf/v1`, `/ws/events` and the RossTalk listener serve from here on
    // (ADR 0125, ADR 0127).
    let _ = playout_slot.set(playout.clone());
    // Shows saved before an editor publication re-pin to it on open/TAKE (ADR 0146 §4).
    if let Some(saver) = &saver {
        saver.announce_publications().await;
    }
    if !harness {
        match report.running.listener.as_ref() {
            Some(public) => {
                lock.record(public.port)?;
                // Report the discoverable public port, never the private renderer origin.
                println!(
                    "noplayout-engine: listening on http://127.0.0.1:{}",
                    public.port
                );
            }
            None => {
                // ADR 0125 §8: the configured port is held by another program. The engine
                // runs without a public listener; the app finds it through the private
                // origin and the operator picks a free port in Settings → Remote control.
                lock.record(bound.port())?;
                let reason = match &*listener_status.borrow() {
                    http::ListenerStatus::Failed { reason, .. } => reason.clone(),
                    _ => "Couldn't start the remote control listener.".into(),
                };
                tracing::error!(%reason, "no public listener; the app reaches the engine on the private origin");
                eprintln!(
                    "noplayout-engine: {reason} Remote control is off until the port is changed in Settings."
                );
                println!(
                    "noplayout-engine: listening on http://127.0.0.1:{} (private origin; no public listener)",
                    bound.port()
                );
            }
        }
    }
    tracing::info!(loaded_from = ?report.status.loaded_from,
        rejected = report.status.rejected.len(), newer_version_held = report.status.newer_version_held,
        "settings startup complete");
    // GAP-H7: what settings startup found, and a public port another program holds.
    for rejected in &report.status.rejected {
        health.event(
            noplayout_core::health::EventTone::Error,
            format!("{} {}", health_wording::SETTINGS_REJECTED, rejected.reason),
        );
    }
    if !report.status.degraded.is_empty() {
        health.event(
            noplayout_core::health::EventTone::Error,
            health_wording::SETTINGS_DEGRADED,
        );
    }
    let mut last_listener_failure: Option<String> = None;
    let note_listener = |health: &HealthState, last: &mut Option<String>| {
        let failed = match &*listener_status.borrow() {
            http::ListenerStatus::Failed { reason, .. } => Some(reason.clone()),
            _ => None,
        };
        if failed != *last {
            match &failed {
                Some(reason) => {
                    health.event(noplayout_core::health::EventTone::Error, reason.clone())
                }
                None if last.is_some() => health.event(
                    noplayout_core::health::EventTone::Ok,
                    health_wording::LISTENER_BACK,
                ),
                None => {}
            }
            *last = failed;
        }
    };
    note_listener(&health, &mut last_listener_failure);
    let mut settings_events = settings.subscribe();

    let term = terminate_signal();
    tokio::pin!(term);
    loop {
        tokio::select! {
            event = settings_events.recv() => {
                match event {
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let snapshot = settings.snapshot();
                        // GAP-H7: a committed revision (the UI's "Settings applied" toast).
                        health.event(noplayout_core::health::EventTone::Ok, health_wording::SETTINGS_APPLIED);
                        if !snapshot.status.degraded.is_empty() {
                            health.event(noplayout_core::health::EventTone::Error, health_wording::SETTINGS_DEGRADED);
                        }
                        note_listener(&health, &mut last_listener_failure);
                        playout.set_options(PlayoutOptions::from(&snapshot.document.ui)).await;
                        if let Ok(mut p) = private_policy.write() {
                            *p = snapshot.document.server.clone();
                        }
                        // The app discovers the public port once it is really bound.
                        if !harness
                            && let http::ListenerStatus::Listening { port, .. } = &*listener_status.borrow()
                            && let Err(e) = lock.record(*port)
                        {
                            tracing::error!(error = %e, "cannot update the engine discovery port");
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {}
                }
            },
            _ = stop.notified() => { tracing::info!("stopping: API request"); break; }
            signal = &mut term => { tracing::info!("stopping: {signal}"); break; }
            Some(f) = fault_rx.recv() => {
                if let Err(e) = manager.fault(f).await { tracing::error!("{e}"); }
            },
            Some(r) = outputs_rx.recv() => match r {
                noplayout_core::outputs::Request::NdiCheckAgain { channel, reply } => {
                    let result = manager.send_output(&channel, noplayout_proto::Down::NdiCheckAgain)
                        .await.map_err(|e| e.to_string());
                    let _ = reply.send(result);
                }
            },
            Some(ev) = bus_rx.recv() => match ev {
                noplayout_core::hostbus::BusEvent::KillIncarnation { channel, inc } => {
                    tracing::warn!(inc, "a superseded incarnation tried to register; killing it");
                    if let Err(e) = manager.kill_incarnation(&channel, inc).await { tracing::error!("{e}"); }
                }
            },
        }
    }
    // Flush the show before the channels go (ADR 0122 §2); the journal writer is joined after
    // the channel actors (its last clones) stop, so the final records reach the disk.
    // The editor tree goes before the channels: it is never part of air (ADR 0145 §12).
    if let Some(preview) = &preview {
        preview.shutdown().await;
    }
    let journal_thread = playout.shutdown().await;
    drop(bus);

    settings.close().await;
    let shutdown = manager.shutdown().await;
    if let Some(thread) = journal_thread {
        let joined = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            tokio::task::spawn_blocking(move || thread.join()),
        )
        .await;
        match joined {
            Ok(Ok(Ok(()))) => {}
            Ok(_) => tracing::error!("the on-air journal writer ended with an error"),
            Err(_) => tracing::warn!("the on-air journal writer did not finish within 2 s"),
        }
    }
    let _ = rings.sweep();
    server_stop.notify_one();
    match server.await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => tracing::error!("HTTP server: {e}"),
        Err(e) => tracing::error!("HTTP server task: {e}"),
    }
    shutdown?;
    tracing::info!("engine stopped");
    Ok(ExitCode::SUCCESS)
}

/// Health Events texts the engine binary writes (GAP-H7).
mod health_wording {
    /// UI.md §4.1 "Settings applied" (the toast), as the Events line.
    pub const SETTINGS_APPLIED: &str = "Settings applied.";
    /// UI.md §4.1 row 8.
    pub const SETTINGS_DEGRADED: &str = "Settings not fully applied.";
    /// Prefix; the store's reason follows.
    pub const SETTINGS_REJECTED: &str = "Settings file set aside:"; // WORDING: Usopp to confirm
    pub const LISTENER_BACK: &str = "Remote control is listening again."; // WORDING: Usopp to confirm
}

/// The private origin's policy until the settings document arrives: loopback only and a random
/// token nobody holds, so only the launch token admits the user routes in that window (R-E
/// finding 12). The document's policy replaces it right after settings startup.
fn starting_private_policy() -> Server {
    Server {
        port: 0,
        scope: Scope::Localhost,
        access_token: Some(noplayout_core::new_token()),
    }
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

    /// R1-2: an explicit `--port` is a harness override, so it must be told apart from the
    /// default port (`scripts/dev-check-fixtures.sh`, `dev-oracle-run.sh` and
    /// `m1-timing.command` set none of the harness variables and pass only `--port`).
    #[test]
    fn parses_modes() {
        assert!(matches!(
            parse_args(args(&[])),
            Ok(Mode::Run { port: None })
        ));
        assert!(matches!(
            parse_args(args(&["--port", "9001"])),
            Ok(Mode::Run { port: Some(9001) })
        ));
        assert!(matches!(
            parse_args(args(&["--port", "0"])),
            Ok(Mode::Run { port: Some(0) })
        ));
        assert!(matches!(
            parse_args(args(&["--port", &DEFAULT_PORT.to_string()])),
            Ok(Mode::Run {
                port: Some(DEFAULT_PORT)
            })
        ));
        assert!(matches!(
            parse_args(args(&["--self-test"])),
            Ok(Mode::SelfTest)
        ));
        assert!(parse_args(args(&["--port"])).is_err());
        assert!(parse_args(args(&["--port", "x"])).is_err());
        assert!(parse_args(args(&["--bogus"])).is_err());
    }

    /// R-E finding 12: until the settings document arrives, the private origin's user routes
    /// admit the launch token only: the starting policy carries a random, unguessable token.
    #[test]
    fn starting_private_policy_has_a_random_token() {
        let a = starting_private_policy();
        let b = starting_private_policy();
        assert_eq!(a.scope, Scope::Localhost);
        let token = a.access_token.as_deref().expect("a token");
        assert!(token.len() >= 16, "{}", token.len());
        assert_ne!(a.access_token, b.access_token, "random per call");
    }
}
