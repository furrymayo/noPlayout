//! The media service inside the playout actor (ADR 0177 §§3, 5.4, 6): the delivery view the
//! one builder reads, and the fetch orchestration. Fetches run on the engine's tokio runtime,
//! off the actor; their results come back as [`Msg::MediaDone`]. Nothing here runs on a timer
//! during air: the only timer is the 1 s after-change debounce of §6.1.
use super::*;
use crate::media::address::{self, AddressClass};
use crate::media::fetch::{FetchError, FetchRequest, Fetcher, Outcome, Validators};
use crate::media::store::{MediaStore, route_path};
use crate::media::{ErrorCategory, LARGE_SIDE, MAX_IN_FLIGHT, MAX_IN_FLIGHT_PER_HOST, loggable};
use crate::playout::effective::{BlankReason, MediaResolution, MediaView, NoMedia};
use crate::show::MediaPin;
use serde::{Deserialize, Serialize};

#[path = "media_runtime/cache.rs"]
mod cache;
#[path = "media_runtime/passes.rs"]
mod passes;

#[cfg(test)]
#[path = "media_runtime/tests.rs"]
mod tests;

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

/// The saved copy on this computer (the pin without its hash).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaCopy {
    /// Root-relative engine URL; never the web address.
    pub src: String,
    pub media_type: crate::media::MediaType,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    /// UTC ms of the fetch that produced the copy.
    pub fetched_at: i64,
}

impl From<&MediaPin> for MediaCopy {
    fn from(pin: &MediaPin) -> Self {
        Self {
            src: route_path(&pin.sha256, pin.media_type),
            media_type: pin.media_type,
            bytes: pin.bytes,
            width: pin.width,
            height: pin.height,
            fetched_at: pin.fetched_at,
        }
    }
}

/// The copy "Use previous image" would bring back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaPrevious {
    pub fetched_at: i64,
}

/// One web image of the open show (§8). Every optional field is present (`null` when absent)
/// so the UI composes reason × consequence from a stable shape; nothing here is a resolved
/// address or a response body (§4.7).
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaEntry {
    pub url: String,
    pub state: MediaState,
    /// The latest attempt's error category this session, or the literal refusal.
    #[schema(required = true, nullable = true)]
    pub category: Option<ErrorCategory>,
    /// The saved copy air uses, verified present on this computer.
    #[schema(required = true, nullable = true)]
    pub copy: Option<MediaCopy>,
    /// UTC ms of the last successful check (a 304 or a fetch) this session; not saved.
    #[schema(required = true, nullable = true)]
    pub checked_at: Option<i64>,
    /// The copy this one replaced, when there is one.
    #[schema(required = true, nullable = true)]
    pub previous: Option<MediaPrevious>,
    /// For `lanNotApproved`: the `host:port` to approve, as typed in the URL or in the refused
    /// redirect hop; never a resolved address.
    #[schema(required = true, nullable = true)]
    pub approval_host: Option<String>,
    /// What delivery does right now: `true` when the field is sent as `""` (§3.1, §5.4).
    pub blanked: bool,
    /// The show-open pass replaced the copy with different bytes (§6.2 a/c); engine memory,
    /// cleared by the next explicit show save or by "Use previous image".
    pub changed_at_open: bool,
    /// The copy is above 2048 × 2048 (§4.5).
    pub large: bool,
    /// Items whose image fields use the link.
    pub items: Vec<Uuid>,
    /// Refused at the per-show saved-copy cap; explicit refresh/open permits a retry.
    pub pin_limit: bool,
    pub fields: Vec<MediaFieldUse>,
}

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaList {
    pub media: Vec<MediaEntry>,
    /// Web images not saved for offline (the Health count).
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
pub struct MediaSummary {
    pub trigger: MediaTrigger,
    pub total: usize,
    pub saved: usize,
    pub not_saved: usize,
    pub blanked: usize,
    pub changed: usize,
    pub failed_kept_copy: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum MediaTrigger {
    ShowOpen,
    CheckAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum MediaDelivery {
    Copy,
    Web,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OnAirHold {
    pub held: MediaDelivery,
    #[schema(required = true, nullable = true)]
    pub held_fetched_at: Option<i64>,
    pub next: MediaDelivery,
}

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaFieldUse {
    pub item: Uuid,
    pub key: String,
    #[schema(required = true, nullable = true)]
    pub on_air: Option<OnAirHold>,
}

struct Pass {
    trigger: MediaTrigger,
    /// Queued checks can also include retained pins no current field uses.
    checks: BTreeSet<String>,
    targets: BTreeSet<String>,
    pending: BTreeSet<String>,
    initial: BTreeMap<String, String>,
    changed: BTreeSet<String>,
    failed_kept: BTreeSet<String>,
}

struct InFlight {
    ticket: u64,
    host: String,
    task: tokio::task::JoinHandle<()>,
}

/// The latest failed attempt on a link this session.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FailedAttempt {
    category: ErrorCategory,
    /// For `lanNotApproved`: the `host:port` of the refused hop, as typed.
    approval_host: Option<String>,
}

pub(super) struct Runtime {
    store: MediaStore,
    fetcher: Arc<Fetcher>,
    pub(super) lan_hosts: Vec<String>,
    /// Hashes verified present this session (hashed at open or written by us).
    verified: BTreeSet<String>,
    /// The last failed attempt per link this session (not retried automatically, §6.1).
    failed: BTreeMap<String, FailedAttempt>,
    /// Last successful check this session (not saved: it would dirty the show on every open).
    checked_at: BTreeMap<String, i64>,
    /// Links whose copy the show-open pass replaced with different bytes (§6.2 a/c); engine
    /// memory only, cleared by an explicit save or by "Use previous image".
    changed_at_open: BTreeSet<String>,
    /// §6.1 per-field debounce: (item, field) → (link, due).
    pending: BTreeMap<(Uuid, String), (String, Instant)>,
    /// Fetches waiting for a concurrency slot.
    queue: VecDeque<(String, FetchKind)>,
    in_flight: BTreeMap<String, InFlight>,
    /// Fetch identity survives show reset so queued completions can never match a new fetch.
    next_ticket: u64,
    /// Definition-level links and warnings; never rebuilt by Health publication.
    pub(super) definitions: BTreeMap<Uuid, crate::playout::effective::Effective>,
    uses: BTreeMap<String, Vec<(Uuid, String)>>,
    pin_limit: BTreeSet<String>,
    pub(super) total: usize,
    pub(super) not_saved: usize,
    pub(super) blanked: usize,
    pass: Option<Pass>,
    /// Refusal events are once per address per engine session, not per open show.
    refused_reported: BTreeSet<String>,
    #[cfg(test)]
    scans: std::sync::atomic::AtomicUsize,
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
            changed_at_open: BTreeSet::new(),
            pending: BTreeMap::new(),
            queue: VecDeque::new(),
            in_flight: BTreeMap::new(),
            next_ticket: 0,
            definitions: BTreeMap::new(),
            uses: BTreeMap::new(),
            pin_limit: BTreeSet::new(),
            total: 0,
            not_saved: 0,
            blanked: 0,
            pass: None,
            refused_reported: BTreeSet::new(),
            #[cfg(test)]
            scans: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// A show was closed: drop its session state and abort its fetches.
    pub(super) fn reset(&mut self) {
        self.verified.clear();
        self.pin_limit.clear();
        self.uses.clear();
        self.definitions.clear();
        self.total = 0;
        self.not_saved = 0;
        self.blanked = 0;
        self.pass = None;
        self.failed.clear();
        self.checked_at.clear();
        self.changed_at_open.clear();
        self.pending.clear();
        self.queue.clear();
        for (_, flight) in std::mem::take(&mut self.in_flight) {
            flight.task.abort();
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.pending.values().map(|(_, due)| *due).min()
    }

    /// An explicit show save (`POST /api/v1/shows/save`): the "changed at open" notes are
    /// acknowledged. The autosave debounce never clears them, or they would last a second.
    pub(super) fn note_explicit_save(&mut self) {
        self.changed_at_open.clear();
    }

    fn can_schedule(&self, pins: &BTreeMap<String, MediaPin>, url: &str) -> bool {
        !pins.contains_key(url)
            && !self.in_flight.contains_key(url)
            && !self.queue.iter().any(|(queued, _)| queued == url)
            && !self.failed.contains_key(url)
            && !self.pin_limit.contains(url)
            && !refused_by_literal(url, &self.lan_hosts)
    }

    /// The latest attempt that counts for a link: the literal refusal first (it needs no
    /// fetch), else the last failed fetch this session.
    fn attempt(&self, url_key: &str) -> Option<FailedAttempt> {
        literal_refusal(url_key, &self.lan_hosts).or_else(|| self.failed.get(url_key).cloned())
    }

    /// The copy air uses: the pin, when its file is verified present (§3.1).
    fn saved_copy<'p>(
        &self,
        pins: &'p BTreeMap<String, MediaPin>,
        url_key: &str,
    ) -> Option<&'p MediaPin> {
        pins.get(url_key)
            .filter(|pin| self.verified.contains(&pin.sha256))
    }

    /// What delivery does without a saved copy (§3.1, §5.4): a refused address or rejected bytes
    /// blank the field; anything else passes the URL through.
    fn blank_reason(&self, url_key: &str) -> Option<BlankReason> {
        let attempt = self.attempt(url_key)?;
        if !attempt.category.blanks_without_copy() {
            return None;
        }
        Some(if attempt.category.is_refusal() {
            BlankReason::Address
        } else {
            BlankReason::Rejected
        })
    }
}

/// §5.4: a literal always-refused address or `localhost` (`BlockedAddress`), or a literal
/// unapproved LAN address (`LanNotApproved` with its `host:port`), before any fetch.
fn literal_refusal(url_key: &str, lan_hosts: &[String]) -> Option<FailedAttempt> {
    let url = crate::media::parse_link(url_key)?;
    let host = url.host_str()?;
    let blocked = Some(FailedAttempt {
        category: ErrorCategory::BlockedAddress,
        approval_host: None,
    });
    if address::is_localhost_name(host) {
        return blocked;
    }
    let ip = address::literal_ip(host)?;
    match address::classify(ip) {
        AddressClass::Refused => blocked,
        AddressClass::Lan => {
            let key = address::lan_key(host, url.port_or_known_default().unwrap_or(0));
            (!address::approved(lan_hosts, &key)).then_some(FailedAttempt {
                category: ErrorCategory::LanNotApproved,
                approval_host: Some(key),
            })
        }
        AddressClass::Public => None,
    }
}

fn refused_by_literal(url_key: &str, lan_hosts: &[String]) -> bool {
    literal_refusal(url_key, lan_hosts).is_some()
}

/// The delivery view (§3.1): the saved copy, else a blank for a refused address or rejected
/// bytes, else passthrough.
pub(super) struct View<'a> {
    pins: &'a BTreeMap<String, MediaPin>,
    runtime: &'a Runtime,
}

impl MediaView for View<'_> {
    fn failure_reason(&self, url_key: &str) -> Option<String> {
        self.runtime
            .attempt(url_key)
            .map(|a| wording::media::reason(a.category, a.approval_host.as_deref()))
    }
    fn resolve(&self, url_key: &str) -> MediaResolution {
        if let Some(pin) = self.runtime.saved_copy(self.pins, url_key) {
            return MediaResolution::Pinned(route_path(&pin.sha256, pin.media_type));
        }
        match self.runtime.blank_reason(url_key) {
            Some(reason) => MediaResolution::Blanked(reason),
            None => MediaResolution::Passthrough,
        }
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
        self.media
            .uses
            .iter()
            .map(|(url, fields)| {
                let ids: BTreeSet<_> = fields.iter().map(|(id, _)| *id).collect();
                (url.clone(), ids.into_iter().collect())
            })
            .collect()
    }

    fn media_state(&self, url: &str, saved: bool) -> MediaState {
        let attempt = self.media.attempt(url);
        if saved {
            if attempt.is_some() {
                MediaState::UnreachableUsingCopy
            } else {
                MediaState::Saved
            }
        } else if attempt.as_ref().is_some_and(|a| a.category.is_refusal()) {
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
        let pins = &self.show.document().media_pins;
        let mut media = vec![];
        let mut not_saved = 0;
        for (url, items) in links {
            let copy = self.media.saved_copy(pins, &url);
            let state = self.media_state(&url, copy.is_some());
            if state != MediaState::Saved && state != MediaState::UnreachableUsingCopy {
                not_saved += 1;
            }
            let attempt = self.media.attempt(&url);
            let approval_host = attempt
                .as_ref()
                .filter(|a| a.category == ErrorCategory::LanNotApproved)
                .map(|a| {
                    a.approval_host.clone().unwrap_or_else(|| {
                        // The typed URL's own host:port when no hop named another.
                        crate::media::parse_link(&url)
                            .and_then(|u| {
                                Some(address::lan_key(u.host_str()?, u.port_or_known_default()?))
                            })
                            .unwrap_or_default()
                    })
                });
            media.push(MediaEntry {
                state,
                category: attempt.as_ref().map(|a| a.category),
                copy: copy.map(MediaCopy::from),
                checked_at: self.media.checked_at.get(&url).copied(),
                previous: pins
                    .get(&url)
                    .and_then(|p| p.previous.as_ref())
                    .map(|p| MediaPrevious {
                        fetched_at: p.fetched_at,
                    }),
                approval_host,
                blanked: copy.is_none() && self.media.blank_reason(&url).is_some(),
                changed_at_open: self.media.changed_at_open.contains(&url),
                large: copy.is_some_and(|p| p.width > LARGE_SIDE || p.height > LARGE_SIDE),
                items,
                pin_limit: self.media.pin_limit.contains(&url),
                fields: self.media_field_uses(&url),
                url,
            });
        }
        MediaList { media, not_saved }
    }

    /// The Health count (§8): web images not saved for offline.
    pub(super) fn media_not_saved(&self) -> usize {
        self.media.not_saved
    }

    // ---- scheduling (§6) ----

    /// After every show change (§6.1): compare the links in image fields with the pins and the
    /// in-flight set; a new link is fetched 1 s after the last change to its field, and a newer
    /// value for the same field cancels the older pending fetch.
    pub(super) fn media_after_change(&mut self, change: &Change) {
        self.media_rebuild_links();
        for id in &change.removed_items {
            self.media.pending.retain(|(item, _), _| item != id);
        }
        self.media_schedule(&change.affected_items);
        self.media_note_refusals();
    }

    pub(super) fn media_schedule(&mut self, ids: &[Uuid]) {
        let now = Instant::now();
        let mut touched: Vec<(Uuid, String, Option<String>)> = vec![];
        for id in ids {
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
        let pins = &self.show.document().media_pins;
        for (id, key, url) in touched {
            match url {
                Some(url) if self.media.can_schedule(pins, &url) => {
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
            if current
                && self
                    .media
                    .can_schedule(&self.show.document().media_pins, &url)
            {
                self.media_enqueue(url, FetchKind::Pin);
            }
        }
    }

    /// Show open (§6.2): verify every pin (re-fetch a missing or mismatched file), fetch the
    /// unpinned links, revalidate the verified pins quietly, and one preflight summary.
    pub(super) fn media_open_pass(&mut self) {
        self.media_rebuild_links();
        self.media.pin_limit.clear();
        let links = self.linked_images();
        let pins = self.show.document().media_pins.clone();
        // A prior verification never authorizes a newly verified file after a mismatch.
        self.media.verified.clear();
        self.media_begin_pass(MediaTrigger::ShowOpen, links.keys().cloned().collect());
        for url in pins.keys() {
            self.media_enqueue(url.clone(), FetchKind::VerifyThenFetch);
        }
        for url in links.keys() {
            if !pins.contains_key(url) && !refused_by_literal(url, &self.media.lan_hosts) {
                self.media_enqueue(url.clone(), FetchKind::Pin);
            }
        }
        self.media_recount();
        self.media_note_refusals();
        self.media_finish_pass();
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
        let check_all = url.is_none();
        let targets: Vec<String> = match url {
            Some(url) => {
                let key = crate::media::link_key(&url).unwrap_or(url);
                if !links.contains_key(&key) {
                    return Err(PlayoutError::not_found(wording::media::ADDRESS_NOT_IN_SHOW));
                }
                vec![key]
            }
            None => links.keys().cloned().collect(),
        };
        if check_all {
            self.media_begin_pass(MediaTrigger::CheckAll, targets.iter().cloned().collect());
        }
        let mut queued = vec![];
        for url in targets {
            self.media.pin_limit.remove(&url);
            self.media.failed.remove(&url);
            if refused_by_literal(&url, &self.media.lan_hosts) {
                continue;
            }
            self.media_enqueue(url.clone(), FetchKind::Pin);
            queued.push(url);
        }
        self.media_recount();
        self.media_finish_pass();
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
            return Err(PlayoutError::not_found(wording::media::ADDRESS_NOT_IN_SHOW));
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
        self.media.changed_at_open.remove(&key);
        self.media_recount();
        self.emit_media(&key);
        self.publish_health();
        let entry = self
            .media_list_cached()
            .media
            .into_iter()
            .find(|e| e.url == key)
            .expect("the link is in the show");
        Ok(entry)
    }

    /// The settings list changed (§5): links refused for approval whose host is now approved are
    /// fetched again. A removed host is refused again on its next fetch; its saved copies stay
    /// in use and nothing on air changes (the view reads the copy first).
    pub(super) fn set_lan_hosts(&mut self, hosts: Vec<String>) {
        if self.media.lan_hosts == hosts {
            return;
        }
        let old = std::mem::replace(&mut self.media.lan_hosts, hosts);
        self.media_rebuild_links();
        let mut unblocked: BTreeSet<String> = self
            .media
            .failed
            .iter()
            .filter(|(url, a)| {
                a.category == ErrorCategory::LanNotApproved
                    && a.approval_host
                        .as_deref()
                        .is_none_or(|key| address::approved(&self.media.lan_hosts, key))
                    && !refused_by_literal(url, &self.media.lan_hosts)
            })
            .map(|(url, _)| url.clone())
            .collect();
        for url in self.media.uses.keys() {
            if !self.show.document().media_pins.contains_key(url)
                && refused_by_literal(url, &old)
                && !refused_by_literal(url, &self.media.lan_hosts)
            {
                unblocked.insert(url.clone());
            }
        }
        for url in unblocked {
            self.media.failed.remove(&url);
            if self.media.uses.contains_key(&url) {
                self.media_enqueue(url, FetchKind::Pin);
            }
        }
        for host in &self.media.lan_hosts {
            if !address::approved(&old, host) {
                self.health.event(
                    crate::health::EventTone::Ok,
                    wording::fill(
                        wording::media::APPROVAL_ADDED,
                        &[("host", &wording::media::display_host(host))],
                    ),
                );
            }
        }
        for host in &old {
            if !address::approved(&self.media.lan_hosts, host) {
                self.health.event(
                    crate::health::EventTone::Ok,
                    wording::fill(
                        wording::media::APPROVAL_REMOVED,
                        &[("host", &wording::media::display_host(host))],
                    ),
                );
            }
        }
        self.media_recount();
        self.publish_health();
    }

    fn media_enqueue(&mut self, url: String, kind: FetchKind) {
        self.media_pass_queued(&url);
        if self.media.in_flight.contains_key(&url)
            || self.media.queue.iter().any(|(u, _)| *u == url)
        {
            return;
        }
        self.media.queue.push_back((url.clone(), kind));
        self.media_start_fetches();
        self.media_recount();
        // Internal debounce/open/revalidation paths have no client action to invalidate
        // the list. Notify only on admission, after queue state and cached counts settle.
        self.emit(EventKind::Media, json!({"url": url}));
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
            let ticket = self.media.next_ticket;
            self.media.next_ticket = ticket.checked_add(1).expect("media fetch ticket exhausted");
            let task = self.media_spawn(&url, kind, ticket);
            self.media
                .in_flight
                .insert(url, InFlight { ticket, host, task });
        }
        deferred.append(&mut self.media.queue);
        self.media.queue = deferred;
    }

    fn media_spawn(&self, url: &str, kind: FetchKind, ticket: u64) -> tokio::task::JoinHandle<()> {
        let fetcher = self.media.fetcher.clone();
        let store = self.media.store.clone();
        let tx = self.tx.clone();
        let lan_hosts = self.media.lan_hosts.clone();
        let pin = self.show.document().media_pins.get(url).cloned();
        let parsed = crate::media::parse_link(url);
        let url = url.to_owned();
        tokio::spawn(async move {
            let result = fetch_task(fetcher, store, parsed, pin, kind, lan_hosts).await;
            let _ = tx
                .send(Msg::MediaDone {
                    url,
                    kind,
                    ticket,
                    result,
                })
                .await;
        })
    }

    /// A fetch task finished (§6): record the outcome, pin, notify, start the next fetch.
    pub(super) fn media_done(
        &mut self,
        url: String,
        kind: FetchKind,
        ticket: u64,
        result: FetchResult,
    ) {
        if self.media.in_flight.get(&url).map(|f| f.ticket) != Some(ticket) {
            tracing::debug!(url = %loggable(&url), "stale web image completion ignored");
            return;
        }
        self.media.in_flight.remove(&url);
        let verified = matches!(result, FetchResult::Verified);
        let failed = matches!(result, FetchResult::Failed(_) | FetchResult::StoreFailed);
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
                } else {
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
                    if changed && matches!(kind, FetchKind::VerifyThenFetch | FetchKind::Revalidate)
                    {
                        // §6.2 a/c: the show-open pass found a different image behind the link.
                        self.media.changed_at_open.insert(url.clone());
                    }
                    if width > LARGE_SIDE || height > LARGE_SIDE {
                        tracing::info!(url = %loggable(&url), width, height, "large web image saved");
                    }
                    if let Err(e) = self.store_pin(url.clone(), pin) {
                        // Past the 512 cap (§2.4): the link stays "not saved".
                        tracing::warn!(url = %loggable(&url), "copy not pinned: {}", e.message);
                        self.media.pin_limit.insert(url.clone());
                    }
                }
                self.emit_media(&url);
            }
            FetchResult::Failed(error) => {
                tracing::info!(url = %loggable(&url), category = %error.category, status = ?error.status, hops = error.hops, "web image fetch failed");
                // A verify that found the file missing and then failed to fetch keeps the pin
                // (nothing to show offline), and the state says why.
                self.media.failed.insert(
                    url.clone(),
                    FailedAttempt {
                        category: error.category,
                        approval_host: error.approval_host,
                    },
                );
                self.emit_media(&url);
            }
            FetchResult::StoreFailed => {
                tracing::error!(url = %loggable(&url), "web image could not be written to the store");
                self.media.failed.insert(
                    url.clone(),
                    FailedAttempt {
                        category: ErrorCategory::Unreachable,
                        approval_host: None,
                    },
                );
                self.emit_media(&url);
            }
        }
        self.media_start_fetches();
        self.media_recount();
        self.media_note_refusals();
        self.media_pass_done(&url, verified, failed);
        self.media_finish_pass();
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
            approval_host: None,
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
            let (media_type, body) = (fetched.media_type, Arc::new(fetched.bytes));
            // A few attempts: a sibling fetch of the same bytes, the media route or the open
            // pass's verify may hold the destination open for an instant (Windows refuses to
            // replace an open file); the store accepts a lost race, the retry covers the rest.
            let mut last_error = None;
            for attempt in 0..4u32 {
                if attempt > 0 {
                    tokio::time::sleep(Duration::from_millis(25 * u64::from(attempt))).await;
                }
                let (store, body) = (store.clone(), body.clone());
                match tokio::task::spawn_blocking(move || store.write(&body, media_type)).await {
                    Ok(Ok(sha256)) => {
                        return FetchResult::Stored {
                            sha256,
                            media_type,
                            bytes,
                            width: fetched.width,
                            height: fetched.height,
                            etag: fetched.etag,
                            last_modified: fetched.last_modified,
                        };
                    }
                    Ok(Err(e)) => last_error = Some(e.to_string()),
                    Err(e) => last_error = Some(e.to_string()),
                }
            }
            tracing::error!(
                error = %last_error.unwrap_or_default(),
                "web image could not be written to the store after four attempts"
            );
            FetchResult::StoreFailed
        }
        Err(error) => FetchResult::Failed(error),
    }
}
