//! ADR 0136 §2 (D-054 a): the launch token lives in `<data>/engine.token` across engine runs.
//! A real `noplayout-engine` process is started twice on fake children (this test binary acting
//! as the renderer and the output: `Hello`, `Pong`, the configure acknowledgement; no CEF, no
//! NDI). The second run reads the same token; `POST /api/v1/token/rotate` switches it; the old
//! token is refused from then on; the token never shows in Health, the diagnostics bundle or
//! the engine's logs. The shell-wrapper fake child harness is Unix-only; token unit tests
//! remain cross-platform.
#![cfg(unix)]
use noplayout_core::{children, client, paths, settings::Settings, token};
use serde_json::Value;
use std::{
    fs,
    io::Write,
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// The fake child: run by the shell wrappers the test writes (`FAKE_ROLE` = `renderer` |
/// `output`), as `channels_tests` does in the library's own tests.
#[test]
#[ignore = "the fake child process of token_persistence; not a test"]
fn fake_child() {
    use interprocess::local_socket::{Stream, prelude::*};
    use noplayout_proto::{self as proto, Down, Event, Hello, Up};
    let role = std::env::var("FAKE_ROLE").unwrap();
    let name = std::env::var(proto::ENV_IPC_NAME).unwrap();
    let token = std::env::var(proto::ENV_IPC_TOKEN).unwrap();
    let mut stream = Stream::connect(proto::socket_name(&name).unwrap()).unwrap();
    let pid = std::process::id();
    let hello = if role == "output" {
        Hello::Output(proto::OutputHello {
            proto: proto::PROTO_VERSION,
            version: "test".into(),
            pid,
            token,
            epoch: proto::Epoch {
                mono_ns: noplayout_frames::clock::mono_ns(),
                utc_100ns: 0,
            },
        })
    } else {
        Hello::Renderer(proto::RendererHello {
            proto: proto::PROTO_VERSION,
            renderer_version: "test".into(),
            cef_version: "test".into(),
            chromium_version: "test".into(),
            pid,
            token,
        })
    };
    proto::write_frame(&mut stream, &Up::Hello(hello)).unwrap();
    while let Ok(msg) = proto::read_frame::<_, Down>(&mut stream) {
        match msg {
            Down::Ping { seq } => proto::write_frame(
                &mut stream,
                &Up::Pong(proto::Pong {
                    seq,
                    last_paint_seq: 0,
                    ui_latency_us: 0,
                }),
            )
            .unwrap(),
            Down::ConfigureOutput(config) => proto::write_frame(
                &mut stream,
                &Up::Event(Event::OutputConfigured {
                    config,
                    ok: true,
                    why: None,
                }),
            )
            .unwrap(),
            Down::Shutdown => break,
            _ => {}
        }
    }
}

fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Write the two wrapper scripts and the settings document (a free public port).
fn prepare(root: &Path) -> Settings {
    let exe = std::env::current_exe().unwrap();
    for role in ["renderer", "output"] {
        let script = format!(
            "#!/bin/sh\nexport FAKE_ROLE='{role}'\nexec '{}' --exact fake_child --ignored --nocapture\n",
            exe.display()
        );
        let p = root.join(role);
        fs::write(&p, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        }
    }
    let mut doc = Settings::default();
    doc.server.port = free_port();
    doc.server.scope = noplayout_core::settings::Scope::Localhost;
    fs::write(
        root.join("settings.json"),
        serde_json::to_vec_pretty(&doc).unwrap(),
    )
    .unwrap();
    doc
}

struct Engine {
    child: tokio::process::Child,
    port: u16,
}

async fn start(root: &Path) -> Engine {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_noplayout-engine"));
    for key in noplayout_core::channels::HARNESS_ENV_NAMES
        .iter()
        .copied()
        .chain([
            "NOPLAYOUT_SIZE",
            "NOPLAYOUT_FAULT_INJECT",
            "NOPLAYOUT_DUMP_PAINTS",
            "NOPLAYOUT_DUMP_AFTER",
            "NOPLAYOUT_STANDBY",
            noplayout_core::ENV_UI_TOKEN,
            noplayout_core::http::ENV_DEV_ORIGIN,
        ])
    {
        command.env_remove(key);
    }
    let log = fs::File::create(root.join(format!("engine-{}.stderr", noplayout_core::new_token())))
        .unwrap();
    // An ordinary launch: no `--port`, no launch token in the environment (ADR 0136 §2).
    let mut child = command
        .env(paths::ENV_DATA_DIR, root)
        .env(children::ENV_OUTPUT, root.join("output"))
        .env(children::ENV_RENDERER, root.join("renderer"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(log))
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let port = tokio::time::timeout(Duration::from_secs(60), async {
        while let Some(line) = lines.next_line().await.unwrap() {
            if let Some(rest) =
                line.strip_prefix("noplayout-engine: listening on http://127.0.0.1:")
            {
                let port: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                return port.parse::<u16>().unwrap();
            }
        }
        panic!("the engine exited before listening");
    })
    .await
    .expect("the engine listens within 60 s");
    Engine { child, port }
}

async fn request(port: u16, method: &str, path: &str, headers: &[(&str, &str)]) -> (u16, Value) {
    tokio::time::timeout(Duration::from_secs(15), async {
        let mut stream = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        let mut extra = String::new();
        for (k, v) in headers {
            extra.push_str(&format!("{k}: {v}\r\n"));
        }
        stream
            .write_all(
                format!(
                    "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n{extra}\r\n"
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (
            head.split_whitespace().nth(1).unwrap().parse().unwrap(),
            serde_json::from_str(body).unwrap_or(Value::Null),
        )
    })
    .await
    .expect("HTTP request bounded")
}

async fn stop(mut e: Engine, token: &str) -> bool {
    let port = e.port;
    let token = token.to_owned();
    let accepted = tokio::task::spawn_blocking(move || {
        client::post_shutdown(port, &token, Duration::from_secs(5)).is_ok()
    })
    .await
    .unwrap();
    if accepted {
        let _ = tokio::time::timeout(Duration::from_secs(30), e.child.wait()).await;
    } else {
        let _ = e.child.kill().await;
    }
    accepted
}

#[tokio::test(flavor = "multi_thread")]
async fn unreadable_token_startup_error_reaches_the_file_log_before_exit() {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("np-startup-log-{}", noplayout_core::new_token()));
    fs::create_dir_all(&root).unwrap();
    let path = root.join(token::TOKEN_FILE);
    fs::write(&path, b"not-a-live-token").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_noplayout-engine"));
    let output = tokio::time::timeout(
        Duration::from_secs(15),
        command
            .env_clear()
            .env(paths::ENV_DATA_DIR, &root)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let mut logs = String::new();
    for entry in fs::read_dir(root.join("logs")).unwrap().flatten() {
        logs.push_str(&fs::read_to_string(entry.path()).unwrap());
    }
    fs::remove_dir_all(root).unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Could not read "));
    assert!(
        logs.contains("Could not read "),
        "startup error must reach the log before its guard drops"
    );
    assert!(logs.contains(token::TOKEN_FILE));
    assert!(logs.contains("it was not replaced."));
}

#[tokio::test(flavor = "multi_thread")]
async fn relaunch_keeps_the_token_rotation_switches_it_and_it_never_leaks() {
    let root =
        std::env::temp_dir().join(format!("noplayout-token-{}", noplayout_core::new_token()));
    fs::create_dir_all(&root).unwrap();
    let doc = prepare(&root);

    // First run: the engine creates engine.token, 0600, and the token works for a gated POST.
    let first = start(&root).await;
    assert_eq!(first.port, doc.server.port);
    let token_path = root.join(token::TOKEN_FILE);
    let token = token::read(&root).expect("the engine wrote engine.token");
    assert_eq!(token.len(), 32);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&token_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");
    }
    let header = |t: &str| [(noplayout_core::TOKEN_HEADER, t.to_owned())];
    let h = header(&token);
    let (status, body) = request(
        first.port,
        "POST",
        "/api/v1/rundown/clear-all",
        &[(h[0].0, &h[0].1)],
    )
    .await;
    assert!(
        status == 200 || status == 202 || status == 409,
        "a gated POST with the token: {status} {body}"
    );
    // Never in Health or the diagnostics bundle.
    let (_, health) = request(first.port, "GET", "/api/v1/health", &[]).await;
    assert!(!health.to_string().contains(&token));
    let (_, bundle) = request(
        first.port,
        "GET",
        "/api/v1/diagnostics",
        &[(h[0].0, &h[0].1)],
    )
    .await;
    assert!(!bundle.to_string().contains(&token), "{bundle}");
    assert!(stop(first, &token).await, "shutdown with the token");
    assert_eq!(
        fs::read_to_string(&token_path).unwrap(),
        token,
        "the token file survives a clean exit"
    );

    // Second run: the same token; a wrong one is refused; rotation switches at once.
    let second = start(&root).await;
    let second_health = request(second.port, "GET", "/api/v1/health", &[]).await.1;
    assert_ne!(
        health["epoch"], second_health["epoch"],
        "process restart changes epoch despite the persistent token"
    );
    assert_eq!(
        token::read(&root).unwrap(),
        token,
        "the relaunch reused the token"
    );
    let (status, _) = request(
        second.port,
        "POST",
        "/api/v1/token/rotate",
        &[(noplayout_core::TOKEN_HEADER, "wrong")],
    )
    .await;
    assert_eq!(status, 401);
    let (status, body) = request(
        second.port,
        "POST",
        "/api/v1/token/rotate",
        &[(h[0].0, &h[0].1)],
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let rotated = body["token"]
        .as_str()
        .expect("the new token, once")
        .to_owned();
    assert_ne!(rotated, token);
    assert_eq!(fs::read_to_string(&token_path).unwrap(), rotated);
    // Old token: refused on the internal route (403) and on the gated monitor socket; new: fine.
    let (status, _) = request(
        second.port,
        "POST",
        "/api/v1/token/rotate",
        &[(h[0].0, &h[0].1)],
    )
    .await;
    assert_eq!(status, 401, "the old token is refused from the rotation on");
    let monitor = |t: &str| {
        format!(
            "ws://127.0.0.1:{}/ws/monitor/1/program?token={t}",
            second.port
        )
    };
    match tokio_tungstenite::connect_async(monitor(&token)).await {
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) => assert_eq!(r.status(), 403),
        other => panic!("the old token must be refused on the monitor socket: {other:?}"),
    }
    let (ws, response) = tokio_tungstenite::connect_async(monitor(&rotated))
        .await
        .expect("the new token opens the monitor socket");
    assert_eq!(response.status(), 101);
    drop(ws);
    let rotated_header = header(&rotated);
    let (_, bundle) = request(
        second.port,
        "GET",
        "/api/v1/diagnostics",
        &[(rotated_header[0].0, &rotated_header[0].1)],
    )
    .await;
    assert!(
        !bundle.to_string().contains(&rotated) && !bundle.to_string().contains(&token),
        "{bundle}"
    );
    assert!(
        stop(second, &rotated).await,
        "shutdown with the rotated token"
    );

    // Third run reads the rotated token; the logs never held either value.
    let third = start(&root).await;
    assert_eq!(token::read(&root).unwrap(), rotated);
    assert!(stop(third, &rotated).await);
    let mut logs = String::new();
    for entry in fs::read_dir(root.join("logs")).unwrap().flatten() {
        logs.push_str(&fs::read_to_string(entry.path()).unwrap_or_default());
    }
    for entry in fs::read_dir(&root).unwrap().flatten() {
        if entry.file_name().to_string_lossy().ends_with(".stderr") {
            logs.push_str(&fs::read_to_string(entry.path()).unwrap_or_default());
        }
    }
    assert!(!logs.is_empty());
    assert!(
        !logs.contains(&token) && !logs.contains(&rotated),
        "a token reached the logs"
    );
    let _ = std::io::stdout().flush();
    fs::remove_dir_all(PathBuf::from(&root)).ok();
}
