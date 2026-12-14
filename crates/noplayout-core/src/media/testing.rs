//! Shared test doubles for the fetcher and the actor's media tests: a loopback HTTP server
//! whose routes a test fills in, a connection-counting probe listener the guard must never
//! reach, and a map resolver.
#![cfg(test)]

use super::fetch::{Addresses, Lookup};
use axum::body::Body;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

type Responder = Arc<dyn Fn(&HeaderMap) -> Response + Send + Sync>;
type Held = Arc<tokio::sync::watch::Sender<bool>>;

/// A loopback HTTP server whose routes the test fills in; it records every request's headers.
pub(crate) struct Server {
    pub(crate) addr: SocketAddr,
    hits: Arc<Mutex<Vec<(String, HeaderMap)>>>,
    routes: Arc<Mutex<HashMap<String, Responder>>>,
    /// Routes whose response waits until the test releases them (concurrency tests).
    holds: Arc<Mutex<HashMap<String, Held>>>,
}

/// Releases one held route.
pub(crate) struct Release(Held);
impl Release {
    pub(crate) fn release(&self) {
        // `send_replace`, not `send`: a release before the request arrives must still stick
        // (`send` drops the value when no receiver exists yet).
        self.0.send_replace(true);
    }
}

impl Server {
    pub(crate) async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let hits: Arc<Mutex<Vec<(String, HeaderMap)>>> = Arc::default();
        let routes: Arc<Mutex<HashMap<String, Responder>>> = Arc::default();
        let holds: Arc<Mutex<HashMap<String, Held>>> = Arc::default();
        let (h, r, held) = (hits.clone(), routes.clone(), holds.clone());
        let app = axum::Router::new().fallback(move |request: axum::extract::Request| {
            let (h, r, held) = (h.clone(), r.clone(), held.clone());
            async move {
                let path = request.uri().path().to_owned();
                let headers = request.headers().clone();
                h.lock().unwrap().push((path.clone(), headers.clone()));
                let hold = held.lock().unwrap().get(&path).cloned();
                if let Some(hold) = hold {
                    let mut rx = hold.subscribe();
                    while !*rx.borrow() {
                        if rx.changed().await.is_err() {
                            break;
                        }
                    }
                }
                let responder = r.lock().unwrap().get(&path).cloned();
                match responder {
                    Some(f) => f(&headers),
                    None => Response::builder()
                        .status(StatusCode::NOT_FOUND)
                        .body(Body::empty())
                        .unwrap(),
                }
            }
        });
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self {
            addr,
            hits,
            routes,
            holds,
        }
    }
    /// An image route whose response waits until `release()`; the request is still recorded in
    /// `hits` the moment it arrives.
    pub(crate) fn held_image(&self, path: &str, bytes: Vec<u8>) -> Release {
        self.image(path, bytes, "image/png");
        let (tx, _rx) = tokio::sync::watch::channel(false);
        let tx = Arc::new(tx);
        self.holds
            .lock()
            .unwrap()
            .insert(path.to_owned(), tx.clone());
        Release(tx)
    }
    /// Requests recorded for paths starting with `prefix`.
    pub(crate) fn hits_under(&self, prefix: &str) -> usize {
        self.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, _)| p.starts_with(prefix))
            .count()
    }
    pub(crate) fn route(
        &self,
        path: &str,
        f: impl Fn(&HeaderMap) -> Response + Send + Sync + 'static,
    ) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_owned(), Arc::new(f));
    }
    pub(crate) fn image(&self, path: &str, bytes: Vec<u8>, content_type: &'static str) {
        self.route(path, move |_| {
            Response::builder()
                .header(header::CONTENT_TYPE, content_type)
                .header(header::ETAG, "\"v1\"")
                .header(header::LAST_MODIFIED, "Sat, 13 Dec 2026 10:00:00 GMT")
                .body(Body::from(bytes.clone()))
                .unwrap()
        });
    }
    pub(crate) fn redirect(&self, path: &str, to: &str) {
        let to = to.to_owned();
        self.route(path, move |_| {
            Response::builder()
                .status(StatusCode::FOUND)
                .header(header::LOCATION, to.clone())
                .header(header::SET_COOKIE, "session=abc; Path=/")
                .body(Body::empty())
                .unwrap()
        });
    }
    pub(crate) fn hits(&self, path: &str) -> Vec<HeaderMap> {
        self.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, _)| p == path)
            .map(|(_, h)| h.clone())
            .collect()
    }
    pub(crate) fn total_hits(&self) -> usize {
        self.hits.lock().unwrap().len()
    }
}

/// A raw listener that only counts connections: the one the guard must never reach.
pub(crate) struct Probe {
    pub(crate) addr: SocketAddr,
    connections: Arc<AtomicUsize>,
}

impl Probe {
    pub(crate) async fn bind(addr: SocketAddr) -> Option<Self> {
        let listener = tokio::net::TcpListener::bind(addr).await.ok()?;
        let addr = listener.local_addr().unwrap();
        let connections: Arc<AtomicUsize> = Arc::default();
        let count = connections.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                drop(stream);
            }
        });
        Some(Self { addr, connections })
    }
    pub(crate) async fn v4() -> Self {
        Self::bind((Ipv4Addr::LOCALHOST, 0).into()).await.unwrap()
    }
    pub(crate) fn connections(&self) -> usize {
        // Let any accept the kernel already completed be counted first.
        std::thread::sleep(std::time::Duration::from_millis(30));
        self.connections.load(Ordering::SeqCst)
    }
}

/// Name → a queue of answers; the last answer repeats. Unknown names fail like NXDOMAIN.
#[derive(Default)]
pub(crate) struct MapLookup {
    answers: Mutex<HashMap<String, VecDeque<Vec<IpAddr>>>>,
    pub(crate) calls: AtomicUsize,
}

impl MapLookup {
    pub(crate) fn with(host: &str, answers: Vec<Vec<IpAddr>>) -> Arc<Self> {
        let lookup = Self::default();
        lookup.set(host, answers);
        Arc::new(lookup)
    }
    pub(crate) fn set(&self, host: &str, answers: Vec<Vec<IpAddr>>) {
        self.answers
            .lock()
            .unwrap()
            .insert(host.to_owned(), answers.into_iter().collect());
    }
}

impl Lookup for MapLookup {
    fn lookup(&self, host: &str) -> Addresses {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let answer = {
            let mut answers = self.answers.lock().unwrap();
            answers.get_mut(host).and_then(|queue| {
                if queue.len() > 1 {
                    queue.pop_front()
                } else {
                    queue.front().cloned()
                }
            })
        };
        Box::pin(async move {
            answer.ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no such host"))
        })
    }
}
