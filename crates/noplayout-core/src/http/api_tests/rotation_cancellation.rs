//! Review probe E, made deterministic: hold the blocking writer until the handler is dropped.
use crate::http::{ApiState, api_v1};
use axum::extract::{ConnectInfo, State};
use std::future::{Future, poll_fn};
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

#[test]
fn dropped_rotation_handler_finishes_disk_and_memory_publication() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let dir = std::env::temp_dir().join(format!("np-cancel-{}", crate::new_token()));
        std::fs::create_dir_all(&dir).unwrap();
        let token = crate::token::LaunchToken::persistent(&dir).unwrap();
        let old = token.current().unwrap();
        let (_, generation) = token.admission();
        let state = Arc::new(ApiState {
            token: token.clone(),
            ..ApiState::default()
        });
        let (release, wait) = std::sync::mpsc::channel();
        let (entered, ready) = std::sync::mpsc::channel();
        let blocker = tokio::task::spawn_blocking(move || {
            entered.send(()).unwrap();
            wait.recv().unwrap();
        });
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(crate::TOKEN_HEADER, old.parse().unwrap());
        let mut handler = Box::pin(api_v1::token_rotate(
            State(state),
            ConnectInfo((Ipv4Addr::LOCALHOST, 1).into()),
            headers,
        ));
        poll_fn(|cx| {
            assert!(handler.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        // Let the detached rotation reach the queued write, with the writer still held.
        tokio::task::yield_now().await;
        drop(handler);
        release.send(()).unwrap();
        blocker.await.unwrap();
        // FIFO blocking queue: this barrier finishes only after the token write has finished.
        tokio::task::spawn_blocking(|| ()).await.unwrap();
        let completed = tokio::time::timeout(Duration::from_secs(2), async {
            while !generation.has_changed().unwrap() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .is_ok();
        let on_disk = crate::token::read(&dir).unwrap();
        let changed = on_disk != old;
        let agrees = token.matches(&on_disk);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(changed, "the dropped handler's write must complete");
        assert!(agrees, "a dropped handler must not split file and memory");
        assert!(completed, "rotation must publish socket revocation too");
    });
}
