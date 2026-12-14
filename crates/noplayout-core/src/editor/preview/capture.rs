//! Serialized capture transactions and bounded private PNG retention.
use super::*;
pub(super) mod actor;
mod transaction;
use crate::designed::api::{CaptureResult, PreviewCommand, PreviewIdentity};
use axum::body::Bytes;
use std::collections::VecDeque;

const MAX_ARTIFACTS: usize = 4;
const MAX_ARTIFACT_BYTES: usize = 64 * 1024 * 1024;
const ARTIFACT_TTL: Duration = Duration::from_secs(300);
#[derive(Default)]
pub(super) struct Artifacts(VecDeque<(String, Bytes, Instant)>);
impl Artifacts {
    pub(super) fn prune(&mut self, now: Instant) {
        self.0
            .retain(|(_, _, at)| now.saturating_duration_since(*at) < ARTIFACT_TTL);
    }
    fn insert(&mut self, id: String, bytes: Bytes, now: Instant) {
        self.prune(now);
        if bytes.len() > MAX_ARTIFACT_BYTES {
            return;
        }
        while self.0.len() >= MAX_ARTIFACTS
            || self.0.iter().map(|(_, b, _)| b.len()).sum::<usize>() + bytes.len()
                > MAX_ARTIFACT_BYTES
        {
            self.0.pop_front();
        }
        self.0.push_back((id, bytes, now));
    }
    pub(super) fn get(&mut self, id: &str, now: Instant) -> Option<Bytes> {
        self.prune(now);
        self.0
            .iter()
            .find(|(key, _, _)| key == id)
            .map(|(_, b, _)| b.clone())
    }
    #[cfg(test)]
    fn len(&self) -> usize {
        self.0.len()
    }
}
fn verify_png(bytes: &[u8], hash: &str, width: u32, height: u32) -> Result<(), PreviewError> {
    if bytes.len() > MAX_ARTIFACT_BYTES
        || crate::editor::package::png_dimensions(bytes) != Some((width, height))
        || crate::editor::fonts::sha256(bytes) != hash
    {
        return Err(PreviewError::Invalid);
    }
    Ok(())
}
fn restoration_supported(paused: bool) -> Result<(), PreviewError> {
    // Refuse playing before mutation until the private resume call site in transaction.rs
    // is integrated. Never approximate restoration by restarting a segment.
    if paused {
        Ok(())
    } else {
        Err(PreviewError::Unavailable)
    }
}

#[derive(Clone)]
pub(super) struct Snapshot {
    identity: PreviewIdentity,
    hash: String,
    source_kind: PreviewSourceKind,
    raster: Raster,
    live: Live,
    draft: Option<crate::editor::drafts::Inventory>,
    data: serde_json::Value,
    hidden: Vec<String>,
}
pub(super) struct NativeReceipt {
    frame: noplayout_proto::EditorPaint,
    bytes: Bytes,
    hash: String,
}
impl NativeReceipt {
    fn check_pose(&self, segment: &str, time_ms: f64) -> Result<(), PreviewError> {
        if self.frame.segment_id != segment || f64::from_bits(self.frame.time_ms_bits) != time_ms {
            return Err(PreviewError::Stale);
        }
        Ok(())
    }
}
pub(super) enum Message {
    Begin(
        String,
        Option<PreviewCommand>,
        oneshot::Sender<Result<Option<Snapshot>, PreviewError>>,
    ),
    Control(
        String,
        control::Request,
        oneshot::Sender<Result<PreviewStatus, PreviewError>>,
    ),
    Start(
        String,
        PreviewStart,
        oneshot::Sender<Result<PreviewStatus, PreviewError>>,
    ),
    Swap(
        String,
        crate::editor::drafts::Inventory,
        oneshot::Sender<Result<PreviewStatus, PreviewError>>,
    ),
    Native(String, oneshot::Sender<Result<NativeReceipt, PreviewError>>),
    End(
        String,
        Option<PreviewIdentity>,
        oneshot::Sender<Result<(), PreviewError>>,
    ),
    Abort(String),
    Store(String, Bytes, oneshot::Sender<()>),
    Asset(String, oneshot::Sender<Option<Bytes>>),
}

impl PreviewHandle {
    pub async fn capture(&self, command: PreviewCommand) -> Result<CaptureResult, PreviewError> {
        let p = self.clone();
        tokio::spawn(async move { p.capture_transaction(command).await })
            .await
            .map_err(|_| PreviewError::Unavailable)?
    }
    pub async fn thumbnail(
        &self,
        draft: crate::editor::drafts::Inventory,
    ) -> Result<Vec<u8>, PreviewError> {
        let p = self.clone();
        tokio::spawn(async move { p.thumbnail_transaction(draft).await })
            .await
            .map_err(|_| PreviewError::Unavailable)?
    }
    pub async fn capture_asset(&self, id: String) -> Option<Bytes> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Msg::Capture(Message::Asset(id, tx)))
            .await
            .ok()?;
        rx.await.ok().flatten()
    }
    async fn capture_ask<T>(
        &self,
        make: impl FnOnce(oneshot::Sender<Result<T, PreviewError>>) -> Message,
    ) -> Result<T, PreviewError> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Msg::Capture(make(tx)))
            .await
            .map_err(|_| PreviewError::Unavailable)?;
        rx.await.map_err(|_| PreviewError::Unavailable)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::testing::solid_png;
    #[test]
    fn artifact_cache_is_bounded_expires_and_never_uses_caller_paths() {
        let mut cache = Artifacts::default();
        let png = axum::body::Bytes::from(solid_png(16, 16, [1, 2, 3]));
        let now = Instant::now();
        for n in 0..20 {
            cache.insert(format!("id{n}"), png.clone(), now);
        }
        assert_eq!(cache.len(), MAX_ARTIFACTS);
        assert!(cache.get("id0", now).is_none());
        assert_eq!(cache.get("id19", now).unwrap(), png);
        assert!(cache.get("../id19", now).is_none());
        assert!(cache.get("id19", now + ARTIFACT_TTL).is_none());
        cache.insert(
            "large".into(),
            axum::body::Bytes::from(vec![0; MAX_ARTIFACT_BYTES + 1]),
            now,
        );
        assert!(cache.get("large", now).is_none());
    }
    #[test]
    fn artifact_cache_enforces_total_bytes_even_below_the_entry_limit() {
        let mut cache = Artifacts::default();
        let half = Bytes::from(vec![0; MAX_ARTIFACT_BYTES / 2]);
        let now = Instant::now();
        cache.insert("first".into(), half.clone(), now);
        cache.insert("second".into(), half, now);
        assert_eq!(cache.len(), 2);
        assert!(
            cache.get("first", now).is_some(),
            "the exact byte limit is allowed"
        );
        cache.insert("third".into(), Bytes::from_static(&[0]), now);
        assert_eq!(
            cache.len(),
            2,
            "byte admission evicts before reaching four entries"
        );
        assert!(cache.get("first", now).is_none(), "oldest entry is evicted");
        assert!(cache.get("second", now).is_some());
        assert!(cache.get("third", now).is_some());
    }
    #[test]
    fn playing_restoration_is_refused_before_any_capture_mutation_until_cr1() {
        assert_eq!(restoration_supported(false), Err(PreviewError::Unavailable));
        assert_eq!(restoration_supported(true), Ok(()));
    }
    #[test]
    fn native_png_verification_rejects_wrong_hash_raster_and_empty_bytes() {
        let png = solid_png(16, 16, [1, 2, 3]);
        let hash = crate::editor::fonts::sha256(&png);
        assert!(verify_png(&png, &hash, 16, 16).is_ok());
        assert!(verify_png(&png, &"0".repeat(64), 16, 16).is_err());
        assert!(verify_png(&png, &hash, 32, 16).is_err());
        assert!(verify_png(&[], &hash, 16, 16).is_err());
    }

    #[test]
    fn requested_pose_is_checked_not_just_the_latest_lease_pose() {
        let receipt = NativeReceipt {
            frame: noplayout_proto::EditorPaint {
                frame_seq: 9,
                document_hash: "a".repeat(64),
                draft_hash: "b".repeat(64),
                segment_id: "in".into(),
                time_ms_bits: 0f64.to_bits(),
                paused: true,
                looping: false,
                width: 1920,
                height: 1080,
            },
            bytes: Bytes::new(),
            hash: String::new(),
        };
        assert_eq!(receipt.check_pose("in", 500.0), Err(PreviewError::Stale));
        assert_eq!(receipt.check_pose("out", 0.0), Err(PreviewError::Stale));
        assert_eq!(receipt.check_pose("in", 0.0), Ok(()));
    }
}
