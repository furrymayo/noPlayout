use super::*;

#[test]
fn holder_line_requires_exact_shape_nonzero_pid_and_port() {
    let holder = parse_holder("pid 42 port 8687\n").unwrap();
    assert_eq!((holder.pid, holder.port), (42, 8687));
    for bad in [
        "",
        "pid 0 port 8686",
        "pid 1 port 0",
        "pid 1 port 65536",
        "pid -1 port 8",
        "pid 1 port 8 garbage",
        "port 8 pid 1",
        "pid 1 port",
    ] {
        assert!(parse_holder(bad).is_none(), "{bad}");
    }
}

#[test]
fn external_allowlist_checks_parsed_origin_not_substrings() {
    for url in [
        "https://ndi.video/tools",
        "https://ndi.link/NDIRedistV6",
        "https://www.ndi.video/",
        "https://ograf.ebu.io/",
        "http://127.0.0.1:8687/api/docs",
    ] {
        assert!(external_url_allowed_at(url, 8687), "{url}");
    }
    for url in [
        "https://ndi.video.evil.example/",
        "https://ndi.video@evil.example/",
        "https://evil@ndi.video/",
        "https://ndi.video:444/",
        "file:///tmp/a",
        "javascript:alert(1)",
        "http://ndi.video/",
        "http://127.0.0.1:8686/api/docs",
        "http://localhost:8687/api/docs",
        "https://example.com/?ndi.video",
    ] {
        assert!(!external_url_allowed_at(url, 8687), "{url}");
    }
}

#[test]
fn reveal_is_canonical_existing_and_under_the_data_dir() {
    let root = std::env::temp_dir().join(format!("np-app-{}", noplayout_core::new_token()));
    let data = root.join("data");
    std::fs::create_dir_all(data.join("logs")).unwrap();
    std::fs::write(root.join("outside"), b"x").unwrap();
    assert!(reveal_target(&data, &data).is_some());
    assert!(reveal_target(&data, &data.join("logs")).is_some());
    assert!(reveal_target(&data, &data.join("../outside")).is_none());
    assert!(reveal_target(&data, &data.join("missing")).is_none());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("outside"), data.join("escape")).unwrap();
        assert!(reveal_target(&data, &data.join("escape")).is_none());
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn health_is_the_only_secondary_window_route() {
    assert_eq!(window_route("/health"), Some("index.html#/health?window=1"));
    for route in [
        "/settings",
        "https://example.com/",
        "../health",
        "/health?token=x",
    ] {
        assert_eq!(window_route(route), None);
    }
}

#[test]
fn lan_addresses_filter_non_lan_and_duplicate_entries() {
    use std::net::IpAddr;
    let ips: Vec<IpAddr> = [
        "127.0.0.1",
        "0.0.0.0",
        "169.254.1.2",
        "224.0.0.1",
        "255.255.255.255",
        "::1",
        "192.0.2.10",
        "192.0.2.10",
    ]
    .iter()
    .map(|v| v.parse().unwrap())
    .collect();
    assert_eq!(usable_addresses(ips), vec!["192.0.2.10"]);
}

#[test]
fn engine_status_keeps_token_in_ipc_and_refreshes_after_rotation() {
    let data = std::env::temp_dir().join(format!("np-status-{}", noplayout_core::new_token()));
    std::fs::create_dir_all(&data).unwrap();
    let persistent = noplayout_core::token::LaunchToken::persistent(&data).unwrap();
    let engine = Engine {
        mode: Mode::Attached,
        port: 1,
        child: None,
        data: data.clone(),
        error: None,
    };
    let status = engine.status(None);
    let json = serde_json::to_value(&status).unwrap();
    assert!(
        json["token"]
            .as_str()
            .is_some_and(|t| persistent.matches(t))
    );
    assert_eq!(json["dataDir"], data.to_string_lossy().as_ref());
    assert_eq!(
        json["tokenPath"],
        data.join(noplayout_core::token::TOKEN_FILE)
            .to_string_lossy()
            .as_ref()
    );
    // A synthetic file replacement models an engine rotation; no token is logged by the shell.
    std::fs::write(
        data.join(noplayout_core::token::TOKEN_FILE),
        "rotated-test-canary",
    )
    .unwrap();
    assert_eq!(
        engine.status(None).token.as_deref(),
        Some("rotated-test-canary")
    );
    std::fs::write(data.join("engine.holder"), "pid 42 port 8888\n").unwrap();
    assert_eq!(
        engine.status(None).port,
        8888,
        "follow a committed listener rebind"
    );
    std::fs::remove_dir_all(data).unwrap();
}
