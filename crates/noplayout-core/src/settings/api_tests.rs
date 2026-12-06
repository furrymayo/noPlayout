use super::fs::FaultFs;
use super::store_tests::{Fake, open};
use super::*;
use axum::Router;
use serde_json::{Value, json};
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(super) async fn request(
    app: Router,
    method: &str,
    path: &str,
    headers: &str,
    body: &str,
) -> (u16, String, Value) {
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let result = request_at(addr, method, path, headers, body).await;
    task.abort();
    let _ = task.await;
    result
}
pub(super) async fn request_at(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &str,
    body: &str,
) -> (u16, String, Value) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let data = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}\r\n{body}", body.len());
        stream.write_all(data.as_bytes()).await.unwrap();
        let mut bytes = Vec::new(); stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8(bytes).unwrap(); let (head, body) = text.split_once("\r\n\r\n").unwrap();
        let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, head.to_owned(), serde_json::from_str(body).unwrap_or(Value::Null))
    }).await.expect("HTTP request bounded")
}
pub(super) async fn get(h: &SettingsHandle) -> SettingsSnapshot {
    let (status, headers, body) =
        request(routes(h.clone()), "GET", "/api/v1/settings", "", "").await;
    assert_eq!(status, 200);
    let snapshot: SettingsSnapshot = serde_json::from_value(body).unwrap();
    assert!(headers.contains(&format!("etag: \"{}\"", snapshot.rev)));
    snapshot
}
#[tokio::test]
async fn settings_routes_get_put_precondition_validation_and_problem_shapes() {
    let fs = FaultFs::default();
    let (h, _fake): (_, Fake) = open(&fs).await;
    let old = get(&h).await;
    let (status, headers, body) =
        request(routes(h.clone()), "PUT", "/api/v1/settings", "", "{}").await;
    assert_eq!(status, 428);
    assert!(headers.contains("application/problem+json"));
    assert_eq!(body["status"], 428);
    let headers = format!("If-Match: \"{}\"\r\n", old.rev);
    let (status, _, body) =
        request(routes(h.clone()), "PUT", "/api/v1/settings", &headers, "{").await;
    assert_eq!(status, 422);
    assert!(body["errors"].is_array());
    let mut doc = old.document;
    doc.ui.clock24h = false;
    let data = serde_json::to_string(&doc).unwrap();
    let (status, _, body) = request(
        routes(h.clone()),
        "PUT",
        "/api/v1/settings",
        &headers,
        &data,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["rev"], old.rev + 1);
    let (status, _, body) = request(
        routes(h.clone()),
        "PUT",
        "/api/v1/settings",
        &headers,
        &data,
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["type"], "about:blank");
    let (status, _, body) = request(
        routes(h.clone()),
        "POST",
        "/api/v1/settings/reapply",
        "",
        "",
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["rev"], old.rev + 2);
    assert_eq!(get(&h).await.document, doc);
    h.close().await;
}
#[tokio::test]
async fn restart_confirmation_is_required_only_for_affected_onair_channels() {
    let fs = FaultFs::default();
    let (h, fake) = open(&fs).await;
    let old = get(&h).await;
    fake.0.lock().unwrap().onair = 2;
    let mut doc = old.document.clone();
    doc.channels[0].format = crate::channelspec::FORMATS[1].1.into();
    let headers = format!("If-Match: \"{}\"\r\n", old.rev);
    let body = serde_json::to_string(&doc).unwrap();
    let (status, _, problem) = request(
        routes(h.clone()),
        "PUT",
        "/api/v1/settings",
        &headers,
        &body,
    )
    .await;
    assert_eq!(status, 428);
    assert_eq!(
        problem["restartNeeded"],
        json!([{"channel":"1","name":"Main","onAir":2}])
    );
    assert_eq!(get(&h).await.rev, old.rev);
    let (status, _, _) = request(
        routes(h.clone()),
        "PUT",
        "/api/v1/settings?confirmRestart=1",
        &headers,
        &body,
    )
    .await;
    assert_eq!(status, 200);
    h.close().await;
}
