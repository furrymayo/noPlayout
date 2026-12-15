//! Ordinary-engine negative control: real router response cannot emit the enabling signal.
use super::*;
#[tokio::test]
async fn ordinary_engine_never_sends_identity_signal_even_with_query_attempts() {
    let dir = std::env::temp_dir().join(format!("identity-negative-{}", crate::new_token()));
    std::fs::create_dir_all(&dir).unwrap();
    let original = b"<!doctype html><html><head></head><body></body></html>";
    std::fs::write(dir.join("renderer.html"), original).unwrap();
    std::fs::write(dir.join("editor.html"), original).unwrap();
    let listener = bind(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(Notify::new());
    let state = Arc::new(ApiState {
        host_dir: Some(dir.clone()),
        ..ApiState::default()
    });
    let task = tokio::spawn(serve(listener, state, stop.clone()));
    let bytes = tokio::task::spawn_blocking(move || {
        crate::client::get_text(
            port,
            "/host/renderer.html?__NOPLAYOUT_M5_IDENTITY=1&NOPLAYOUT_M5_TEST_HOOKS=1",
            std::time::Duration::from_secs(5),
        )
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(bytes.as_bytes(), original);
    let editor = tokio::task::spawn_blocking(move || {
        crate::client::get_text(
            port,
            "/host/editor.html?__NOPLAYOUT_M5_IDENTITY=1&NOPLAYOUT_M5_TEST_HOOKS=1",
            std::time::Duration::from_secs(5),
        )
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(editor.as_bytes(), original);
    stop.notify_one();
    task.await.unwrap().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
