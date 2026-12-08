//! User-facing lifecycle errors retain causes, not diagnostic paths or exit codes.
use super::*;

// Additional boundary coverage; the six lifecycle regressions below supply RED/GREEN evidence.
#[test]
fn launch_causes_are_selected_from_types_not_arbitrary_diagnostics() {
    use children::LaunchError;
    use std::io::{Error, ErrorKind};
    let cases = [
        (
            LaunchError::Spawn {
                kind: "output process",
                source: Error::new(
                    ErrorKind::PermissionDenied,
                    "private executable (os error 13)",
                ),
            },
            "the output process could not be started: permission was denied",
        ),
        (
            LaunchError::Socket {
                kind: "renderer",
                source: Error::new(ErrorKind::AddrInUse, "private socket (os error 48)"),
            },
            "the connection to the renderer could not be opened: it is already in use",
        ),
        (
            LaunchError::EarlyExit {
                kind: "renderer",
                status: "exit status: 7".into(),
            },
            "the renderer exited before it connected",
        ),
        (
            LaunchError::Timeout {
                kind: "renderer",
                secs: 10,
            },
            "the renderer did not connect within 10 seconds",
        ),
        (
            LaunchError::Refused {
                kind: "renderer",
                source: proto::HelloError::ProtoMismatch { ours: 5, theirs: 4 },
            },
            "the renderer is a different version of noPlayout",
        ),
        (
            LaunchError::Refused {
                kind: "renderer",
                source: proto::HelloError::BadToken,
            },
            "the renderer could not be verified",
        ),
        (
            LaunchError::Protocol {
                kind: "renderer",
                detail: "private startup diagnostics".into(),
            },
            "the renderer sent an unreadable startup message",
        ),
    ];
    for (error, expected) in cases {
        assert_eq!(error.plain_reason(), expected);
    }
    for (kind, expected) in [
        (
            ErrorKind::NotFound,
            "a required file or folder was not found",
        ),
        (ErrorKind::StorageFull, "the disk is full"),
        (ErrorKind::ReadOnlyFilesystem, "the folder is read-only"),
        (
            ErrorKind::Other,
            "the system could not complete the operation",
        ),
    ] {
        assert_eq!(children::plain_io_reason(kind), expected);
    }
}

/// R3-7: every construction site sets a kind round 2 can map to a status; R3-5: a channel
/// with no running spec is named "Channel {id}", a running one by its display name.
#[tokio::test(flavor = "multi_thread")]
async fn every_error_kind_is_set_at_its_construction_site_and_names_the_channel() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let e = r.manager.remove("3").await.unwrap_err();
    assert_eq!(e.kind, ChannelOpErrorKind::NotRunning);
    assert!(e.message.starts_with("Channel 3, "), "{e}");
    let e = r.manager.onair_count("2").await.unwrap_err();
    assert_eq!(e.kind, ChannelOpErrorKind::NotRunning);
    assert!(e.message.starts_with("Channel 2, counting graphics"), "{e}");
    let mut bad = r.spec("1");
    bad.id = "9".into();
    let e = r.manager.add(bad).await.unwrap_err();
    assert_eq!(e.kind, ChannelOpErrorKind::Invalid);
    r.manager.add(r.spec("1")).await.unwrap();
    let e = r.manager.add(r.spec("1")).await.unwrap_err();
    assert_eq!(e.kind, ChannelOpErrorKind::Conflict);
    let mut restart = r.spec("1");
    restart.layers = 12;
    let e = r.manager.reconfigure_output(restart).await.unwrap_err();
    assert_eq!(e.kind, ChannelOpErrorKind::NeedsRestart);
    fs::rename(r.root.join("output"), r.root.join("output.saved")).unwrap();
    let e = r.manager.add(r.spec("2")).await.unwrap_err();
    assert_eq!(e.kind, ChannelOpErrorKind::Failed);
    assert!(
        e.message
            .starts_with("Channel 2, starting the output process"),
        "{e}"
    );
    r.manager.shutdown().await.unwrap();
    let e = r.manager.specs().await.unwrap_err();
    assert_eq!(e.kind, ChannelOpErrorKind::Stopped);
    fs::remove_dir_all(r.root).unwrap();
}

/// R3-10: a validation refusal is not an error-level event; a failure still is.
#[test]
fn validation_refusals_log_below_error_level() {
    let log = ErrorLog::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_max_level(tracing::Level::ERROR)
        .with_writer(move || writer.clone())
        .finish();
    let dispatch = tracing::Dispatch::new(subscriber);
    tracing::dispatcher::with_default(&dispatch, || {
        ChannelOpError::new(
            ChannelOpErrorKind::Invalid,
            "Channel 1",
            "checking settings",
            "enter a channel name",
        );
    });
    assert!(log.0.lock().unwrap().is_empty(), "refusal logged at error");
    tracing::dispatcher::with_default(&dispatch, || {
        ChannelOpError::new(
            ChannelOpErrorKind::Failed,
            "Channel 1",
            "starting the output process",
            "the output process was not found",
        );
    });
    assert!(
        !log.0.lock().unwrap().is_empty(),
        "failure not logged at error"
    );
}

#[derive(Clone, Default)]
struct ErrorLog(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
impl std::io::Write for ErrorLog {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn missing_child_diagnostics_remain_in_tracing_not_plain_copy() {
    use tracing::instrument::WithSubscriber;
    let log = ErrorLog::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_max_level(tracing::Level::ERROR)
        .with_writer(move || writer.clone())
        .finish();
    let dispatch = tracing::Dispatch::new(subscriber);
    let root = std::env::temp_dir().join(format!("c0-missing-{}", crate::new_token()));
    for kind in [Kind::Output, Kind::Renderer] {
        let exe = root.join(kind.label());
        let error = children::launch(
            Launch {
                kind,
                exe: exe.clone(),
                args: vec![],
                output_format: None,
                env_remove: vec![],
                monitor: None,
            },
            HealthState::new().output(),
        )
        .with_subscriber(dispatch.clone())
        .await
        .unwrap_err();
        assert!(error.to_string().contains(exe.to_str().unwrap()));
        assert_eq!(
            error.plain_reason(),
            format!("the {} was not found", kind.label())
        );
        let logs = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        assert!(
            logs.contains(exe.to_str().unwrap()),
            "missing diagnostic executable"
        );
        assert!(logs.contains("was not found"), "missing diagnostic cause");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn renderer_disconnect_before_configure_has_a_plain_contextual_cause() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    r.bus.add_channel("1");
    let handle = children::launch(
        Launch {
            kind: Kind::Renderer,
            exe: r.root.join("renderer"),
            args: vec![],
            output_format: None,
            env_remove: vec![],
            monitor: None,
        },
        r.health.renderer(),
    )
    .await
    .unwrap();
    handle.shutdown().await.unwrap();
    handle.wait_exit().await;
    let error = crate::program::open(
        &r.bus,
        &noplayout_frames::shm::Registry::new(r.root.join("rings.txt")),
        &handle,
        crate::program::ProgramSpec {
            channel: "1",
            run: "config-error",
            port: 1,
            format: proto::Format::HD1080P5994,
            mode: proto::DriveMode::A,
            epoch_mono_ns: 0,
            active: true,
        },
    )
    .await
    .unwrap_err();
    assert!(
        matches!(error, crate::program::OpenError::Configure(_)),
        "{error}"
    );
    let error = supervisor::RendererStartError::from(error);
    assert_plain(
        &r,
        &ChannelOpError::new(
            ChannelOpErrorKind::Failed,
            "Channel 1",
            "starting the program renderer",
            error.plain_reason(),
        ),
        "starting the program renderer",
        "the renderer disconnected before it could receive its settings",
    );
    r.bus.remove_channel("1").await;
    r.stop().await;
}

fn assert_plain(r: &Rig, error: &ChannelOpError, operation: &str, cause: &str) {
    let message = &error.message;
    assert!(message.contains("Channel 1"), "{message}");
    assert!(message.contains(operation), "{message}");
    assert!(message.contains(cause), "{message}");
    assert!(!message.contains(r.root.to_str().unwrap()), "{message}");
    assert!(!message.contains("/"), "{message}");
    assert!(!message.contains('\\'), "{message}");
    assert!(!message.contains("os error"), "{message}");
    assert!(!message.contains("exit status"), "{message}");
}

async fn missing_child(role: &str, restart: bool) {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    let mut spec = r.spec("1");
    if restart {
        r.manager.add(spec.clone()).await.unwrap();
        spec.layers = 10;
    }
    fs::rename(r.root.join(role), r.root.join(format!("{role}.saved"))).unwrap();
    let result = if restart {
        r.manager.restart(spec).await
    } else {
        r.manager.add(spec).await
    };
    let error = result.unwrap_err();
    // Clean up before asserting: a RED run must not leave actors or child processes.
    r.manager.shutdown().await.unwrap();
    assert_plain(
        &r,
        &error,
        if restart {
            "restarting the channel"
        } else if role == "output" {
            "starting the output process"
        } else {
            "starting the program renderer"
        },
        if role == "output" {
            "the output process was not found"
        } else {
            "the renderer was not found"
        },
    );
    if restart {
        assert!(
            error
                .message
                .contains("the previous channel could not be restored"),
            "{error}"
        );
    }
    fs::remove_dir_all(r.root).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_output_add_error_is_plain() {
    missing_child("output", false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_renderer_add_error_is_plain() {
    missing_child("renderer", false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_output_restart_and_failed_undo_error_is_plain() {
    missing_child("output", true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_renderer_restart_and_failed_undo_error_is_plain() {
    missing_child("renderer", true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn standby_early_exit_error_is_plain() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    fs::write(r.root.join("fail-standby"), "").unwrap();
    let error = r.manager.add(r.spec("1")).await.unwrap_err();
    r.manager.shutdown().await.unwrap();
    assert_plain(
        &r,
        &error,
        "starting the program renderer",
        "exited before it connected",
    );
    assert!(!error.message.contains('7'), "{error}");
    fs::remove_dir_all(r.root).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn program_ring_record_failure_error_is_plain() {
    let _fork = crate::FORK_GUARD.read().await;
    let r = Rig::start();
    // A directory in place of the registry file deterministically rejects writes.
    fs::create_dir(r.root.join("rings.txt")).unwrap();
    let error = r.manager.add(r.spec("1")).await.unwrap_err();
    r.manager.shutdown().await.unwrap();
    assert_plain(
        &r,
        &error,
        "starting the program renderer",
        "could not save the picture buffer record",
    );
    assert!(!error.message.contains("noplayout-"), "{error}");
    fs::remove_dir_all(r.root).unwrap();
}
