//! Transient loads and load-incarnation validation. Never blocks the actor serving assets.
use super::*;
use crate::designed::api::PreviewIdentity;
use crate::editor::session::wire::{CommandKind, EditorCommand};
use crate::hostbus::wire::Method;

pub(super) struct Loaded {
    pub identity: PreviewIdentity,
    pub draft: super::super::drafts::Inventory,
    pub generation: u64,
    pub load_id: Option<String>,
    pub command_seq: u64,
    pub prior: Option<(String, u64)>,
    pub data: serde_json::Value,
    pub hidden: Vec<String>,
    last_seq: u64,
}
impl Loaded {
    pub fn new(
        identity: PreviewIdentity,
        draft: super::super::drafts::Inventory,
        generation: u64,
    ) -> Self {
        Self {
            identity,
            draft,
            generation,
            load_id: None,
            command_seq: 1,
            prior: None,
            data: serde_json::json!({}),
            hidden: Vec::new(),
            last_seq: 0,
        }
    }
    pub fn instance(&self) -> String {
        format!("editor-{}", self.generation)
    }
    pub fn accept(
        &mut self,
        frame: &noplayout_proto::EditorPaint,
        origin: &str,
        command_seq: u64,
    ) -> Option<Live> {
        let doc = self.draft.document();
        let time = f64::from_bits(frame.time_ms_bits);
        if self.load_id.as_deref() != Some(origin)
            || command_seq != self.command_seq
            || frame.frame_seq <= self.last_seq
            || frame.draft_hash != self.draft.hash()
            || frame.document_hash != self.draft.document_hash()
            || (frame.width, frame.height) != (doc.raster.width, doc.raster.height)
            || !time.is_finite()
            || time < 0.0
            || !doc
                .segments
                .iter()
                .any(|s| s.id == frame.segment_id && time <= s.duration_ms)
        {
            return None;
        }
        self.last_seq = frame.frame_seq;
        Some(Live {
            draft_hash: frame.draft_hash.clone(),
            segment_id: Some(frame.segment_id.clone()),
            time_ms: time,
            paused: frame.paused,
            looping: frame.looping,
            frame_seq: frame.frame_seq,
        })
    }
}

impl Actor {
    pub(super) fn load_draft(
        &mut self,
        identity: PreviewIdentity,
        draft: super::super::drafts::Inventory,
    ) -> Result<PreviewStatus, PreviewError> {
        if !self.lease_active(Instant::now())
            || self
                .lease
                .as_ref()
                .is_none_or(|l| l.id != identity.lease_id)
        {
            return Err(PreviewError::LeaseGone);
        }
        if !self.admission() {
            return Err(PreviewError::Unavailable);
        }
        let lease = self.lease.as_mut().expect("checked");
        if lease.source_kind != PreviewSourceKind::Designed
            || lease.document_id != draft.document().id
            || lease.raster != draft.document().raster
            || identity.request_id.is_empty()
            || identity.request_id.len() > 256
            || identity.document_revision > 9_007_199_254_740_991
            || identity.edit_sequence > 9_007_199_254_740_991
        {
            return Err(PreviewError::Invalid);
        }
        if identity.document_revision != lease.document_revision
            || identity.edit_sequence < lease.edit_sequence
            || lease.loaded.is_some() && identity.edit_sequence <= lease.edit_sequence
        {
            return Err(PreviewError::Stale);
        }
        let generation = lease.loaded.as_ref().map_or(1, |l| l.generation + 1);
        let prior = lease.loaded.as_ref().map(|l| (l.instance(), l.generation));
        let mut loaded = Loaded::new(identity.clone(), draft.clone(), generation);
        loaded.prior = prior;
        lease.draft_hash = Some(draft.hash().to_owned());
        lease.draft = Some(draft);
        lease.loaded = Some(loaded);
        lease.request_id = identity.request_id;
        lease.edit_sequence = identity.edit_sequence;
        lease.phase = Phase::Starting;
        if let Some(job) = self.loading.take() {
            job.abort();
        }
        self.controls.cancel(PreviewError::Stale);
        self.publish_identity();
        self.announce();
        Ok(self.status(self.lease.as_ref().expect("checked")))
    }

    pub(super) fn drive_load(&mut self) {
        if self.tree.is_none()
            || self.loading.is_some()
            || self.cap_sent.unwrap_or(0) == 0
            || !self.admission()
            || !self.lease_active(Instant::now())
        {
            return;
        }
        let Some(lease) = &mut self.lease else { return };
        if self
            .sessions
            .info(&lease.id)
            .is_none_or(|i| !i.page_connected)
        {
            return;
        }
        let Some(loaded) = &mut lease.loaded else {
            return;
        };
        if loaded.load_id.is_some() {
            return;
        }
        if let Some((instance, generation)) = loaded.prior.take() {
            // Host actions remain ordered. Disposal removes the older source before the new
            // load; no private asset callback has to wait for this actor to finish an await.
            let _ = self.sessions.begin_action(
                &lease.id,
                &instance,
                generation,
                Method::Dispose,
                serde_json::json!({}),
            );
        }
        let instance = loaded.instance();
        let generation = loaded.generation;
        let raster = &lease.raster;
        let params = serde_json::json!({"graphicUrl": format!("http://127.0.0.1:{}/editor/drafts/{}/{}/manifest.ograf.json", self.config.port, lease.id, loaded.draft.hash()),
            "layer": 1, "data": {}, "renderCharacteristics": {"resolution": {"width":raster.width,"height":raster.height},
            "frameRate": f64::from(raster.frame_rate.numerator) / f64::from(raster.frame_rate.denominator)}});
        let Ok((stamp, reply)) =
            self.sessions
                .begin_action(&lease.id, &instance, generation, Method::Load, params)
        else {
            return;
        };
        loaded.load_id = Some(format!("{}/{}", stamp.mono.run, stamp.mono.us));
        let bus = self.sessions.clone();
        let session = lease.id.clone();
        let segment = loaded.draft.document().segments[0].id.clone();
        self.loading = Some(tokio::spawn(async move {
            let result = bus
                .finish_action(&session, reply)
                .await
                .map_err(|e| e.to_string())?;
            if !result.ok() {
                return Err("editor page refused the transient Load".into());
            }
            let result = bus
                .command(
                    &session,
                    EditorCommand {
                        instance_id: instance,
                        generation,
                        request_id: crate::new_token(),
                        kind: CommandKind::Seek {
                            segment_id: segment,
                            time_ms: 0.0,
                        },
                    },
                )
                .await
                .map_err(|e| e.to_string())?;
            if result.status_code != 200 || !result.painted {
                return Err("editor page refused the initial seek".into());
            }
            Ok(())
        }));
    }
}
