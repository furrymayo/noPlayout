//! Real two-channel smoke. Build with `cargo xtask web`, `cargo xtask bundle`, and
//! `cargo build -p noplayout-core -p noplayout-output`; run explicitly with `--ignored`.
//! Functional only: not the D-027 reference-mini timing/recovery gate.
use futures_util::{SinkExt, StreamExt};
use noplayout_core::{children, client, health::ChildState, monitor::NEXT};
use std::{collections::BTreeSet, fs, path::PathBuf, process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_tungstenite::tungstenite::Message;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF/NDI processes; requires built renderer bundle, output, and web host"]
async fn real_two_channels_have_six_children_and_channel_two_monitor_frames() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = std::env::temp_dir().join(format!("c0-real-{}", noplayout_core::new_token()));
    fs::create_dir_all(&root).unwrap();
    let renderer = std::env::var_os(children::ENV_RENDERER)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let dir = repo.join("target/debug");
            if cfg!(target_os = "macos") {
                dir.join("noplayout-renderer.app/Contents/MacOS/noplayout-renderer")
            } else {
                dir.join(format!(
                    "noplayout-renderer{}",
                    std::env::consts::EXE_SUFFIX
                ))
            }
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
    let token = "c0-real-test-only";
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_noplayout-engine"));
    // Explicit, isolated test profile; none of the operator's inherited output/fault knobs.
    for key in [
        "NOPLAYOUT_RATE",
        "NOPLAYOUT_SIZE",
        "NOPLAYOUT_NDI_LAYOUT",
        "NOPLAYOUT_NDI_FILL",
        "NOPLAYOUT_FAULT_INJECT",
        "NOPLAYOUT_DUMP_PAINTS",
        "NOPLAYOUT_DUMP_AFTER",
        "NOPLAYOUT_STANDBY",
    ] {
        command.env_remove(key);
    }
    let mut engine = command
        .args(["--port", "0"])
        .env(noplayout_core::paths::ENV_DATA_DIR, &root)
        .env(
            noplayout_core::paths::ENV_HOST_DIR,
            repo.join("web/dist/host"),
        )
        .env(children::ENV_OUTPUT, output)
        .env(children::ENV_RENDERER, renderer)
        .env("NOPLAYOUT_CHANNELS", "2")
        .env("NOPLAYOUT_NDI", "1")
        .env(
            "NOPLAYOUT_NDI_NAME",
            format!("NOPLAYOUT Test {}", noplayout_core::new_token()),
        )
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
        let port = tokio::time::timeout(Duration::from_secs(15), async {
            while let Some(line) = lines.next_line().await.unwrap() {
                if let Some(url) = line.strip_prefix("noplayout-engine: listening on http://") {
                    return url.parse::<std::net::SocketAddr>().unwrap().port();
                }
            }
            panic!("engine exited before its listening line");
        }).await.map_err(|_| "engine listening timeout")?;
        let health = tokio::time::timeout(Duration::from_secs(40), async {
            loop {
                let h = tokio::task::spawn_blocking(move || client::get_health(port, Duration::from_secs(2))).await.unwrap();
                if let Ok(h) = h
                    && h.channels.len() == 2
                    && h.channels.iter().all(|c| c.renderer.as_ref().is_some_and(|v| v.state == ChildState::Ok)
                        && c.output.as_ref().is_some_and(|v| v.state == ChildState::Ok)
                        && c.standby.as_ref().is_some_and(|v| v.state == ChildState::Ok)) { break h; }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }).await.map_err(|_| "health never reported two complete channel process sets")?;
        assert_eq!(health.channels.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["1", "2"]);
        let pids: BTreeSet<_> = health.channels.iter().flat_map(|c|
            [&c.renderer, &c.output, &c.standby].map(|v| v.as_ref().unwrap().pid.unwrap())).collect();
        assert_eq!(pids.len(), 6, "two outputs and four renderers must be distinct processes");
        assert!(health.channels.iter().all(|c| c.ndi.enabled));
        let settings = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let body = tokio::task::spawn_blocking(move || client::get_text(port, "/api/v1/settings", Duration::from_secs(2))).await.unwrap();
                if let Ok(body) = body { break serde_json::from_str::<serde_json::Value>(&body).unwrap(); }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }).await.map_err(|_| "harness settings never became available")?;
        assert_eq!(settings["status"]["harnessMode"], true);
        assert_eq!(settings["document"]["channels"].as_array().unwrap().len(), 1, "saved defaults stay separate from the two environment channels");
        // Reapply has no request body. Do not use post_json: its split header/body writes
        // can race an early Connection: close response and produce TCP RST on macOS.
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut stream = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await.unwrap();
            stream.write_all(b"POST /api/v1/settings/reapply HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await.unwrap();
            let mut response = Vec::new();
            stream.read_to_end(&mut response).await.unwrap();
            assert!(response.starts_with(b"HTTP/1.1 200"), "reapply must succeed");
        }).await.map_err(|_| "harness reapply timeout")?;
        let after = tokio::task::spawn_blocking(move || client::get_health(port, Duration::from_secs(2))).await.unwrap().unwrap();
        let after_pids: BTreeSet<_> = after.channels.iter().flat_map(|c|
            [&c.renderer, &c.output, &c.standby].map(|v| v.as_ref().unwrap().pid.unwrap())).collect();
        assert_eq!(pids, after_pids, "harness reapply must not change channels");
        tokio::task::spawn_blocking(move || client::post_json(port, token,
            "/api/v1/outputs/test-pattern", &serde_json::json!({"channel":"2","on":true}), Duration::from_secs(10)))
            .await.unwrap().map_err(|e| e.to_string())?;
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/ws/monitor/2/program?token={token}"))
            .await.map_err(|e| e.to_string())?;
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
        }).await.map_err(|_| "channel two monitor did not deliver two JPEG frames")?;
        ws.close(None).await.unwrap();
        println!("real channels smoke: channels=2 outputs=2 renderers=4 distinct_children={} monitor2_jpegs={frames}", pids.len());
        tokio::task::spawn_blocking(move || client::post_shutdown(port, token, Duration::from_secs(5)))
            .await.unwrap().map_err(|e| e.to_string())?;
        let status = tokio::time::timeout(Duration::from_secs(35), engine.wait()).await
            .map_err(|_| "engine shutdown timeout")?.map_err(|e| e.to_string())?;
        if !status.success() { return Err(format!("engine exited with {status}")); }
        Ok(())
    }.await;
    if result.is_err() {
        let _ = engine.kill().await;
        tokio::time::sleep(Duration::from_secs(4)).await; // orphan grace for the real children
    }
    assert!(
        result.is_ok(),
        "{}; evidence retained at {}",
        result.unwrap_err(),
        root.display()
    );
    fs::remove_dir_all(root).unwrap();
}
