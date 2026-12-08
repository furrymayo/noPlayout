//! Import lifecycle logging uses a per-future subscriber, never the test process's global
//! subscriber. The shared writer follows channels_error_tests; the real multipart parser,
//! staged upload and library importer run unchanged.
use super::rig::{HttpRig, multipart};
use crate::http::{ApiState, api_v1};
use axum::body::{Body, Bytes};
use axum::extract::{FromRequest, Multipart, State};
use serde_json::Value;
use std::io::{Cursor, Write};
use std::sync::{Arc, Mutex};
use tracing::instrument::WithSubscriber;

#[derive(Clone, Default)]
struct ImportLog(Arc<Mutex<Vec<u8>>>);
impl Write for ImportLog {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl ImportLog {
    fn dispatch(&self) -> tracing::Dispatch {
        let writer = self.clone();
        tracing::Dispatch::new(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_max_level(tracing::Level::INFO)
                .with_writer(move || writer.clone())
                .finish(),
        )
    }
    fn lines(&self) -> Vec<String> {
        String::from_utf8(self.0.lock().unwrap().clone())
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

async fn import_logged(
    state: Arc<ApiState>,
    ct: &str,
    body: Body,
) -> (Result<Value, u16>, Vec<String>) {
    let request = axum::http::Request::builder()
        .header("content-type", ct)
        .body(body)
        .unwrap();
    let multipart = Multipart::from_request(request, &()).await.unwrap();
    let log = ImportLog::default();
    let result = api_v1::library_import(State(state), multipart)
        .with_subscriber(log.dispatch())
        .await
        .map(|v| v.0)
        .map_err(|e| e.status);
    (result, log.lines())
}

fn assert_lifecycle(lines: &[String], terminal: &str, bytes: usize) {
    assert_eq!(
        lines.len(),
        2,
        "exactly one start and one terminal line: {lines:?}"
    );
    assert!(
        lines[0].contains("INFO") && lines[0].ends_with("import started"),
        "{lines:?}"
    );
    assert!(lines[1].contains(terminal), "{lines:?}");
    assert!(
        lines[1]
            .split_whitespace()
            .any(|f| f == format!("bytes={bytes}")),
        "{lines:?}"
    );
    let ms = lines[1]
        .split_whitespace()
        .find_map(|f| f.strip_prefix("ms="));
    assert!(ms.is_some_and(|n| n.parse::<u64>().is_ok()), "{lines:?}");
}

#[tokio::test]
async fn import_logs_start_and_finished_with_exact_package_bytes() {
    let h = HttpRig::with_library().await;
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../third_party/ograf/v1/examples/minimal");
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for name in [
        "minimal.ograf.json",
        "graphic.mjs",
        "thumbnails/1280x720.png",
        "README.md",
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&std::fs::read(example.join(name)).unwrap())
            .unwrap();
    }
    let package = zip.finish().unwrap().into_inner();
    let (ct, body) = multipart("minimal.zip", &package);
    let (result, lines) = import_logged(h.state.clone(), &ct, Body::from(body)).await;
    let imported = result.unwrap();
    assert_lifecycle(&lines, "import finished", package.len());
    assert!(lines[1].contains("INFO"), "{lines:?}");
    assert!(
        lines[1].contains(imported["name"].as_str().unwrap()),
        "{lines:?}"
    );
    assert!(
        lines[1].contains(imported["id"].as_str().unwrap()),
        "{lines:?}"
    );
}

#[tokio::test]
async fn import_logs_bad_package_as_import_failure() {
    let h = HttpRig::with_library().await;
    let package = b"not a zip";
    let (ct, body) = multipart("bad.zip", package);
    let (result, lines) = import_logged(h.state.clone(), &ct, Body::from(body)).await;
    assert_eq!(result, Err(422));
    assert_lifecycle(&lines, "import failed", package.len());
    assert!(
        lines[1].contains("WARN") && lines[1].contains("stage=\"import\""),
        "{lines:?}"
    );
    assert!(lines[1].contains("invalid zip archive"), "{lines:?}");
}

#[tokio::test]
async fn import_logs_disconnected_body_mid_field_as_upload_failure() {
    use futures_util::StreamExt;
    let h = HttpRig::with_library().await;
    let (ct, body) = multipart("cut.zip", &vec![b'z'; 64 * 1024]);
    let field_start = body.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let received = 16 * 1024;
    let chunks = [
        Ok::<_, std::io::Error>(Bytes::copy_from_slice(&body[..field_start])),
        Ok(Bytes::copy_from_slice(
            &body[field_start..field_start + received],
        )),
    ];
    // Release the transport failure only after the handler wrote the first chunk, rather
    // than racing spawn_blocking with a wall-clock sleep. Multer may otherwise read ahead
    // and surface the error before yielding any data at all.
    let root = h.rig.dir.join("library");
    let failure = futures_util::stream::once(async move {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let wrote_chunk = std::fs::read_dir(&root)
                    .unwrap()
                    .filter_map(Result::ok)
                    .any(|e| {
                        e.file_name().to_string_lossy().starts_with(".upload-")
                            && e.metadata().is_ok_and(|m| m.len() == received as u64)
                    });
                if wrote_chunk {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("handler receives the partial file before the disconnect");
        Err(std::io::Error::new(
            std::io::ErrorKind::ConnectionReset,
            "client disconnected",
        ))
    });
    let stream = futures_util::stream::iter(chunks).chain(failure);
    let (result, lines) = import_logged(h.state.clone(), &ct, Body::from_stream(stream)).await;
    assert!(result.is_err());
    assert_lifecycle(&lines, "import failed", received);
    assert!(
        lines[1].contains("WARN") && lines[1].contains("stage=\"upload\""),
        "{lines:?}"
    );
}

#[tokio::test]
async fn import_logs_cancelled_handler_after_partial_upload() {
    use futures_util::StreamExt;
    let h = HttpRig::with_library().await;
    let (ct, body) = multipart("pending.zip", &vec![b'z'; 64 * 1024]);
    let field_start = body.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let received = 16 * 1024;
    let chunks = [
        Ok::<_, std::io::Error>(Bytes::copy_from_slice(&body[..field_start])),
        Ok(Bytes::copy_from_slice(
            &body[field_start..field_start + received],
        )),
    ];
    let stream = futures_util::stream::iter(chunks).chain(futures_util::stream::pending());
    let request = axum::http::Request::builder()
        .header("content-type", ct)
        .body(Body::from_stream(stream))
        .unwrap();
    let multipart = Multipart::from_request(request, &()).await.unwrap();
    let log = ImportLog::default();
    let mut handler = Box::pin(
        api_v1::library_import(State(h.state.clone()), multipart).with_subscriber(log.dispatch()),
    );
    let root = h.rig.dir.join("library");
    let written = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if std::fs::read_dir(&root)
                .unwrap()
                .filter_map(Result::ok)
                .any(|e| {
                    e.file_name().to_string_lossy().starts_with(".upload-")
                        && e.metadata().is_ok_and(|m| m.len() == received as u64)
                })
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
    });
    tokio::select! {
        result = &mut handler => panic!("pending upload unexpectedly answered: {result:?}"),
        result = written => result.expect("handler writes partial file before cancellation"),
    }
    // Drop outside the poll/subscriber scope, as a connection task can do on disconnect.
    drop(handler);
    let lines = log.lines();
    assert_lifecycle(&lines, "import failed", received);
    assert!(
        lines[1].contains("WARN") && lines[1].contains("stage=\"upload\""),
        "{lines:?}"
    );
    assert!(
        lines[1].contains("reason=request cancelled before an answer (client gone)"),
        "{lines:?}"
    );
    assert!(!lines[1].contains("may still complete"), "{lines:?}");
}

#[tokio::test]
async fn import_logs_missing_file_and_unavailable_library_early_returns() {
    let h = HttpRig::with_library().await;
    let (ct, body) = multipart("empty.zip", b"");
    let body = String::from_utf8(body)
        .unwrap()
        .replace("name=\"file\"", "name=\"other\"");
    let (result, lines) = import_logged(h.state.clone(), &ct, Body::from(body)).await;
    assert_eq!(result, Err(422));
    assert_lifecycle(&lines, "import failed", 0);
    let (ct, body) = multipart("unused.zip", b"unused");
    let (result, lines) = import_logged(Arc::new(ApiState::default()), &ct, Body::from(body)).await;
    assert_eq!(result, Err(404));
    assert_lifecycle(&lines, "import failed", 0);
}

#[test]
fn import_failure_log_redacts_home_in_the_reason() {
    let home = std::path::Path::new("/fictional-home/operator");
    let reason = format!("cannot read {}/private/package.zip", home.display());
    let log = ImportLog::default();
    tracing::dispatcher::with_default(&log.dispatch(), || {
        api_v1::log_import_failure(&reason, "upload", 12, 3, Some(home));
    });
    let lines = log.lines();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("~/private/package.zip"), "{lines:?}");
    assert!(!lines[0].contains(home.to_str().unwrap()), "{lines:?}");
    assert!(
        lines[0].contains("bytes=12") && lines[0].contains("ms=3"),
        "{lines:?}"
    );
}
