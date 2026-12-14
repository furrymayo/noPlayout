//! The media service inside the playout actor (ADR 0177 §§3, 5.4, 6): the delivery view the
//! one builder reads, and the fetch orchestration. Fetches run on the engine's tokio runtime,
//! off the actor; their results come back as [`Msg::MediaDone`]. Nothing here runs on a timer
//! during air: the only timer is the 1 s after-change debounce of §6.1.
use super::*;
use crate::media::address::{self, AddressClass};
use crate::media::fetch::{FetchError, FetchRequest, Fetcher, Outcome, Validators};
use crate::media::store::{MediaStore, route_path};
use crate::media::{ErrorCategory, LARGE_SIDE, MAX_IN_FLIGHT, MAX_IN_FLIGHT_PER_HOST};
use crate::playout::effective::{MediaResolution, MediaView, NoMedia};
use crate::show::MediaPin;
use serde::{Deserialize, Serialize};

/// A link with no pin and no fetch in flight is fetched this long after the last change to its
/// field (§6.1; the data form PATCHes ~100 ms after input).
pub const MEDIA_FETCH_DEBOUNCE: Duration = Duration::from_secs(1);

/// Why a fetch was started; decides what its result does (§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::playout) enum FetchKind {
    /// §6.1 entry, §6.3 refresh, §6.2b unpinned at open: unconditional, a success pins.
    Pin,
    /// §6.2a: the pinned file is verified first; missing or mismatched → fetched again.
    VerifyThenFetch,
    /// §6.2c: quiet conditional revalidation of a verified pin; 304 only touches `checked_at`.
    Revalidate,
}

/// What a fetch task answers with.
#[derive(Debug)]
pub(in crate::playout) enum FetchResult {
    /// The pinned file is present and matches its hash.
    Verified,
    /// Bytes arrived and are in the store.
    Stored {
        sha256: String,
        media_type: crate::media::MediaType,
        bytes: u64,
        width: u32,
        height: u32,
        etag: Option<String>,
        last_modified: Option<String>,
    },
    NotModified,
    Failed(FetchError),
    /// The store could not write the file: kept as "not saved", retried on refresh.
    StoreFailed,
}

/// One link's state on the API (§8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum MediaState {
    Saved,
    Fetching,
    NotSaved,
    UnreachableUsingCopy,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaEntry {
    pub url: String,
    pub state: MediaState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<ErrorCategory>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<MediaPin>,
    /// UTC ms of the last successful check (a 304 or a fetch) this session; not saved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
    /// Items whose image fields use the link.
    pub items: Vec<Uuid>,
    /// Soft notes: `largeImage`, `changedSinceSaved`.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaList {
    pub media: Vec<MediaEntry>,
    /// Linked images not saved for offline (the Health count).
    pub not_saved: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaRefreshOutcome {
    /// Links queued for a fetch.
    pub queued: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaPreflight {
    pub saved: usize,
    pub total: usize,
}

struct InFlight {
    host: String,
    task: tokio::task::JoinHandle<()>,
}

pub(super) struct Runtime {
    store: MediaStore,
    fetcher: Arc<Fetcher>,
    pub(super) lan_hosts: Vec<String>,
    /// Hashes verified present this session (hashed at open or written by us).
    verified: BTreeSet<String>,
    /// The last failed attempt per link this session (not retried automatically, §6.1).
    failed: BTreeMap<String, ErrorCategory>,
    /// Last successful check this session (not saved: it would dirty the show on every open).
    checked_at: BTreeMap<String, i64>,
    /// Soft notes per link: large image, changed since saved.
    notes: BTreeMap<String, BTreeSet<&'static str>>,
    /// §6.1 per-field debounce: (item, field) → (link, due).
    pending: BTreeMap<(Uuid, String), (String, Instant)>,
    /// Fetches waiting for a concurrency slot.
    queue: VecDeque<(String, FetchKind)>,
    in_flight: BTreeMap<String, InFlight>,
}

impl Runtime {
    pub(super) fn new(
        fs: Arc<dyn crate::settings::fs::SettingsFs>,
        data: &std::path::Path,
        fetcher: Arc<Fetcher>,
        lan_hosts: Vec<String>,
    ) -> Self {
        Self {
            store: MediaStore::new(fs, data),
            fetcher,
            lan_hosts,
            verified: BTreeSet::new(),
            failed: BTreeMap::new(),
            checked_at: BTreeMap::new(),
            notes: BTreeMap::new(),
            pending: BTreeMap::new(),
            queue: VecDeque::new(),
            in_flight: BTreeMap::new(),
        }
    }

    /// A show was closed: drop its session state and abort its fetches.
    pub(super) fn reset(&mut self) {
        self.failed.clear();
        self.checked_at.clear();
        self.notes.clear();
        self.pending.clear();
        self.queue.clear();
        for (_, flight) in std::mem::take(&mut self.in_flight) {
            flight.task.abort();
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.pending.values().map(|(_, due)| *due).min()
    }
}

/// §5.4: a literal always-refused address, `localhost`, or a literal unapproved LAN address.
fn refused_by_literal(url_key: &str, lan_hosts: &[String]) -> bool {
    let Some(url) = crate::media::parse_link(url_key) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    if address::is_localhost_name(host) {
        return true;
    }
    let Some(ip) = address::literal_ip(host) else {
        return false;
    };
    match address::classify(ip) {
        AddressClass::Refused => true,
        AddressClass::Lan => {
            let port = url.port_or_known_default().unwrap_or(0);
            !address::approved(lan_hosts, &address::lan_key(host, port))
        }
        AddressClass::Public => false,
    }
}

/// The delivery view (§3.1): pins whose copy is verified present, then refusals.
pub(super) struct View<'a> {
    pins: &'a BTreeMap<String, MediaPin>,
    runtime: &'a Runtime,
}

impl MediaView for View<'_> {
    fn resolve(&self, url_key: &str) -> MediaResolution {
        if let Some(pin) = self.pins.get(url_key)
            && self.runtime.verified.contains(&pin.sha256)
        {
            return MediaResolution::Pinned(route_path(&pin.sha256, pin.media_type));
        }
        if refused_by_literal(url_key, &self.runtime.lan_hosts)
            || self
                .runtime
                .failed
                .get(url_key)
                .is_some_and(|c| c.is_refusal())
        {
            return MediaResolution::Refused;
        }
        MediaResolution::Passthrough
    }
}

impl Actor {
    pub(super) fn media_view(&self) -> View<'_> {
        View {
            pins: &self.show.document().media_pins,
            runtime: &self.media,
        }
    }

    /// Resolve every item's graphic into the cache, so `linked_images` can read it immutably.
    pub(super) fn warm_graphics(&mut self) {
        let refs: Vec<GraphicRef> = self
            .show
            .document()
            .items
            .iter()
            .map(|i| i.graphic.clone())
            .collect();
        for graphic in refs {
            let _ = self.graphic(&graphic);
        }
    }

    /// Every link in an image field of the open show: pin key → the items using it. Items whose
    /// graphic is not in the cache (missing from the library, or not warmed yet) contribute
    /// every http(s) string value, so a pin is never dropped for a graphic that is merely
    /// missing.
    pub(super) fn linked_images(&self) -> BTreeMap<String, Vec<Uuid>> {
        let items: Vec<Arc<RundownItem>> = self.show.document().items.clone();
        let mut links: BTreeMap<String, Vec<Uuid>> = BTreeMap::new();
        for item in items {
            match self.graphics_cache.get(&item.graphic.version_hash) {
                Some(graphic) => {
                    let effective = effective_data(
                        &item,
                        &self.variables,
                        self.time.now().utc_us,
                        &graphic.fields,
                        &NoMedia,
                    );
                    for url in effective.image_urls.into_values() {
                        links.entry(url).or_default().push(item.id);
                    }
                }
                None => {
                    for value in item.data.values() {
                        if let Some(url) = value.as_str().and_then(crate::media::link_key) {
                            links.entry(url).or_default().push(item.id);
                        }
                    }
                }
            }
        }
        for ids in links.values_mut() {
            ids.dedup();
        }
        links
    }

    fn media_state(&self, url: &str, pin: Option<&MediaPin>) -> MediaState {
        let refused = refused_by_literal(url, &self.media.lan_hosts)
            || self.media.failed.get(url).is_some_and(|c| c.is_refusal());
        let saved = pin.is_some_and(|p| self.media.verified.contains(&p.sha256));
        if saved {
            if self.media.failed.contains_key(url) {
                MediaState::UnreachableUsingCopy
            } else {
                MediaState::Saved
            }
        } else if refused {
            MediaState::Refused
        } else if self.media.in_flight.contains_key(url)
            || self.media.queue.iter().any(|(u, _)| u == url)
            || self.media.pending.values().any(|(u, _)| u == url)
        {
            MediaState::Fetching
        } else {
            MediaState::NotSaved
        }
    }

    /// `GET /api/v1/rundown/media` (§8).
    pub(super) fn media_list(&mut self) -> MediaList {
        self.warm_graphics();
        self.media_list_cached()
    }

    fn media_list_cached(&self) -> MediaList {
        let links = self.linked_images();
        let pins = self.show.document().media_pins.clone();
        let mut media = vec![];
        let mut not_saved = 0;
        for (url, items) in links {
            let pin = pins.get(&url);
            let state = self.media_state(&url, pin);
            if state != MediaState::Saved && state != MediaState::UnreachableUsingCopy {
                not_saved += 1;
            }
            let mut notes: Vec<String> = self
                .media
                .notes
                .get(&url)
                .map(|n| n.iter().map(|s| (*s).to_owned()).collect())
                .unwrap_or_default();
            if pin.is_some_and(|p| p.width > LARGE_SIDE || p.height > LARGE_SIDE)
                && !notes.iter().any(|n| n == "largeImage")
            {
                notes.push("largeImage".into());
            }
            media.push(MediaEntry {
                state,
                last_error: self.media.failed.get(&url).copied(),
                pin: pin.cloned(),
                checked_at: self.media.checked_at.get(&url).copied(),
                items,
                notes,
                url,
            });
        }
        MediaList { media, not_saved }
    }

    /// The Health count (§8): linked images not saved for offline.
    pub(super) fn media_not_saved(&self) -> usize {
        self.media_list_cached().not_saved
    }

    // ---- scheduling (§6) ----

    /// After every show change (§6.1): compare the links in image fields with the pins and the
    /// in-flight set; a new link is fetched 1 s after the last change to its field, and a newer
    /// value for the same field cancels the older pending fetch.
    pub(super) fn media_after_change(&mut self, change: &Change) {
        let now = Instant::now();
        let mut touched: Vec<(Uuid, String, Option<String>)> = vec![];
        for id in &change.affected_items {
            let Ok(item) = self.item(*id) else {
                continue;
            };
            let Ok(graphic) = self.graphic(&item.graphic) else {
                continue;
            };
            let effective = effective_data(
                &item,
                &self.variables,
                self.time.now().utc_us,
                &graphic.fields,
                &NoMedia,
            );
            for key in graphic
                .fields
                .iter()
                .filter(|(_, s)| s.image)
                .map(|(k, _)| k)
            {
                touched.push((*id, key.clone(), effective.image_urls.get(key).cloned()));
            }
        }
        for id in &change.removed_items {
            self.media.pending.retain(|(item, _), _| item != id);
        }
        let pins = &self.show.document().media_pins;
        for (id, key, url) in touched {
            match url {
                Some(url)
                    if !pins.contains_key(&url)
                        && !self.media.in_flight.contains_key(&url)
                        && !self.media.queue.iter().any(|(u, _)| *u == url)
                        && !self.media.failed.contains_key(&url)
                        && !refused_by_literal(&url, &self.media.lan_hosts) =>
                {
                    // A newer value for the same field replaces (cancels) the older one.
                    self.media
                        .pending
                        .insert((id, key), (url, now + MEDIA_FETCH_DEBOUNCE));
                }
                _ => {
                    self.media.pending.remove(&(id, key));
                }
            }
        }
    }

    /// The 1 s debounce fired: start the fetches whose field has not changed since.
    pub(super) fn media_tick(&mut self) {
        let now = Instant::now();
        let due: Vec<((Uuid, String), String)> = self
            .media
            .pending
            .iter()
            .filter(|(_, (_, at))| *at <= now)
            .map(|(k, (url, _))| (k.clone(), url.clone()))
            .collect();
        for (key, url) in due {
            self.media.pending.remove(&key);
            // Still the field's value and still unpinned: fetch.
            let current = self
                .item(key.0)
                .ok()
                .and_then(|item| {
                    let graphic = self.graphic(&item.graphic).ok()?;
                    effective_data(
                        &item,
                        &self.variables,
                        self.time.now().utc_us,
                        &graphic.fields,
                        &NoMedia,
                    )
                    .image_urls
                    .remove(&key.1)
                })
                .is_some_and(|u| u == url);
            if current && !self.show.document().media_pins.contains_key(&url) {
                self.media_enqueue(url, FetchKind::Pin);
            }
        }
    }

    /// Show open (§6.2): verify every pin (re-fetch a missing or mismatched file), fetch the
    /// unpinned links, revalidate the verified pins quietly, and one preflight summary.
    pub(super) fn media_open_pass(&mut self) {
        self.warm_graphics();
        let links = self.linked_images();
        let pins = self.show.document().media_pins.clone();
        for url in pins.keys() {
            self.media_enqueue(url.clone(), FetchKind::VerifyThenFetch);
        }
        let mut saved = 0;
        for url in links.keys() {
            if pins.contains_key(url) {
                saved += 1;
            } else if !refused_by_literal(url, &self.media.lan_hosts) {
                self.media_enqueue(url.clone(), FetchKind::Pin);
            }
        }
        let preflight = MediaPreflight {
            saved,
            total: links.len(),
        };
        // A show without links has nothing to report (and no event to bump the revision).
        if preflight.total > 0 {
            self.health.event(
                crate::health::EventTone::Ok,
                wording::fill(
                    wording::media::PREFLIGHT,
                    &[
                        ("saved", &preflight.saved.to_string()),
                        ("total", &preflight.total.to_string()),
                    ],
                ),
            );
            self.emit(EventKind::Media, json!({"preflight": preflight}));
        }
    }

    /// §6.3: "Refresh from link" (one URL) or "Check all links" (every link in the show): an
    /// unconditional fetch. A failure keeps the last good copy.
    pub(super) fn media_refresh(
        &mut self,
        url: Option<String>,
    ) -> Result<MediaRefreshOutcome, PlayoutError> {
        self.ensure_no_restore()?;
        self.warm_graphics();
        let links = self.linked_images();
        let targets: Vec<String> = match url {
            Some(url) => {
                let key = crate::media::link_key(&url).unwrap_or(url);
                if !links.contains_key(&key) {
                    return Err(PlayoutError::not_found(wording::media::LINK_NOT_IN_SHOW));
                }
                vec![key]
            }
            None => links.keys().cloned().collect(),
        };
        let mut queued = vec![];
        for url in targets {
            self.media.failed.remove(&url);
            if refused_by_literal(&url, &self.media.lan_hosts) {
                continue;
            }
            if self.media.in_flight.contains_key(&url)
                || self.media.queue.iter().any(|(u, _)| *u == url)
            {
                queued.push(url);
                continue;
            }
            self.media_enqueue(url.clone(), FetchKind::Pin);
            queued.push(url);
        }
        self.publish_health();
        Ok(MediaRefreshOutcome { queued })
    }

    /// "Use previous image" (§2.3): swap `previous` and current for a link in the show.
    pub(super) async fn media_use_previous(
        &mut self,
        url: String,
    ) -> Result<MediaEntry, PlayoutError> {
        self.ensure_no_restore()?;
        self.warm_graphics();
        let key = crate::media::link_key(&url).unwrap_or(url);
        if !self.linked_images().contains_key(&key) {
            return Err(PlayoutError::not_found(wording::media::LINK_NOT_IN_SHOW));
        }
        let Some(pin) = self.show.document().media_pins.get(&key).cloned() else {
            return Err(PlayoutError::conflict(wording::media::NO_PREVIOUS_IMAGE));
        };
        let Some(swapped) = pin.swapped() else {
            return Err(PlayoutError::conflict(wording::media::NO_PREVIOUS_IMAGE));
        };
        if !self.media.verified.contains(&swapped.sha256) {
            let store = self.media.store.clone();
            let (sha, media_type) = (swapped.sha256.clone(), swapped.media_type);
            let present = tokio::task::spawn_blocking(move || store.verify(&sha, media_type))
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or(false);
            if !present {
                return Err(PlayoutError::conflict(
                    wording::media::PREVIOUS_COPY_MISSING,
                ));
            }
            self.media.verified.insert(swapped.sha256.clone());
        }
        self.store_pin(key.clone(), swapped)?;
        let entry = self
            .media_list_cached()
            .media
            .into_iter()
            .find(|e| e.url == key)
            .expect("the link is in the show");
        Ok(entry)
    }

    /// The settings list changed (§5): refused-for-approval links are fetched again.
    pub(super) fn set_lan_hosts(&mut self, hosts: Vec<String>) {
        if self.media.lan_hosts == hosts {
            return;
        }
        self.media.lan_hosts = hosts;
        self.warm_graphics();
        let unblocked: Vec<String> = self
            .media
            .failed
            .iter()
            .filter(|(url, c)| {
                **c == ErrorCategory::LanNotApproved
                    && !refused_by_literal(url, &self.media.lan_hosts)
            })
            .map(|(url, _)| url.clone())
            .collect();
        let links = self.linked_images();
        for url in unblocked {
            self.media.failed.remove(&url);
            if links.contains_key(&url) {
                self.media_enqueue(url, FetchKind::Pin);
            }
        }
        self.publish_health();
    }

    fn media_enqueue(&mut self, url: String, kind: FetchKind) {
        if self.media.in_flight.contains_key(&url)
            || self.media.queue.iter().any(|(u, _)| *u == url)
        {
            return;
        }
        self.media.queue.push_back((url, kind));
        self.media_start_fetches();
    }

    /// §4.6: at most 4 in flight, 2 per host.
    fn media_start_fetches(&mut self) {
        let mut deferred = VecDeque::new();
        while self.media.in_flight.len() < MAX_IN_FLIGHT
            && let Some((url, kind)) = self.media.queue.pop_front()
        {
            let host = crate::media::parse_link(&url)
                .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
                .unwrap_or_default();
            let per_host = self
                .media
                .in_flight
                .values()
                .filter(|f| f.host == host)
                .count();
            if per_host >= MAX_IN_FLIGHT_PER_HOST {
                deferred.push_back((url, kind));
                continue;
            }
            let task = self.media_spawn(&url, kind);
            self.media.in_flight.insert(url, InFlight { host, task });
        }
        deferred.append(&mut self.media.queue);
        self.media.queue = deferred;
    }

    fn media_spawn(&self, url: &str, kind: FetchKind) -> tokio::task::JoinHandle<()> {
        let fetcher = self.media.fetcher.clone();
        let store = self.media.store.clone();
        let tx = self.tx.clone();
        let lan_hosts = self.media.lan_hosts.clone();
        let pin = self.show.document().media_pins.get(url).cloned();
        let parsed = crate::media::parse_link(url);
        let url = url.to_owned();
        tokio::spawn(async move {
            let result = fetch_task(fetcher, store, parsed, pin, kind, lan_hosts).await;
            let _ = tx.send(Msg::MediaDone { url, kind, result }).await;
        })
    }

    /// A fetch task finished (§6): record the outcome, pin, notify, start the next fetch.
    pub(super) fn media_done(&mut self, url: String, kind: FetchKind, result: FetchResult) {
        self.media.in_flight.remove(&url);
        let now = crate::outputs::utc_ms() as i64;
        match result {
            FetchResult::Verified => {
                if let Some(pin) = self.show.document().media_pins.get(&url) {
                    self.media.verified.insert(pin.sha256.clone());
                }
                self.media.checked_at.insert(url.clone(), now);
                // §6.2c: then revalidate quietly.
                if kind == FetchKind::VerifyThenFetch {
                    self.media_enqueue(url.clone(), FetchKind::Revalidate);
                }
                self.emit_media(&url);
            }
            FetchResult::NotModified => {
                self.media.failed.remove(&url);
                self.media.checked_at.insert(url.clone(), now);
                self.emit_media(&url);
            }
            FetchResult::Stored {
                sha256,
                media_type,
                bytes,
                width,
                height,
                etag,
                last_modified,
            } => {
                self.media.verified.insert(sha256.clone());
                self.media.failed.remove(&url);
                self.media.checked_at.insert(url.clone(), now);
                let old = self.show.document().media_pins.get(&url).cloned();
                let changed = old.as_ref().is_some_and(|o| o.sha256 != sha256);
                if old.as_ref().is_some_and(|o| o.sha256 == sha256) {
                    // Same bytes: keep the pin, refresh its validators only when they moved.
                    let mut pin = old.expect("checked");
                    if pin.etag != etag || pin.last_modified != last_modified {
                        pin.etag = etag;
                        pin.last_modified = last_modified;
                        let _ = self.store_pin(url.clone(), pin);
                    }
                    self.emit_media(&url);
                    return;
                }
                let pin = MediaPin {
                    sha256,
                    media_type,
                    bytes,
                    width,
                    height,
                    fetched_at: now,
                    etag,
                    last_modified,
                    previous: old.as_ref().map(MediaPin::as_previous),
                };
                if changed && kind == FetchKind::VerifyThenFetch {
                    self.media
                        .notes
                        .entry(url.clone())
                        .or_default()
                        .insert("changedSinceSaved");
                }
                if width > LARGE_SIDE || height > LARGE_SIDE {
                    tracing::info!(url = %url, width, height, "large linked image pinned");
                }
                if let Err(e) = self.store_pin(url.clone(), pin) {
                    // Past the 512 cap (§2.4): the link stays "not saved".
                    tracing::warn!(url = %url, "pin not stored: {}", e.message);
                }
                self.emit_media(&url);
            }
            FetchResult::Failed(error) => {
                tracing::info!(url = %url, category = %error.category, status = ?error.status, hops = error.hops, "image fetch failed");
                // A verify that found the file missing and then failed to fetch keeps the pin
                // (nothing to show offline), and the state says why.
                self.media.failed.insert(url.clone(), error.category);
                self.emit_media(&url);
            }
            FetchResult::StoreFailed => {
                tracing::error!(url = %url, "pinned image could not be written to the store");
                self.media
                    .failed
                    .insert(url.clone(), ErrorCategory::Unreachable);
                self.emit_media(&url);
            }
        }
        self.media_start_fetches();
        self.publish_health();
    }

    fn store_pin(&mut self, url: String, pin: MediaPin) -> Result<(), PlayoutError> {
        let mut pins = self.show.document().media_pins.clone();
        pins.insert(url, pin);
        if self.show.store_media_pins(pins)? {
            self.mark_dirty();
        }
        Ok(())
    }

    /// Each pin change emits an event so every client updates (§6.4).
    fn emit_media(&mut self, url: &str) {
        let entry = self
            .media_list_cached()
            .media
            .into_iter()
            .find(|e| e.url == url);
        let payload = json!({"url": url, "entry": entry});
        self.emit(EventKind::Media, payload);
    }

    /// On save, pins whose URL no item's image field references are dropped (§2.4).
    pub(super) fn prune_media_pins(&mut self) {
        self.warm_graphics();
        let referenced = self.linked_images();
        let pins = &self.show.document().media_pins;
        if pins.keys().all(|url| referenced.contains_key(url)) {
            return;
        }
        let kept: BTreeMap<String, MediaPin> = pins
            .iter()
            .filter(|(url, _)| referenced.contains_key(*url))
            .map(|(url, pin)| (url.clone(), pin.clone()))
            .collect();
        if let Err(e) = self.show.store_media_pins(kept) {
            tracing::warn!("unreferenced pins could not be dropped: {}", e.message());
        }
    }
}

/// The off-actor part of one fetch: verify, fetch, write to the store.
async fn fetch_task(
    fetcher: Arc<Fetcher>,
    store: MediaStore,
    url: Option<url::Url>,
    pin: Option<MediaPin>,
    kind: FetchKind,
    lan_hosts: Vec<String>,
) -> FetchResult {
    let Some(url) = url else {
        return FetchResult::Failed(FetchError {
            category: ErrorCategory::BlockedAddress,
            status: None,
            hops: 0,
        });
    };
    let mut validators = None;
    match (kind, &pin) {
        (FetchKind::VerifyThenFetch, Some(pin)) => {
            let (store, sha, media_type) = (store.clone(), pin.sha256.clone(), pin.media_type);
            let present = tokio::task::spawn_blocking(move || store.verify(&sha, media_type))
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or(false);
            if present {
                return FetchResult::Verified;
            }
            // Missing or mismatched: a moved show gets its images back by fetching again.
        }
        (FetchKind::VerifyThenFetch, None) => return FetchResult::Verified,
        (FetchKind::Revalidate, Some(pin)) => {
            if pin.etag.is_none() && pin.last_modified.is_none() {
                // Nothing to validate against: the pin stands.
                return FetchResult::NotModified;
            }
            validators = Some(Validators {
                etag: pin.etag.clone(),
                last_modified: pin.last_modified.clone(),
            });
        }
        (FetchKind::Revalidate, None) => return FetchResult::NotModified,
        (FetchKind::Pin, _) => {}
    }
    match fetcher
        .fetch(FetchRequest {
            url,
            lan_hosts,
            validators,
        })
        .await
    {
        Ok(Outcome::NotModified) => FetchResult::NotModified,
        Ok(Outcome::Fetched(fetched)) => {
            let bytes = fetched.bytes.len() as u64;
            let (media_type, body) = (fetched.media_type, fetched.bytes);
            let written = tokio::task::spawn_blocking(move || store.write(&body, media_type)).await;
            match written {
                Ok(Ok(sha256)) => FetchResult::Stored {
                    sha256,
                    media_type,
                    bytes,
                    width: fetched.width,
                    height: fetched.height,
                    etag: fetched.etag,
                    last_modified: fetched.last_modified,
                },
                Ok(Err(e)) => {
                    tracing::error!(error = %e, "media store write failed");
                    FetchResult::StoreFailed
                }
                Err(_) => FetchResult::StoreFailed,
            }
        }
        Err(error) => FetchResult::Failed(error),
    }
}
