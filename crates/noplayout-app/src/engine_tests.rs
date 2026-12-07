use super::*;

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
        assert_eq!(engine.status(None).port, 0);
    }
    drop(worker); // cancel + join; no late result can overwrite a closed shell's state
    let engine = state.lock().unwrap();
    assert_eq!(engine.port, 0);
    assert!(engine.child.is_none());
    std::fs::remove_dir_all(&engine.data).unwrap();
}
