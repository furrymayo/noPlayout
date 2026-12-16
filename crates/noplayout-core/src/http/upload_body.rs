//! Complete an admitted upload's HTTP entity before exposing its reply. Multipart can reject
//! from headers or a field name without reading the rest; hyper's cheap one-poll drain can
//! then close with unread data. Retain the raw stream across that early return, without
//! buffering a ZIP, and discard only within the route's existing byte budget.
use axum::{
    body::{Body, BodyDataStream, Bytes},
    extract::{Request, State},
    http::header::CONTENT_LENGTH,
    middleware::Next,
    response::Response,
};
use futures_util::{Stream, StreamExt};
use std::{
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

struct Reader {
    stream: BodyDataStream,
    received: usize,
    done: bool,
}

#[derive(Clone)]
struct Shared(Arc<Mutex<Reader>>);

impl Stream for Shared {
    type Item = Result<Bytes, axum::Error>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut reader = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let next = reader.stream.poll_next_unpin(cx);
        match &next {
            Poll::Ready(Some(Ok(bytes))) => {
                reader.received = reader.received.saturating_add(bytes.len());
            }
            Poll::Ready(None) | Poll::Ready(Some(Err(_))) => reader.done = true,
            Poll::Pending => {}
        }
        next
    }
}

impl Shared {
    fn finished(&self, limit: usize) -> bool {
        let reader = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // As with the extractor limit, one data frame may cross the cap. Never continue
        // pulling an over-budget stream, nor poll again after a transport failure.
        reader.done || reader.received > limit
    }
}

pub(super) async fn drain(State(limit): State<usize>, request: Request, next: Next) -> Response {
    if request
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .is_some_and(|length| length > limit as u64)
    {
        // Preserve early size admission, especially an import whose declared oversized
        // body never arrives. Size-limit refusals must not wait for that untrusted length.
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let mut remaining = Shared(Arc::new(Mutex::new(Reader {
        stream: body.into_data_stream(),
        received: 0,
        done: false,
    })));
    let request = Request::from_parts(parts, Body::from_stream(remaining.clone()));
    let response = next.run(request).await;
    // The handler/extractor has now dropped its consumer. Only this task polls the retained
    // stream; the short mutex is never held across an await. Keep status and problem bodies.
    while !remaining.finished(limit) {
        let _ = remaining.next().await;
    }
    response
}
