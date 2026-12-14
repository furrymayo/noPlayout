//! The editor renderer role (ADR 0145 §1, ADR 0156): a separate process the engine's editor
//! preview supervisor launches with `--role editor`. Nothing here touches the program renderer:
//! no ring, no begin-frame thread, no standby slot, no paint probe, no `Activate`/`Role`
//! promotion; it cannot reach channel timing state because none exists in this module.
//!
//! This slice is the process lifecycle: connect to the engine's control socket, say `Hello`,
//! answer `Ping`, exit 0 on `Shutdown`, and end as soon as the engine is gone (a tree never
//! outlives its supervisor). The editor browser (page load, 10/30 fps cap, frame relay,
//! lossless capture) is the next slice; until it exists the engine fails the lease plainly
//! after the real tree is up, so the UI never waits on "starting…" for a page that cannot come.
use noplayout_proto::{self as proto, Down, Event, Hello, Pong, RendererHello, Up};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

/// What the control reader hands the main loop.
enum Wake {
    Down(Down),
    /// The engine's socket closed or framed garbage: `reason` for the log line.
    Closed(String),
}

/// How long the main loop waits between looks at its mailbox when nothing is happening.
const IDLE_TICK: Duration = Duration::from_millis(250);

/// Run the editor role to completion. The versions are the renderer build's CEF/Chromium
/// (`split_cef_version(cef_host::CEF_VERSION_FULL)`); reported in `Hello`, not used here.
pub fn run(cef_version: String, chromium_version: String) -> Result<ExitCode, String> {
    let name = std::env::var(proto::ENV_IPC_NAME).map_err(|_| {
        format!(
            "{} is not set: the editor renderer is started by noplayout-engine",
            proto::ENV_IPC_NAME
        )
    })?;
    let token = std::env::var(proto::ENV_IPC_TOKEN)
        .map_err(|_| format!("{} is not set", proto::ENV_IPC_TOKEN))?;
    run_against(&name, token, cef_version, chromium_version)
}

/// The role against a named engine socket (tests give a fake engine).
pub fn run_against(
    name: &str,
    token: String,
    cef_version: String,
    chromium_version: String,
) -> Result<ExitCode, String> {
    use interprocess::local_socket::{Stream, prelude::*};
    let socket = proto::socket_name(name).map_err(|e| format!("bad socket name {name}: {e}"))?;
    let stream = Arc::new(
        Stream::connect(socket).map_err(|e| format!("cannot reach the engine at {name}: {e}"))?,
    );
    {
        let mut tx = &*stream;
        let hello = Up::Hello(Hello::Renderer(RendererHello {
            proto: proto::PROTO_VERSION,
            renderer_version: env!("CARGO_PKG_VERSION").into(),
            cef_version,
            chromium_version,
            pid: std::process::id(),
            token,
        }));
        proto::write_frame(&mut tx, &hello).map_err(|e| format!("hello failed: {e}"))?;
    }
    eprintln!("noplayout-renderer: editor role up (ADR 0145), no program renderer in this process");

    let (wake_tx, wake) = mpsc::channel::<Wake>();
    let reader = stream.clone();
    let mut tx = &*stream;
    // Both this loop and the reader write frames; one lock keeps them whole.
    let write_lock = Arc::new(std::sync::Mutex::new(()));
    let rx_lock = write_lock.clone();
    std::thread::Builder::new()
        .name("editor-control-rx".into())
        .spawn(move || {
            let mut rx = &*reader;
            let mut tx = &*reader;
            loop {
                match proto::read_frame::<_, Down>(&mut rx) {
                    Ok(Down::Ping { seq }) => {
                        let pong = Up::Pong(Pong {
                            seq,
                            // No page yet: nothing painted, no UI thread to measure.
                            last_paint_seq: 0,
                            ui_latency_us: 0,
                        });
                        let _g = rx_lock.lock().unwrap_or_else(|p| p.into_inner());
                        if let Err(e) = proto::write_frame(&mut tx, &pong) {
                            eprintln!("noplayout-renderer: editor send failed: {e}");
                        }
                    }
                    Ok(msg) => {
                        if wake_tx.send(Wake::Down(msg)).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = wake_tx.send(Wake::Closed(e.to_string()));
                        return;
                    }
                }
            }
        })
        .map_err(|e| format!("cannot start the editor control reader: {e}"))?;

    loop {
        match wake.recv_timeout(IDLE_TICK) {
            Ok(Wake::Down(Down::Shutdown)) => {
                eprintln!("noplayout-renderer: editor role shutting down");
                return Ok(ExitCode::SUCCESS);
            }
            Ok(Wake::Down(down)) if editor_answer(&down).is_some() => {
                // Editor-role messages (ADR 0156 §10). This build has no editor browser yet:
                // the ones the engine waits on are answered with a truthful failure, so a
                // lease never hangs on a silent `OpenEditor`.
                eprintln!(
                    "noplayout-renderer: editor role has no browser in this build; {} answered",
                    message_name(&down)
                );
                if let Some(Some(ev)) = editor_answer(&down) {
                    let _g = write_lock.lock().unwrap_or_else(|p| p.into_inner());
                    if let Err(e) = proto::write_frame(&mut tx, &Up::Event(ev)) {
                        eprintln!("noplayout-renderer: editor send failed: {e}");
                    }
                }
            }
            Ok(Wake::Down(other)) => {
                // Program-renderer messages (Configure, Role, OpenPreview, hang injection) have
                // no meaning here and are never acted on: this process has no program page.
                eprintln!(
                    "noplayout-renderer: editor role ignores {}",
                    message_name(&other)
                );
            }
            Ok(Wake::Closed(reason)) => {
                // The engine is gone (or its socket is): the tree ends itself, now.
                eprintln!(
                    "noplayout-renderer: engine connection lost ({reason}); editor role exits"
                );
                return Ok(ExitCode::FAILURE);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(ExitCode::FAILURE),
        }
    }
}

/// A short name for the log line; never the payload.
fn message_name(down: &Down) -> &'static str {
    match down {
        Down::Ping { .. } => "Ping",
        Down::Shutdown => "Shutdown",
        Down::HangPage { .. } => "HangPage",
        Down::HangUi { .. } => "HangUi",
        Down::Configure(_) => "Configure",
        Down::Role { .. } => "Role",
        Down::Activate { .. } => "Activate",
        Down::ConfigureOutput(_) => "ConfigureOutput",
        Down::NdiCheckAgain => "NdiCheckAgain",
        Down::OpenPreview => "OpenPreview",
        Down::ClosePreview => "ClosePreview",
        Down::OpenEditor(_) => "OpenEditor",
        Down::CloseEditor => "CloseEditor",
        Down::EditorCap { .. } => "EditorCap",
        Down::CaptureEditor { .. } => "CaptureEditor",
    }
}

/// What this build answers to an editor-role message (ADR 0156 §10): no editor browser exists
/// yet, so `OpenEditor` fails plainly, a capture fails with its request id, `CloseEditor` is
/// acknowledged (nothing was open) and a cap is only logged. `None`: not an editor message.
fn editor_answer(down: &Down) -> Option<Option<Event>> {
    const WHY: &str = "this renderer build has no editor browser yet";
    match down {
        Down::OpenEditor(_) => Some(Some(Event::EditorFailed { why: WHY.into() })),
        Down::CaptureEditor { request } => Some(Some(Event::EditorCaptureFailed {
            request: *request,
            why: WHY.into(),
        })),
        Down::CloseEditor => Some(Some(Event::EditorClosed)),
        Down::EditorCap { .. } => Some(None),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use interprocess::local_socket::{GenericNamespaced, ListenerOptions, prelude::*};

    fn fake_engine() -> (String, interprocess::local_socket::Listener) {
        let name = format!(
            "np-editor-role-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let listener = ListenerOptions::new()
            .name(name.clone().to_ns_name::<GenericNamespaced>().unwrap())
            .create_sync()
            .unwrap();
        (name, listener)
    }

    fn start(name: &str, token: &str) -> std::thread::JoinHandle<Result<ExitCode, String>> {
        let (name, token) = (name.to_owned(), token.to_owned());
        std::thread::spawn(move || {
            run_against(&name, token, "156.0.31".into(), "156.0.8078.100".into())
        })
    }

    fn accept(
        listener: &interprocess::local_socket::Listener,
        token: &str,
    ) -> interprocess::local_socket::Stream {
        let conn = listener.accept().unwrap();
        let hello: Up = proto::read_frame(&mut &conn).unwrap();
        let Up::Hello(hello) = hello else {
            panic!("first frame must be Hello, got {hello:?}");
        };
        hello.check(token).unwrap();
        let Hello::Renderer(r) = &hello else {
            panic!("an editor renderer says Hello::Renderer");
        };
        assert_eq!(r.proto, proto::PROTO_VERSION);
        assert_eq!(r.cef_version, "156.0.31");
        assert_eq!(r.chromium_version, "156.0.8078.100");
        assert_eq!(r.pid, std::process::id());
        conn
    }

    /// ADR 0145 §1/§12: the role says Hello with the launch token, answers pings and exits 0
    /// on Shutdown; nothing of the program renderer is set up on the way.
    #[test]
    fn says_hello_answers_pings_and_exits_on_shutdown() {
        let (name, listener) = fake_engine();
        let role = start(&name, "tok-1");
        let conn = accept(&listener, "tok-1");
        for seq in 1..=3u64 {
            proto::write_frame(&mut &conn, &Down::Ping { seq }).unwrap();
            let up: Up = proto::read_frame(&mut &conn).unwrap();
            assert!(
                matches!(up, Up::Pong(Pong { seq: s, .. }) if s == seq),
                "{up:?}"
            );
        }
        // A program-renderer message is ignored, not acted on, and the role stays up.
        proto::write_frame(&mut &conn, &Down::Role { active: true }).unwrap();
        proto::write_frame(&mut &conn, &Down::Ping { seq: 9 }).unwrap();
        let up: Up = proto::read_frame(&mut &conn).unwrap();
        assert!(matches!(up, Up::Pong(Pong { seq: 9, .. })), "{up:?}");
        // Editor-role messages (ADR 0156 §10) are answered truthfully: no browser in this build.
        let cfg = proto::EditorConfig {
            url: "http://127.0.0.1:1/host/editor.html?session=l".into(),
            width: 1920,
            height: 1080,
            page_inc: 1,
            page_token: "t".into(),
            cap_fps: 10,
            monitor: proto::MonitorConfig::default(),
        };
        proto::write_frame(&mut &conn, &Down::OpenEditor(cfg)).unwrap();
        let up: Up = proto::read_frame(&mut &conn).unwrap();
        assert!(
            matches!(&up, Up::Event(Event::EditorFailed { why }) if why.contains("no editor browser")),
            "{up:?}"
        );
        proto::write_frame(&mut &conn, &Down::EditorCap { fps: 30 }).unwrap();
        proto::write_frame(&mut &conn, &Down::CaptureEditor { request: 4 }).unwrap();
        let up: Up = proto::read_frame(&mut &conn).unwrap();
        assert!(
            matches!(up, Up::Event(Event::EditorCaptureFailed { request: 4, .. })),
            "{up:?}"
        );
        proto::write_frame(&mut &conn, &Down::CloseEditor).unwrap();
        let up: Up = proto::read_frame(&mut &conn).unwrap();
        assert!(matches!(up, Up::Event(Event::EditorClosed)), "{up:?}");
        proto::write_frame(&mut &conn, &Down::Shutdown).unwrap();
        let code = role.join().unwrap().unwrap();
        assert_eq!(code, ExitCode::SUCCESS);
    }

    /// The engine going away ends the tree: no orphaned editor process.
    #[test]
    fn exits_when_the_engine_connection_closes() {
        let (name, listener) = fake_engine();
        let role = start(&name, "tok-2");
        let conn = accept(&listener, "tok-2");
        drop(conn);
        drop(listener);
        let code = role.join().unwrap().unwrap();
        assert_eq!(code, ExitCode::FAILURE);
    }

    #[test]
    fn no_engine_socket_is_a_plain_error_before_anything_starts() {
        let err = run_against(
            "np-editor-role-nobody-listens",
            "t".into(),
            "1".into(),
            "2".into(),
        )
        .unwrap_err();
        assert!(err.contains("cannot reach the engine"), "{err}");
    }
}
