use super::*;
use crate::editor::{drafts::Inventory, package, runtime::RuntimeArtifact, testing};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(super) fn inventory(name: &str) -> Inventory {
    let mut document = testing::example_document();
    document.name = name.into();
    Inventory::build(&package::Sources {
        document: &document,
        revision: 0,
        runtime: &RuntimeArtifact::from_code(testing::PLAYABLE_RUNTIME),
        thumbnail_png: &[],
        asset: &|_| Some(testing::example_asset()),
        font: &|_| None,
        allow_font_fallback: false,
    })
    .unwrap()
}

async fn get(port: u16, path: &str) -> (u16, String, Vec<u8>) {
    let mut socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    socket
        .write_all(
            format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .unwrap();
    let mut bytes = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), socket.read_to_end(&mut bytes))
        .await
        .unwrap()
        .unwrap();
    let split = bytes.windows(4).position(|b| b == b"\r\n\r\n").unwrap();
    let headers = String::from_utf8(bytes[..split].to_vec())
        .unwrap()
        .to_ascii_lowercase();
    let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, headers, bytes[split + 4..].to_vec())
}

async fn serve(router: axum::Router) -> (u16, tokio::sync::oneshot::Sender<()>) {
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(async {
            let _ = rx.await;
        })
        .await
        .unwrap();
    });
    (port, tx)
}

#[tokio::test(flavor = "multi_thread")]
async fn transient_drafts_are_private_exact_revoked_and_never_mutate_library_or_air() {
    use crate::playout::{
        Selector,
        tests::rig::{Rig, RigOptions, hash},
    };
    let _fork = crate::FORK_GUARD.read().await;
    let fx = Fx::new();
    let handle = fx.handle(meter(&Arc::new(AtomicU64::new(100)), 1000), priority(false));
    let rig = Rig::start(RigOptions::default()).await;
    let item = rig
        .add("On air", &hash('a'), "1", 1, serde_json::json!({}))
        .await;
    rig.handle
        .take(Selector::Item { item_id: item })
        .await
        .unwrap();
    rig.settle().await;
    assert!(rig.on_layer("1", 1).await.is_some());
    let before = serde_json::to_value(rig.handle.snapshot().await.unwrap()).unwrap();
    let seq_before = rig.last_seq("1").await;
    let methods_before = rig.page("1").methods();
    let library = crate::library::Library::open(fx.root.join("library")).unwrap();
    let state = Arc::new(crate::http::ApiState {
        health: rig.health.clone(),
        library: Some(library.clone()),
        hostbus: Some(rig.bus.clone()),
        preview: Some(handle.clone()),
        ..crate::http::ApiState::default()
    });
    assert!(state.playout.set(rig.handle.clone()).is_ok());
    let policy = crate::settings::Server {
        port: 8686,
        scope: crate::settings::Scope::Localhost,
        access_token: None,
    };
    let (private, stop_private) = serve(crate::http::private_router(
        state.clone(),
        Arc::new(RwLock::new(policy)),
        0,
    ))
    .await;
    let (public, stop_public) = serve(crate::http::router_with_settings(state)).await;
    let lease = lease_id(&handle.start_preview(designed_start()).await.unwrap());
    let first = inventory("First");
    let hash = first.hash().to_owned();
    let expected = first.asset(package::MAIN_FILE).unwrap().bytes;
    handle.install_draft(lease.clone(), first).await.unwrap();
    let path = format!("/editor/drafts/{lease}/{hash}/graphic.mjs");
    assert_eq!(
        get(public, &path).await.0,
        404,
        "never on the public router"
    );
    let reply = get(private, &path).await;
    assert_eq!(reply.0, 200);
    assert!(reply.1.contains("content-type: text/javascript"));
    assert!(reply.1.contains("cache-control: no-store"));
    assert_eq!(reply.2, expected);
    let image = format!(
        "/editor/drafts/{lease}/{hash}/assets/9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3.png"
    );
    assert_eq!(get(private, &image).await.2, testing::example_asset());
    for bad in [
        "../graphic.mjs",
        "%2e%2e/graphic.mjs",
        "assets/%2e%2e/graphic.mjs",
        "%252e%252e/graphic.mjs",
        "graphic.mjs%5cextra",
        "missing.png",
        "reference.png",
        "thumbnail.png",
        "editor.json",
    ] {
        assert_eq!(
            get(private, &format!("/editor/drafts/{lease}/{hash}/{bad}"))
                .await
                .0,
            404,
            "{bad}"
        );
    }
    assert_eq!(
        get(
            private,
            &format!("/editor/drafts/unknown/{hash}/graphic.mjs")
        )
        .await
        .0,
        404
    );
    assert_eq!(
        get(
            private,
            &format!("/editor/drafts/{lease}/{}/graphic.mjs", "f".repeat(64))
        )
        .await
        .0,
        404
    );
    let next = inventory("Second");
    let next_hash = next.hash().to_owned();
    handle.install_draft(lease.clone(), next).await.unwrap();
    assert_eq!(
        get(private, &path).await.0,
        404,
        "replaced drafts disappear immediately"
    );
    let next_path = format!("/editor/drafts/{lease}/{next_hash}/graphic.mjs");
    assert_eq!(get(private, &next_path).await.0, 200);
    handle.stop(lease.clone()).await.unwrap();
    assert_eq!(get(private, &next_path).await.0, 404, "ended lease");
    assert_eq!(
        handle.install_draft(lease, inventory("Late")).await,
        Err(PreviewError::LeaseGone)
    );
    assert!(
        library.graphics().unwrap().is_empty(),
        "no preview Library publication"
    );
    let after = serde_json::to_value(rig.handle.snapshot().await.unwrap()).unwrap();
    // serverNow and autosave progress advance independently of preview requests. Compare all
    // show/on-air facts, and below the actual dispatched sequence and page method inventory.
    for key in [
        "channels",
        "pending",
        "selected",
        "show",
        "tally",
        "variables",
    ] {
        assert_eq!(after[key], before[key], "{key}");
    }
    assert_eq!(rig.last_seq("1").await, seq_before);
    assert_eq!(rig.page("1").methods(), methods_before);
    let _ = stop_private.send(());
    let _ = stop_public.send(());
    handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn transient_read_checks_expiry_even_before_the_supervisor_tick() {
    let _fork = crate::FORK_GUARD.read().await;
    let fx = Fx::new();
    let mut config = fx.config();
    // No metering tick will run at expiry: admission/read must check the deadline themselves.
    config.tick = Duration::from_secs(60);
    let handle = PreviewHandle::start(
        config,
        meter(&Arc::new(AtomicU64::new(100)), 1000),
        priority(false),
        fx.health.clone(),
    );
    let lease = lease_id(&handle.start_preview(designed_start()).await.unwrap());
    let draft = inventory("Expires");
    let hash = draft.hash().to_owned();
    handle.install_draft(lease.clone(), draft).await.unwrap();
    let state = Arc::new(crate::http::ApiState {
        preview: Some(handle.clone()),
        ..crate::http::ApiState::default()
    });
    let policy = crate::settings::Server {
        port: 8686,
        scope: crate::settings::Scope::Localhost,
        access_token: None,
    };
    let (port, stop) = serve(crate::http::private_router(
        state,
        Arc::new(RwLock::new(policy)),
        0,
    ))
    .await;
    let path = format!("/editor/drafts/{lease}/{hash}/graphic.mjs");
    assert_eq!(get(port, &path).await.0, 200);
    assert!(
        handle
            .draft_asset(lease.clone(), hash.clone(), "graphic.mjs".into())
            .await
            .is_some()
    );
    tokio::time::sleep(fx.config().lease_ttl + Duration::from_millis(30)).await;
    assert_eq!(get(port, &path).await.0, 404);
    assert!(
        handle
            .draft_asset(lease.clone(), hash, "graphic.mjs".into())
            .await
            .is_none()
    );
    assert_eq!(
        handle
            .install_draft(lease, inventory("Expired write"))
            .await,
        Err(PreviewError::LeaseGone)
    );
    let _ = stop.send(());
    handle.shutdown().await;
}
