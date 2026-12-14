//! The guarded fetcher (ADR 0177 §4). Destinations are checked in the resolver and the client
//! connects only to what the resolver returned (§4.3), so there is no second lookup between
//! check and connect. Redirects are a manual loop of at most five hops, each re-checked with a
//! fresh resolver context (§4.4). Response checks run on the stream (§4.5). Errors carry a
//! category only (§4.7).
//!
//! Client settings (§4.2): `no_proxy`, no cookie store, `referer(false)`, `Policy::none()`,
//! plain http allowed, connect timeout 5 s, total 20 s, User-Agent `noPlayout/<version>`. There
//! is no `danger_accept_invalid_certs` or any other "trust anyway" switch here, and none may be
//! added.

use super::address::{self, AddressClass};
use super::sniff::{self, Sniff, UNDECIDED_LIMIT};
use super::{
    CONNECT_TIMEOUT, ErrorCategory, MAX_BYTES, MAX_PIXELS, MAX_REDIRECTS, MAX_SVG_BYTES, MediaType,
    TOTAL_TIMEOUT, log_target, svg,
};
use reqwest::StatusCode;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, LOCATION};
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use url::Url;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// A name lookup: the system resolver in the engine, a map in tests.
pub type Addresses = Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send>>;
pub trait Lookup: Send + Sync + 'static {
    fn lookup(&self, host: &str) -> Addresses;
}

/// The operating system's resolver (A and AAAA).
pub struct SystemLookup;
impl Lookup for SystemLookup {
    fn lookup(&self, host: &str) -> Addresses {
        let host = host.to_owned();
        Box::pin(async move {
            let addrs = tokio::net::lookup_host((host.as_str(), 0)).await?;
            Ok(addrs.map(|a| a.ip()).collect())
        })
    }
}

/// Test-only: one exact `SocketAddr` the guard treats as `class` instead of its real class,
/// so a loopback test server can stand in for a public or a LAN host. It applies only through
/// the injected resolver, never to a literal-IP URL. Absent from release builds.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestAddress {
    pub addr: SocketAddr,
    pub class: AddressClass,
}

#[derive(Clone)]
pub struct Fetcher {
    lookup: Arc<dyn Lookup>,
    user_agent: String,
    connect_timeout: Duration,
    total_timeout: Duration,
    #[cfg(test)]
    test_address: Option<TestAddress>,
}

impl std::fmt::Debug for Fetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fetcher")
            .field("user_agent", &self.user_agent)
            .finish_non_exhaustive()
    }
}

/// The validators a quiet revalidation sends (§6.2c).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Validators {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FetchRequest {
    pub url: Url,
    /// The settings list `media.lanImageHosts` at the time of the request (§5.1).
    pub lan_hosts: Vec<String>,
    /// Present for a conditional revalidation; a 304 then answers `NotModified`.
    pub validators: Option<Validators>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Fetched {
    pub bytes: Vec<u8>,
    pub media_type: MediaType,
    pub width: u32,
    pub height: u32,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub hops: u32,
}

impl std::fmt::Debug for Fetched {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fetched")
            .field("bytes", &self.bytes.len())
            .field("media_type", &self.media_type)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("etag", &self.etag)
            .field("last_modified", &self.last_modified)
            .field("hops", &self.hops)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Fetched(Fetched),
    NotModified,
}

/// A failed fetch: the category for the API and the UI; the status and hop count for the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchError {
    pub category: ErrorCategory,
    pub status: Option<u16>,
    pub hops: u32,
    /// For `lanNotApproved`: the `host:port` that needs approval, as typed in the URL or in the
    /// redirect hop that was refused (§5.1). Never a resolved address.
    pub approval_host: Option<String>,
}

fn fail(hops: u32, category: ErrorCategory, status: Option<u16>) -> FetchError {
    FetchError {
        category,
        status,
        hops,
        approval_host: None,
    }
}

fn fail_lan(hops: u32, key: String) -> FetchError {
    FetchError {
        category: ErrorCategory::LanNotApproved,
        status: None,
        hops,
        approval_host: Some(key),
    }
}

/// One hop's guard: its port and whether its `host:port` is an approved LAN destination.
#[derive(Clone, Copy)]
struct Guard {
    lan_allowed: bool,
    #[cfg(test)]
    port: u16,
    #[cfg(test)]
    test_address: Option<TestAddress>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Allow,
    Blocked,
    LanNotApproved,
}

impl Guard {
    fn verdict(&self, ip: IpAddr) -> Verdict {
        match self.class_of(ip) {
            AddressClass::Refused => Verdict::Blocked,
            AddressClass::Lan if self.lan_allowed => Verdict::Allow,
            AddressClass::Lan => Verdict::LanNotApproved,
            AddressClass::Public => Verdict::Allow,
        }
    }
    #[cfg(not(test))]
    fn class_of(&self, ip: IpAddr) -> AddressClass {
        address::classify(ip)
    }
    #[cfg(test)]
    fn class_of(&self, ip: IpAddr) -> AddressClass {
        if let Some(test) = self.test_address
            && test.addr == SocketAddr::new(ip, self.port)
        {
            return test.class;
        }
        address::classify(ip)
    }
}

/// The resolver the client connects through: A and AAAA from the lookup, every address
/// classified, only the allowed ones returned. The verdict that emptied the list is recorded for
/// the hop loop, because the client only reports "connection failed".
struct GuardResolver {
    lookup: Arc<dyn Lookup>,
    guard: Guard,
    verdict: Arc<Mutex<Option<ErrorCategory>>>,
}

#[derive(Debug)]
struct Refused;
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("destination refused by the image fetch guard")
    }
}
impl std::error::Error for Refused {}

impl reqwest::dns::Resolve for GuardResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        let lookup = self.lookup.clone();
        let guard = self.guard;
        let verdict = self.verdict.clone();
        Box::pin(async move {
            let record = |category: ErrorCategory| {
                *verdict.lock().unwrap_or_else(|p| p.into_inner()) = Some(category);
            };
            if address::is_localhost_name(&host) {
                record(ErrorCategory::BlockedAddress);
                return Err(Box::new(Refused) as BoxError);
            }
            let addrs = match lookup.lookup(&host).await {
                Ok(a) => a,
                Err(e) => {
                    record(ErrorCategory::Unreachable);
                    return Err(Box::new(e) as BoxError);
                }
            };
            let mut allowed: Vec<SocketAddr> = vec![];
            let mut lan_refused = false;
            let mut blocked = false;
            for ip in addrs {
                match guard.verdict(ip) {
                    // Port 0: the client puts the URL's port in (reqwest's rule).
                    Verdict::Allow => allowed.push(SocketAddr::new(ip, 0)),
                    Verdict::LanNotApproved => lan_refused = true,
                    Verdict::Blocked => blocked = true,
                }
            }
            if allowed.is_empty() {
                record(if lan_refused {
                    ErrorCategory::LanNotApproved
                } else if blocked {
                    ErrorCategory::BlockedAddress
                } else {
                    ErrorCategory::Unreachable
                });
                return Err(Box::new(Refused) as BoxError);
            }
            Ok(Box::new(allowed.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Where a redirect goes (§4.4): only http and https are followed, and https → http is
/// refused as a blocked destination.
pub(crate) fn redirect_target(current: &Url, location: &str) -> Result<Url, ErrorCategory> {
    let next = current
        .join(location)
        .map_err(|_| ErrorCategory::HttpStatus)?;
    if !matches!(next.scheme(), "http" | "https") || next.host_str().is_none() {
        return Err(ErrorCategory::HttpStatus);
    }
    if current.scheme() == "https" && next.scheme() == "http" {
        return Err(ErrorCategory::BlockedAddress);
    }
    Ok(next)
}

/// rustls needs a process-level crypto provider; the `ring` one already in the graph is it.
fn install_crypto_provider() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Every error in the chain, by its own words (reqwest's top error prints the URL, so it is
/// skipped): for the debug log when a fetch ends `unreachable`, never for the operator.
pub(crate) fn error_chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut parts = vec![];
    let mut source = error.source();
    while let Some(e) = source {
        parts.push(e.to_string());
        source = e.source();
    }
    if parts.is_empty() {
        parts.push(error.to_string());
    }
    parts.join(" <- ")
}

/// `reqwest` says "connection failed"; the resolver's verdict says why when it refused.
fn categorize(error: &reqwest::Error, verdict: Option<ErrorCategory>) -> ErrorCategory {
    if let Some(verdict) = verdict {
        return verdict;
    }
    if error.is_timeout() {
        return ErrorCategory::Timeout;
    }
    if is_tls(error) {
        return ErrorCategory::Tls;
    }
    ErrorCategory::Unreachable
}

fn is_tls(error: &reqwest::Error) -> bool {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(e) = source {
        if e.downcast_ref::<rustls::Error>().is_some() {
            return true;
        }
        if let Some(io) = e.downcast_ref::<std::io::Error>()
            && io
                .get_ref()
                .is_some_and(|inner| inner.downcast_ref::<rustls::Error>().is_some())
        {
            return true;
        }
        let text = e.to_string().to_ascii_lowercase();
        if text.contains("certificate") || text.contains("tls") || text.contains("handshake") {
            return true;
        }
        source = e.source();
    }
    false
}

#[derive(Debug, Clone, Copy)]
enum Decided {
    Raster(MediaType),
    Svg,
}
impl Decided {
    fn cap(self) -> usize {
        match self {
            Decided::Raster(_) => MAX_BYTES,
            Decided::Svg => MAX_SVG_BYTES,
        }
    }
}

fn decide(prefix: &[u8]) -> Result<Option<Decided>, ErrorCategory> {
    match sniff::sniff(prefix) {
        Sniff::Image(kind) => Ok(Some(Decided::Raster(kind))),
        Sniff::Svg => Ok(Some(Decided::Svg)),
        Sniff::Undecided if prefix.len() <= UNDECIDED_LIMIT => Ok(None),
        Sniff::Undecided | Sniff::NotAnImage => Err(ErrorCategory::NotAnImage),
    }
}

/// Read the body, deciding the type as soon as the prefix allows and enforcing the byte cap
/// on what was actually read.
async fn read_body(mut response: reqwest::Response) -> Result<(Vec<u8>, Decided), ErrorCategory> {
    let mut buf: Vec<u8> = Vec::new();
    let mut decided: Option<Decided> = None;
    loop {
        let chunk = response.chunk().await.map_err(|e| {
            if e.is_timeout() {
                ErrorCategory::Timeout
            } else {
                tracing::debug!(chain = %error_chain(&e), "unreachable while reading the body: error chain");
                ErrorCategory::Unreachable
            }
        })?;
        let Some(chunk) = chunk else {
            break;
        };
        buf.extend_from_slice(&chunk);
        if decided.is_none() {
            decided = decide(&buf)?;
        }
        if buf.len() > decided.map_or(MAX_BYTES, Decided::cap) {
            return Err(ErrorCategory::TooLarge);
        }
    }
    let decided = match decided {
        Some(d) => d,
        None => decide(&buf)?.ok_or(ErrorCategory::NotAnImage)?,
    };
    if buf.len() > decided.cap() {
        return Err(ErrorCategory::TooLarge);
    }
    Ok((buf, decided))
}

impl Default for Fetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Fetcher {
    /// The engine's fetcher: the system resolver behind the guard.
    pub fn new() -> Self {
        Self::with_lookup(Arc::new(SystemLookup))
    }

    pub fn with_lookup(lookup: Arc<dyn Lookup>) -> Self {
        install_crypto_provider();
        Self {
            lookup,
            user_agent: format!("noPlayout/{}", env!("CARGO_PKG_VERSION")),
            connect_timeout: CONNECT_TIMEOUT,
            total_timeout: TOTAL_TIMEOUT,
            #[cfg(test)]
            test_address: None,
        }
    }

    /// Tests: an injected lookup, short timeouts and one exempt test-server address.
    #[cfg(test)]
    pub fn for_test(lookup: Arc<dyn Lookup>, test_address: Option<TestAddress>) -> Self {
        let mut fetcher = Self::with_lookup(lookup);
        // Short enough for a refused connection to answer fast, long enough that a loaded CI
        // runner starving the runtime for a moment never turns into a `timeout` verdict.
        fetcher.connect_timeout = Duration::from_secs(2);
        fetcher.total_timeout = Duration::from_secs(10);
        fetcher.test_address = test_address;
        fetcher
    }

    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }

    fn client(&self, resolver: GuardResolver) -> reqwest::Result<reqwest::Client> {
        reqwest::Client::builder()
            .dns_resolver(Arc::new(resolver))
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .no_proxy()
            .https_only(false)
            .connect_timeout(self.connect_timeout)
            .timeout(self.total_timeout)
            .user_agent(&self.user_agent)
            .build()
    }

    /// Fetch one link through the guard. Never answers a body or an address, only a category.
    pub async fn fetch(&self, request: FetchRequest) -> Result<Outcome, FetchError> {
        match tokio::time::timeout(self.total_timeout, self.hops(request)).await {
            Ok(result) => result,
            Err(_) => Err(fail(0, ErrorCategory::Timeout, None)),
        }
    }

    async fn hops(&self, request: FetchRequest) -> Result<Outcome, FetchError> {
        let mut url = request.url;
        let mut hops = 0u32;
        loop {
            let (host, port) = match (url.host_str(), url.port_or_known_default()) {
                (Some(host), Some(port)) => (host.to_owned(), port),
                _ => return Err(fail(hops, ErrorCategory::BlockedAddress, None)),
            };
            if address::is_localhost_name(&host) {
                return Err(fail(hops, ErrorCategory::BlockedAddress, None));
            }
            let lan_key = address::lan_key(&host, port);
            let lan_allowed = address::approved(&request.lan_hosts, &lan_key);
            // A literal-IP host never reaches the resolver: the same classes apply here,
            // without any test exemption.
            if let Some(ip) = address::literal_ip(&host) {
                let guard = Guard {
                    lan_allowed,
                    #[cfg(test)]
                    port,
                    #[cfg(test)]
                    test_address: None,
                };
                match guard.verdict(ip) {
                    Verdict::Allow => {}
                    Verdict::Blocked => {
                        return Err(fail(hops, ErrorCategory::BlockedAddress, None));
                    }
                    Verdict::LanNotApproved => return Err(fail_lan(hops, lan_key)),
                }
            }
            let verdict = Arc::new(Mutex::new(None));
            let resolver = GuardResolver {
                lookup: self.lookup.clone(),
                guard: Guard {
                    lan_allowed,
                    #[cfg(test)]
                    port,
                    #[cfg(test)]
                    test_address: self.test_address,
                },
                verdict: verdict.clone(),
            };
            let client = self.client(resolver).map_err(|e| {
                tracing::error!(error = %e, "image fetch client could not be built");
                fail(hops, ErrorCategory::Unreachable, None)
            })?;
            let mut req = client.get(url.clone());
            if let Some(validators) = &request.validators {
                if let Some(etag) = &validators.etag {
                    req = req.header(IF_NONE_MATCH, etag);
                }
                if let Some(last_modified) = &validators.last_modified {
                    req = req.header(IF_MODIFIED_SINCE, last_modified);
                }
            }
            let response = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    let verdict = verdict.lock().unwrap_or_else(|p| p.into_inner()).take();
                    let category = categorize(&e, verdict);
                    tracing::info!(url = %log_target(&url), hops, %category, "web image fetch failed");
                    if category == ErrorCategory::Unreachable {
                        tracing::debug!(url = %log_target(&url), connect = e.is_connect(), chain = %error_chain(&e), "unreachable: error chain");
                    }
                    if category == ErrorCategory::LanNotApproved {
                        return Err(fail_lan(hops, lan_key));
                    }
                    return Err(fail(hops, category, None));
                }
            };
            let status = response.status();
            if status.is_redirection() && status != StatusCode::NOT_MODIFIED {
                let location = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                let Some(location) = location else {
                    return Err(fail(hops, ErrorCategory::HttpStatus, Some(status.as_u16())));
                };
                let next = redirect_target(&url, &location)
                    .map_err(|category| fail(hops, category, Some(status.as_u16())))?;
                hops += 1;
                if hops > MAX_REDIRECTS {
                    tracing::info!(url = %log_target(&url), hops, "web image fetch failed: too many redirects");
                    return Err(fail(hops, ErrorCategory::HttpStatus, Some(status.as_u16())));
                }
                url = next;
                continue;
            }
            if status == StatusCode::NOT_MODIFIED && request.validators.is_some() {
                return Ok(Outcome::NotModified);
            }
            if status != StatusCode::OK {
                tracing::info!(url = %log_target(&url), hops, status = status.as_u16(), "web image fetch failed");
                return Err(fail(hops, ErrorCategory::HttpStatus, Some(status.as_u16())));
            }
            let header = |name: &reqwest::header::HeaderName| {
                response
                    .headers()
                    .get(name)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned)
            };
            let etag = header(&ETAG);
            let last_modified = header(&LAST_MODIFIED);
            let (bytes, decided) = read_body(response).await.map_err(|category| {
                tracing::info!(url = %log_target(&url), hops, %category, "web image refused");
                fail(hops, category, Some(200))
            })?;
            let (media_type, (width, height)) = match decided {
                Decided::Raster(kind) => (
                    kind,
                    sniff::dimensions(kind, &bytes)
                        .ok_or_else(|| fail(hops, ErrorCategory::NotAnImage, Some(200)))?,
                ),
                Decided::Svg => (
                    MediaType::Svg,
                    svg::check(&bytes).map_err(|reject| match reject {
                        svg::SvgReject::NotSvg => fail(hops, ErrorCategory::NotAnImage, Some(200)),
                        svg::SvgReject::Unsafe(reason) => {
                            tracing::info!(url = %log_target(&url), reason, "unsafe SVG refused");
                            fail(hops, ErrorCategory::UnsafeSvg, Some(200))
                        }
                    })?,
                ),
            };
            if u64::from(width) * u64::from(height) > MAX_PIXELS {
                tracing::info!(url = %log_target(&url), width, height, "web image refused: over the pixel cap");
                return Err(fail(hops, ErrorCategory::TooLarge, Some(200)));
            }
            return Ok(Outcome::Fetched(Fetched {
                bytes,
                media_type,
                width,
                height,
                etag,
                last_modified,
                hops,
            }));
        }
    }
}
