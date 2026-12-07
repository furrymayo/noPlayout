use super::*;

#[test]
fn startup_worker_publishes_its_final_mode_and_ipc_has_no_not_ready_error() {
    let data = std::env::temp_dir().join(format!("np-publish-{}", noplayout_core::new_token()));
    std::fs::create_dir_all(&data).unwrap();
    let state = Arc::new(Mutex::new(Engine {
        mode: Mode::None,
        port: 0,
        child: None,
        data: data.clone(),
        error: None,
    }));
    let (release, wait) = std::sync::mpsc::channel();
    let worker = BackgroundStartup::start_with(state.clone(), move |_| {
        wait.recv().unwrap();
        Engine {
            mode: Mode::Spawned,
            port: 1234,
            child: None,
            data,
            error: None,
        }
    });
    let status = tauri::async_runtime::block_on(crate::engine_status_for(&state)).unwrap();
    release.send(()).unwrap();
    // Join without setting cancellation, so the worker publishes as on a successful launch.
    let mut worker = worker;
    worker.task.take().unwrap().join().unwrap();
    let published = state.lock().unwrap().status(None);
    std::fs::remove_dir_all(&published.data_dir).unwrap();
    assert_eq!(serde_json::to_value(&status).unwrap()["mode"], "starting");
    assert!(
        status.error.is_none(),
        "IPC must not turn normal startup into an error"
    );
    assert!(published.mode == Mode::Spawned);
}

#[test]
fn background_start_keeps_ipc_responsive_and_cancels_before_publication() {
    let data = std::env::temp_dir().join(format!("np-startup-{}", noplayout_core::new_token()));
    std::fs::create_dir_all(&data).unwrap();
    let state = Arc::new(Mutex::new(Engine {
        mode: Mode::None,
        port: 0,
        child: None,
        data: data.clone(),
        error: None,
    }));
    let (entered, ready) = std::sync::mpsc::channel();
    let worker = BackgroundStartup::start_with(state.clone(), move |cancel| {
        entered.send(()).unwrap();
        while !cancel.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(1));
        }
        Engine {
            mode: Mode::Attached,
            port: 1,
            child: None,
            data,
            error: None,
        }
    });
    ready.recv_timeout(Duration::from_secs(2)).unwrap();
    {
        let engine = state
            .try_lock()
            .expect("startup must not hold the IPC lock");
        let status = engine.status(None);
        assert_eq!(status.port, 0);
        assert_eq!(serde_json::to_value(&status).unwrap()["mode"], "starting");
        assert!(
            status.error.is_none(),
            "a missing token is normal during startup"
        );
        let health = noplayout_core::health::HealthState::new().snapshot();
        std::fs::write(
            engine.data.join("engine.holder"),
            format!("pid {} port 8888\n", health.engine.pid),
        )
        .unwrap();
        let status = engine.status(Some(health));
        assert_eq!(serde_json::to_value(&status).unwrap()["mode"], "starting");
        assert!(
            status.health.is_none(),
            "do not publish an unclassified child"
        );
        assert!(status.error.is_none());
    }
    drop(worker); // cancel + join; no late result can overwrite a closed shell's state
    let engine = state.lock().unwrap();
    assert_eq!(engine.port, 0);
    assert!(engine.child.is_none());
    std::fs::remove_dir_all(&engine.data).unwrap();
}
