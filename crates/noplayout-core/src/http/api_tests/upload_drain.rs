//! Upload replies must not abandon an in-budget HTTP body (including multipart epilogues).
//! No socket retries or sleeps: 100-continue gates the late body, and a staged body stream
//! makes unread tails observable before the real router returns its response on every OS.
use super::rig::{HttpRig, exchange, multipart};
use axum::{
    body::{Body, Bytes},
    extract::Request,
    middleware::Next,
};
use futures_util::Stream;
use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn late_json(path: &str) {
    let h = HttpRig::with_library().await;
    tokio::time::timeout(Duration::from_secs(30), async {
        let mut socket = tokio::net::TcpStream::connect(h.addr()).await.unwrap();
        let head = format!("POST {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 2\r\nExpect: 100-continue\r\n\r\n");
        socket.write_all(head.as_bytes()).await.unwrap();
        let mut interim = Vec::new();
        while !interim.ends_with(b"\r\n\r\n") {
            assert!(interim.len() < 16 * 1024, "bounded interim headers");
            interim.push(socket.read_u8().await.expect("an interim or final reply"));
        }
        assert!(interim.starts_with(b"HTTP/1.1 100 "), "{path} replied before requesting the body: {}", String::from_utf8_lossy(&interim));
        // The server is now actually requesting body bytes; no scheduling sleep is needed.
        socket.write_all(b"{}").await.unwrap();
        let mut reply = Vec::new();
        socket.read_to_end(&mut reply).await.expect("complete reply after draining the body");
        let reply = String::from_utf8(reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 422 "), "{path}: {reply}");
        assert!(reply.contains("application/problem+json"), "{path}: {reply}");
    }).await.expect("late-body request bounded");
}

#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_late_json_fonts() {
    late_json("/api/v1/editor/fonts").await;
}
#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_late_json_assets() {
    late_json("/api/v1/editor/assets").await;
}
#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_late_json_references() {
    late_json("/api/v1/editor/references").await;
}
#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_late_json_zip() {
    late_json("/api/v1/editor/import/zip").await;
}

#[derive(Clone)]
enum Tail {
    Data(Bytes),
    Failed,
    Stalled,
    Done,
}

struct StagedBody {
    prefix: Option<Bytes>,
    tail: Tail,
    deferred: bool,
    eof: Arc<AtomicBool>,
}
impl Stream for StagedBody {
    type Item = Result<Bytes, std::io::Error>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if let Some(prefix) = self.prefix.take() {
            return Poll::Ready(Some(Ok(prefix)));
        }
        if !self.deferred {
            self.deferred = true;
            cx.waker().wake_by_ref();
            return Poll::Pending;
        }
        match std::mem::replace(&mut self.tail, Tail::Done) {
            Tail::Data(bytes) => Poll::Ready(Some(Ok(bytes))),
            Tail::Failed => Poll::Ready(Some(Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "incomplete HTTP entity",
            )))),
            Tail::Stalled => {
                self.tail = Tail::Stalled;
                Poll::Pending
            }
            Tail::Done => {
                self.eof.store(true, Ordering::SeqCst);
                Poll::Ready(None)
            }
        }
    }
}

async fn staged_reply(path: &str, ct: &str, prefix: Vec<u8>, expected: u16) {
    staged_reply_case(path, ct, prefix, expected, false).await;
}

async fn staged_reply_case(path: &str, ct: &str, prefix: Vec<u8>, expected: u16, stall_tail: bool) {
    let tail = if stall_tail {
        Tail::Stalled
    } else {
        Tail::Data(Bytes::from_static(b"HTTP entity epilogue"))
    };
    staged_reply_input(path, ct, prefix, expected, tail, !stall_tail).await;
}

async fn staged_reply_input(
    path: &str,
    ct: &str,
    prefix: Vec<u8>,
    expected: u16,
    tail: Tail,
    expected_eof: bool,
) {
    let h = HttpRig::with_library().await;
    let eof = Arc::new(AtomicBool::new(false));
    let observed = Arc::new(AtomicBool::new(false));
    let middleware_eof = eof.clone();
    let middleware_observed = observed.clone();
    let app = crate::http::router_with_settings(h.state.clone()).layer(axum::middleware::from_fn(
        move |request: Request, next: Next| {
            let prefix = prefix.clone();
            let tail = tail.clone();
            let eof = middleware_eof.clone();
            let observed = middleware_observed.clone();
            async move {
                let (mut parts, _) = request.into_parts();
                // Inject only transport delivery, not handler outcomes. A MIME epilogue belongs
                // to the HTTP entity even when the multipart parser has seen its final boundary.
                parts.headers.remove(axum::http::header::CONTENT_LENGTH);
                let stream = StagedBody {
                    prefix: Some(Bytes::from(prefix)),
                    tail,
                    deferred: false,
                    eof: eof.clone(),
                };
                let response = next
                    .run(Request::from_parts(parts, Body::from_stream(stream)))
                    .await;
                observed.store(eof.load(Ordering::SeqCst), Ordering::SeqCst);
                response
            }
        },
    ));
    let listener = crate::http::bind(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = Arc::new(tokio::sync::Notify::new());
    let server = tokio::spawn(crate::http::serve_router(listener, app, stop.clone()));
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: {ct}\r\nContent-Length: 0\r\n\r\n"
    );
    let reply = tokio::time::timeout(Duration::from_secs(30), exchange(addr, &head, &[]))
        .await
        .expect("staged request bounded")
        .expect("one socket, complete reply");
    stop.notify_one();
    server.await.unwrap().unwrap();
    assert_eq!(reply.status, expected, "{path}: {reply:?}");
    assert_eq!(
        observed.load(Ordering::SeqCst),
        expected_eof,
        "{path}: consume an in-budget tail, but never wait indefinitely beyond the byte cap or a transport error"
    );
    if expected == 200 {
        assert!(reply.body["hash"].is_string(), "{reply:?}");
    } else {
        assert!(reply.is_problem(), "{reply:?}");
    }
    if path == "/api/v1/editor/references" && expected != 200 {
        let png = crate::editor::testing::solid_png(16, 16, [3, 4, 5]);
        let hash = crate::editor::fonts::sha256(&png);
        assert!(
            matches!(
                h.state.references.as_ref().unwrap().get(&hash),
                Err(crate::editor::references::ReferenceError::NotFound)
            ),
            "failed HTTP entity must not publish its reference image"
        );
    }
}

async fn rejected_part(path: &str) {
    let (ct, body) = multipart("bad.bin", b"not a file");
    let body = String::from_utf8(body)
        .unwrap()
        .replace("name=\"file\"", "name=\"unexpected\"")
        .into_bytes();
    staged_reply(path, &ct, body, 422).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_rejected_part_fonts() {
    rejected_part("/api/v1/editor/fonts").await;
}
#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_rejected_part_assets() {
    rejected_part("/api/v1/editor/assets").await;
}
#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_rejected_part_references() {
    rejected_part("/api/v1/editor/references").await;
}
#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_rejected_part_zip() {
    rejected_part("/api/v1/editor/import/zip").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_successful_asset_includes_http_epilogue() {
    let png = crate::editor::testing::solid_png(16, 16, [3, 4, 5]);
    let (ct, body) = multipart("image.png", &png);
    staged_reply("/api/v1/editor/assets", &ct, body, 200).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_successful_reference_includes_http_epilogue() {
    let png = crate::editor::testing::solid_png(16, 16, [3, 4, 5]);
    let (ct, body) = multipart("image.png", &png);
    staged_reply("/api/v1/editor/references", &ct, body, 200).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_folder_bytes_already_consumes_http_entity() {
    // Non-multipart control: Bytes consumes the entity before JSON/schema validation.
    staged_reply(
        "/api/v1/editor/import/folder",
        "application/json",
        b"{}".to_vec(),
        422,
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_unknown_length_stops_at_existing_byte_cap() {
    let limit = crate::editor::uploads::MAX_BYTES + 64 * 1024;
    let (ct, body) = multipart("oversize.ttf", &vec![0; limit + 1]);
    // The injected request has no Content-Length and its tail never arrives. The existing
    // size rejection must remain prompt instead of turning a bounded refusal into a hang.
    staged_reply_case("/api/v1/editor/fonts", &ct, body, 413, true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_oversize_length_rejects_without_waiting_for_body() {
    let h = HttpRig::with_library().await;
    let length = crate::http::api_v1::IMPORT_LIMIT + 1;
    let head = format!(
        "POST /api/v1/editor/import/zip HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nExpect: 100-continue\r\n\r\n"
    );
    let reply = tokio::time::timeout(Duration::from_secs(30), exchange(h.addr(), &head, &[]))
        .await
        .expect("oversize admission bounded")
        .expect("oversize refusal without sending body");
    assert_eq!(reply.status, 413, "{reply:?}");
    assert!(reply.is_problem(), "{reply:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_reference_tail_error_does_not_publish_first_file() {
    let png = crate::editor::testing::solid_png(16, 16, [3, 4, 5]);
    let (ct, body) = multipart("image.png", &png);
    staged_reply_input(
        "/api/v1/editor/references",
        &ct,
        body,
        422,
        Tail::Failed,
        false,
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn upload_drain_reference_epilogue_cannot_escape_existing_body_cap() {
    let png = crate::editor::testing::solid_png(16, 16, [3, 4, 5]);
    let (ct, body) = multipart("image.png", &png);
    let tail = Bytes::from(vec![0; crate::http::editor::REFERENCE_BODY_LIMIT + 1]);
    staged_reply_input(
        "/api/v1/editor/references",
        &ct,
        body,
        413,
        Tail::Data(tail),
        false,
    )
    .await;
}
