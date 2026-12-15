//! D12b: one bounded loopback GET, no redirects or arbitrary destination/URL.
use super::{ExportError, MAX_ARCHIVE};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};
const HEADER_LIMIT: usize = 64 * 1024;
fn bad() -> ExportError {
    ExportError::new("download")
}
fn transport(error: io::Error) -> ExportError {
    if matches!(
        error.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
    ) {
        ExportError::new("fetchTimeout")
    } else {
        bad()
    }
}
pub(super) fn artifact_path(id: &str) -> Result<String, ExportError> {
    if id.is_empty()
        || id.len() > 256
        || id == "."
        || id == ".."
        || id.chars().any(char::is_control)
    {
        return Err(bad());
    }
    let mut path = String::from("/api/v1/editor/artifacts/");
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            path.push(char::from(b));
        } else {
            use std::fmt::Write as _;
            write!(path, "%{b:02X}").map_err(|_| bad())?;
        }
    }
    Ok(path)
}
struct DeadlineStream {
    stream: TcpStream,
    deadline: Instant,
}
impl Read for DeadlineStream {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "export deadline"));
        }
        self.stream.set_read_timeout(Some(remaining))?;
        self.stream.read(bytes)
    }
}
fn line(reader: &mut impl BufRead, used: &mut usize) -> Result<String, ExportError> {
    if *used >= HEADER_LIMIT {
        return Err(bad());
    }
    let mut bytes = Vec::new();
    Read::take(&mut *reader, (HEADER_LIMIT - *used + 1) as u64)
        .read_until(b'\n', &mut bytes)
        .map_err(transport)?;
    *used += bytes.len();
    if *used > HEADER_LIMIT || !bytes.ends_with(b"\r\n") {
        return Err(bad());
    }
    bytes.truncate(bytes.len() - 2);
    String::from_utf8(bytes).map_err(|_| bad())
}
/// Same loopback/launch-token pattern as the existing shell client. No generic URL,
/// redirect following, response diagnostics or credential logging crosses the bridge.
pub(super) fn fetch(port: u16, token: &str, id: &str) -> Result<Vec<u8>, ExportError> {
    fetch_with_budget(port, token, id, Duration::from_secs(30))
}
fn fetch_with_budget(
    port: u16,
    token: &str,
    id: &str,
    budget: Duration,
) -> Result<Vec<u8>, ExportError> {
    let path = artifact_path(id)?;
    if port == 0 || token.is_empty() || token.chars().any(char::is_control) {
        return Err(bad());
    }
    let deadline = Instant::now() + budget;
    let mut stream = TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        Duration::from_secs(5),
    )
    .map_err(transport)?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(transport)?;
    write!(stream,"GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{}: {token}\r\nAccept: application/zip\r\nConnection: close\r\n\r\n",noplayout_core::TOKEN_HEADER).map_err(transport)?;
    let mut reader = BufReader::new(DeadlineStream { stream, deadline });
    let mut used = 0;
    let status = line(&mut reader, &mut used)?;
    let parts: Vec<_> = status.split_whitespace().collect();
    if parts.len() < 2 || !matches!(parts[0], "HTTP/1.0" | "HTTP/1.1") || parts[1] != "200" {
        return Err(bad());
    }
    let (mut length, mut transfer, mut media, mut encoding) = (None, None, None, None);
    loop {
        let header = line(&mut reader, &mut used)?;
        if header.is_empty() {
            break;
        }
        let (key, value) = header.split_once(':').ok_or_else(bad)?;
        let value = value.trim().to_owned();
        let slot = match key.to_ascii_lowercase().as_str() {
            "content-length" => &mut length,
            "transfer-encoding" => &mut transfer,
            "content-type" => &mut media,
            "content-encoding" => &mut encoding,
            _ => continue,
        };
        if slot.replace(value).is_some() {
            return Err(bad());
        }
    }
    if !media.as_deref().is_some_and(|s| {
        s.split(';')
            .next()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/zip"))
    }) || encoding
        .as_deref()
        .is_some_and(|s| !s.eq_ignore_ascii_case("identity"))
        || (length.is_some() && transfer.is_some())
    {
        return Err(bad());
    }
    let mut bytes = Vec::new();
    if let Some(transfer) = transfer {
        if !transfer.eq_ignore_ascii_case("chunked") {
            return Err(bad());
        }
        loop {
            let head = line(&mut reader, &mut used)?;
            let size = usize::from_str_radix(head.split(';').next().unwrap_or_default(), 16)
                .map_err(|_| bad())?;
            if size == 0 {
                while !line(&mut reader, &mut used)?.is_empty() {}
                break;
            }
            let end = bytes
                .len()
                .checked_add(size)
                .filter(|n| *n <= MAX_ARCHIVE)
                .ok_or_else(bad)?;
            let start = bytes.len();
            bytes.resize(end, 0);
            reader.read_exact(&mut bytes[start..]).map_err(transport)?;
            let mut crlf = [0; 2];
            reader.read_exact(&mut crlf).map_err(transport)?;
            if crlf != *b"\r\n" {
                return Err(bad());
            }
        }
    } else {
        let declared = length
            .map(|s| s.parse::<usize>().map_err(|_| bad()))
            .transpose()?;
        if declared.is_some_and(|n| n > MAX_ARCHIVE) {
            return Err(bad());
        }
        let limit = declared.unwrap_or(MAX_ARCHIVE);
        reader
            .take((limit + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(transport)?;
        if bytes.len() > limit || declared.is_some_and(|n| n != bytes.len()) {
            return Err(bad());
        }
    }
    Ok(bytes)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener};
    pub(crate) fn server(
        response: Vec<u8>,
        expected_path: &str,
    ) -> (u16, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let expected_path = expected_path.to_owned();
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut b = [0];
                stream.read_exact(&mut b).unwrap();
                request.push(b[0]);
                assert!(request.len() < 4096);
            }
            let request = String::from_utf8(request).unwrap();
            assert!(request.starts_with(&format!("GET {expected_path} HTTP/1.1\r\n")));
            assert!(request.contains("x-noplayout-token: synthetic-native-test-key\r\n"));
            assert!(request.contains("Accept: application/zip\r\n"));
            let _ = stream.write_all(&response);
        });
        (port, worker)
    }
    #[test]
    fn stalled_real_http_response_has_a_named_fetch_timeout() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (release, wait) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            wait.recv().unwrap();
        });
        let error = fetch_with_budget(
            port,
            "synthetic-native-test-key",
            "prepared",
            Duration::from_millis(500),
        )
        .unwrap_err();
        assert_eq!(error.code, "fetchTimeout");
        assert!(error.target.is_none());
        release.send(()).unwrap();
        worker.join().unwrap();
    }
    #[test]
    fn gets_exact_prepared_artifact_bytes_with_existing_auth_header_not_a_latest_lookup() {
        let body = b"PK\x03\x04\x00\xff\x80";
        let mut reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        reply.extend(body);
        let (port, worker) = server(reply, "/api/v1/editor/artifacts/prepared-artifact");
        assert_eq!(
            fetch(port, "synthetic-native-test-key", "prepared-artifact").unwrap(),
            body
        );
        worker.join().unwrap();
    }
    #[test]
    fn encoded_opaque_id_cannot_inject_request_headers_or_select_another_url() {
        let (port, worker) = server(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: 1\r\n\r\nx"
                .to_vec(),
            "/api/v1/editor/artifacts/artifact%2Fwith%20%25",
        );
        assert_eq!(
            fetch(port, "synthetic-native-test-key", "artifact/with %").unwrap(),
            b"x"
        );
        worker.join().unwrap();
        for id in ["", "..", "bad\r\nHeader: value", &"x".repeat(257)] {
            assert!(artifact_path(id).is_err());
        }
    }
    #[test]
    fn decodes_bounded_chunked_zip_body_without_treating_framing_as_file_bytes() {
        let(port,worker)=server(b"HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nPK\r\n3\r\n123\r\n0\r\n\r\n".to_vec(),"/api/v1/editor/artifacts/prepared");
        assert_eq!(
            fetch(port, "synthetic-native-test-key", "prepared").unwrap(),
            b"PK123"
        );
        worker.join().unwrap();
    }
    #[test]
    fn rejects_status_redirect_html_encoding_oversize_truncation_and_ambiguous_framing() {
        for response in [
            "HTTP/1.1 404 Not Found\r\nContent-Type: application/problem+json\r\n\r\n{\"title\":\"private detail\"}".to_owned(),
            "HTTP/1.1 302 Found\r\nLocation: https://example.invalid/archive\r\n\r\n".to_owned(),
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\nprivate detail".to_owned(),
            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Encoding: gzip\r\n\r\nnot raw zip".to_owned(),
            format!("HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\n\r\n",super::super::MAX_ARCHIVE+1),
            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: 4\r\n\r\nx".to_owned(),
            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\nx".to_owned(),
            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\nx".to_owned(),
            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nTransfer-Encoding: chunked\r\n\r\nnope\r\n".to_owned(),
            format!("HTTP/1.1 200 OK\r\n{}\r\n", "X-Too-Long: a".repeat(10_000)),
        ]{let(port,worker)=server(response.into_bytes(),"/api/v1/editor/artifacts/prepared");let err=fetch(port,"synthetic-native-test-key","prepared").unwrap_err();assert_eq!(err.code,"download");assert!(err.target.is_none());worker.join().unwrap();}
    }
}
