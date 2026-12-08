//! Real-process settings bootstrap/rebind acceptance. Not a reference-machine timing gate.
use futures_util::{SinkExt, StreamExt};
use noplayout_core::{
    channels::HARNESS_ENV_NAMES,
    children, client,
    health::ChildState,
    monitor::NEXT,
    settings::{Scope, Settings},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    path::PathBuf,
    process::Stdio,
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio_tungstenite::tungstenite::Message;

async fn request(port: u16, method: &str, path: &str, headers: &str, body: &str) -> (u16, Value) {
    tokio::time::timeout(Duration::from_secs(15), async {
        let mut stream = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
        stream.write_all(format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}\r\n{body}", body.len()).as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8(bytes).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (head.split_whitespace().nth(1).unwrap().parse().unwrap(), serde_json::from_str(body).unwrap())
    }).await.expect("bounded settings request")
}
fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF/NDI processes; requires renderer bundle, output, and web host"]
async fn real_two_channels_from_settings_keep_renderer_origin_after_public_rebind() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = std::env::temp_dir().join(format!("i1-real-{}", noplayout_core::new_token()));
    fs::create_dir_all(&root).unwrap();
    let mut doc = Settings::default();
    doc.server.port = free_port();
    doc.server.scope = Scope::Localhost;
    let mut second = doc.channels[0].clone();
    second.id = "2".into();
    second.name = "Settings Two".into();
    doc.channels.push(second);
    // Unique sender names, no environment output overrides (ordinary mode is the assertion).
    for channel in &mut doc.channels {
        channel.ndi.source_name = Some(format!(
            "NOPLAYOUT I1 {} {}",
            noplayout_core::new_token(),
            channel.id
        ));
    }
    fs::write(
        root.join("settings.json"),
        serde_json::to_vec_pretty(&doc).unwrap(),
    )
    .unwrap();
    let renderer = std::env::var_os(children::ENV_RENDERER)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            repo.join(if cfg!(target_os = "macos") {
                "target/debug/noplayout-renderer.app/Contents/MacOS/noplayout-renderer"
            } else {
                "target/debug/noplayout-renderer"
            })
        });
    let output = std::env::var_os(children::ENV_OUTPUT)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            repo.join(format!(
                "target/debug/noplayout-output{}",
                std::env::consts::EXE_SUFFIX
            ))
        });
    assert!(renderer.is_file(), "build the renderer bundle first");
    assert!(output.is_file(), "build the output process first");
    let token = "i1-settings-test-only";
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_noplayout-engine"));
    for key in HARNESS_ENV_NAMES.iter().copied().chain([
        "NOPLAYOUT_SIZE",
        "NOPLAYOUT_FAULT_INJECT",
        "NOPLAYOUT_DUMP_PAINTS",
        "NOPLAYOUT_DUMP_AFTER",
        "NOPLAYOUT_STANDBY",
    ]) {
        command.env_remove(key);
    }
    // Ordinary launch: no `--port` (an explicit `--port` selects harness mode, ADR 0121 §6/§8).
    let mut engine = command
        .env(noplayout_core::paths::ENV_DATA_DIR, &root)
        .env(
            noplayout_core::paths::ENV_HOST_DIR,
            std::env::var_os(noplayout_core::paths::ENV_HOST_DIR)
                .map(PathBuf::from)
                .unwrap_or_else(|| repo.join("web/dist/host")),
        )
        .env(children::ENV_OUTPUT, output)
        .env(children::ENV_RENDERER, renderer)
        .env(noplayout_core::ENV_UI_TOKEN, token)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(
            fs::File::create(root.join("children.log")).unwrap(),
        ))
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let result: Result<(), String> = async {
        let mut lines = BufReader::new(engine.stdout.take().unwrap()).lines();
        let port = tokio::time::timeout(Duration::from_secs(40), async {
            while let Some(line) = lines.next_line().await.unwrap() {
                if let Some(url) = line.strip_prefix("noplayout-engine: listening on http://") {
                    return url.parse::<SocketAddr>().unwrap().port();
                }
            }
            panic!("engine exited before listening");
        }).await.map_err(|_| "startup timeout")?;
        assert_eq!(port, doc.server.port, "saved settings own ordinary startup");
        let health = tokio::time::timeout(Duration::from_secs(45), async {
            loop {
                let h = tokio::task::spawn_blocking(move || client::get_health(port, Duration::from_secs(2))).await.unwrap();
                if let Ok(h) = h
                    && h.channels.len() == 2
                    && h.channels.iter().all(|c| [&c.renderer, &c.output, &c.standby].iter().all(|v| v.as_ref().is_some_and(|v| v.state == ChildState::Ok))) { break h; }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }).await.map_err(|_| "two complete settings channel sets never became healthy")?;
        assert_eq!(health.channels.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["1", "2"]);
        let pids: BTreeSet<_> = health.channels.iter().flat_map(|c| [&c.renderer, &c.output, &c.standby].map(|v| v.as_ref().unwrap().pid.unwrap())).collect();
        assert_eq!(pids.len(), 6);
        let (status, snapshot) = request(port, "GET", "/api/v1/settings", "", "").await;
        assert_eq!(status, 200);
        assert_eq!(snapshot["document"], serde_json::to_value(&doc).unwrap());
        assert_eq!(snapshot["status"]["loadedFrom"], "settings");
        assert_eq!(snapshot["status"]["harnessMode"], false);
        let (_, before) = request(port, "GET", "/api/v1/health", "", "").await;
        // ADR 0137 exposes storage paths only in the dedicated Settings response,
        // never Health. Keep equality for every other status field, including runningNow.
        assert!(snapshot["status"]["paths"].is_object());
        assert!(before["settings"].get("paths").is_none(), "Health must not expose storage paths");
        let mut expected_status = snapshot["status"].clone();
        assert!(expected_status.as_object_mut().unwrap().remove("paths").is_some());
        assert_eq!(before["settings"], expected_status);
        let new_port = free_port();
        doc.server.port = new_port;
        let (status, _) = request(port, "PUT", "/api/v1/settings", &format!("If-Match: \"{}\"\r\n", snapshot["rev"].as_u64().unwrap()), &serde_json::to_string(&doc).unwrap()).await;
        assert_eq!(status, 200);
        tokio::time::sleep(Duration::from_millis(2300)).await;
        assert!(tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.is_err(), "old public listener retired");
        let (_, after) = request(new_port, "GET", "/api/v1/health", "", "").await;
        let after_pids: BTreeSet<_> = after["channels"].as_array().unwrap().iter().flat_map(|c| ["renderer", "output", "standby"].map(|k| c[k]["pid"].as_u64().unwrap() as u32)).collect();
        assert_eq!(pids, after_pids, "public rebind must not restart children");
        tokio::task::spawn_blocking(move || client::post_json(new_port, token, "/api/v1/outputs/test-pattern", &json!({"channel":"2", "on":true}), Duration::from_secs(10))).await.unwrap().map_err(|e| e.to_string())?;
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{new_port}/ws/monitor/2/program?token={token}")).await.map_err(|e| e.to_string())?;
        let mut frames = 0;
        tokio::time::timeout(Duration::from_secs(20), async {
            while frames < 2 {
                match ws.next().await {
                    Some(Ok(Message::Binary(jpeg))) => {
                        assert!(jpeg.starts_with(&[0xff, 0xd8]) && jpeg.ends_with(&[0xff, 0xd9]));
                        frames += 1;
                        ws.send(Message::Text(NEXT.into())).await.unwrap();
                    }
                    Some(Ok(Message::Text(_))) => {}
                    other => panic!("monitor closed: {other:?}"),
                }
            }
        }).await.map_err(|_| "renderer origin failed after public rebind")?;
        ws.close(None).await.unwrap();
        println!("real settings startup: harness=false channels=2 outputs=2 renderers=4 distinct_children={} public_rebind=ok old_listener=closed children_unchanged=true monitor2_jpegs={frames}", pids.len());
        tokio::task::spawn_blocking(move || client::post_shutdown(new_port, token, Duration::from_secs(5))).await.unwrap().map_err(|e| e.to_string())?;
        let status = tokio::time::timeout(Duration::from_secs(35), engine.wait()).await.map_err(|_| "shutdown timeout")?.map_err(|e| e.to_string())?;
        if !status.success() { return Err(format!("engine exited with {status}")); }
        Ok(())
    }.await;
    if result.is_err() {
        let _ = engine.kill().await;
        tokio::time::sleep(Duration::from_secs(4)).await;
    }
    assert!(
        result.is_ok(),
        "{}; evidence retained at {}",
        result.unwrap_err(),
        root.display()
    );
    fs::remove_dir_all(root).unwrap();
}
