//! Coded actions share only the private editor session and bounded paint transport.
use super::*;
use crate::designed::api::{CodedPlayTarget, PreviewCommand, PreviewIdentity};
use crate::hostbus::wire::Method;
use serde_json::json;

type Reply = oneshot::Sender<Result<PreviewStatus, PreviewError>>;
#[derive(Default)]
struct Completion {
    acknowledged: bool,
    paint: Option<Live>,
    deadline: Option<Instant>,
}
impl Completion {
    fn begin(&mut self) {
        *self = Self {
            deadline: Some(Instant::now() + crate::editor::session::COMMAND_TIMEOUT),
            ..Self::default()
        };
    }
    fn finish(&mut self) -> Option<Live> {
        if !self.acknowledged {
            return None;
        }
        let paint = self.paint.take()?;
        self.deadline = None;
        Some(paint)
    }
}
pub(in super::super) struct Loaded {
    pub(in super::super) draft: CodedDraft,
    pub(in super::super) identity: PreviewIdentity,
    generation: u64,
    load_id: Option<String>,
    command_seq: u64,
    last_seq: u64,
    label: String,
    prior: Option<(String, u64)>,
    completion: Completion,
    reply: Option<Reply>,
}
impl Loaded {
    pub(in super::super) fn binding(&self) -> Option<(String, u64, String)> {
        Some((
            self.load_id.clone()?,
            self.command_seq,
            self.draft.version.clone(),
        ))
    }
    pub(in super::super) fn deadline(&self) -> Option<Instant> {
        self.completion.deadline
    }
    fn instance(&self) -> String {
        format!("editor-coded-{}", self.generation)
    }
    pub(in super::super) fn accept(
        &mut self,
        frame: &noplayout_proto::EditorPaint,
        load_id: &str,
        command_seq: u64,
        raster: &Raster,
    ) -> Option<Live> {
        let time = f64::from_bits(frame.time_ms_bits);
        if self.load_id.as_deref() != Some(load_id)
            || command_seq != self.command_seq
            || frame.frame_seq <= self.last_seq
            || frame.draft_hash != self.draft.hash
            || frame.document_hash != self.draft.version
            || frame.width != raster.width
            || frame.height != raster.height
            || frame.segment_id != self.label
            || !time.is_finite()
            || time < 0.0
            || frame.looping
        {
            return None;
        }
        self.last_seq = frame.frame_seq;
        Some(Live {
            frame_seq: frame.frame_seq,
            draft_hash: frame.draft_hash.clone(),
            segment_id: Some(frame.segment_id.clone()),
            time_ms: time,
            paused: frame.paused,
            looping: false,
        })
    }
}
impl Actor {
    pub(in super::super) fn load_coded(
        &mut self,
        identity: PreviewIdentity,
        draft: CodedDraft,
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
        if lease.source_kind != PreviewSourceKind::Coded
            || lease.document_id != draft.id
            || lease.graphic_version.as_deref() != Some(&draft.version)
            || identity.request_id.is_empty()
            || identity.request_id.len() > 256
            || identity.edit_sequence > 9_007_199_254_740_991
        {
            return Err(PreviewError::Invalid);
        }
        if draft.revision != identity.document_revision
            || identity.document_revision != lease.document_revision
            || identity.edit_sequence < lease.edit_sequence
            || lease.coded.is_some() && identity.edit_sequence <= lease.edit_sequence
        {
            return Err(PreviewError::Stale);
        }
        if let Some(job) = self.loading.take() {
            job.abort();
        }
        let generation = lease.coded.as_ref().map_or(1, |l| l.generation + 1);
        let prior = lease.coded.as_ref().map(|l| (l.instance(), l.generation));
        if let Some(old) = &mut lease.coded
            && let Some(reply) = old.reply.take()
        {
            let _ = reply.send(Err(PreviewError::Stale));
        }
        lease.draft_hash = Some(draft.hash.clone());
        lease.request_id = identity.request_id.clone();
        lease.edit_sequence = identity.edit_sequence;
        lease.phase = Phase::Starting;
        lease.coded = Some(Loaded {
            draft,
            identity,
            generation,
            load_id: None,
            command_seq: 0,
            last_seq: 0,
            label: "loaded".into(),
            prior,
            completion: Completion::default(),
            reply: None,
        });
        self.publish_identity();
        self.announce();
        Ok(self.status(self.lease.as_ref().expect("checked")))
    }
    pub(in super::super) fn drive_coded_load(&mut self) {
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
            .is_none_or(|s| !s.page_connected)
        {
            return;
        }
        let Some(loaded) = &mut lease.coded else {
            return;
        };
        if loaded.load_id.is_some() {
            return;
        }
        if let Some((instance, generation)) = loaded.prior.take() {
            let _ = self.sessions.begin_action(
                &lease.id,
                &instance,
                generation,
                Method::Dispose,
                json!({}),
            );
        }
        let params = json!({"graphicUrl": format!("http://127.0.0.1:{}/editor/drafts/{}/{}/manifest.ograf.json",self.config.port,lease.id,loaded.draft.hash),"layer":1,"data":loaded.draft.data,"renderCharacteristics":{"resolution":{"width":lease.raster.width,"height":lease.raster.height},"frameRate":f64::from(lease.raster.frame_rate.numerator)/f64::from(lease.raster.frame_rate.denominator)}});
        let Ok((stamp, reply)) = self.sessions.begin_action(
            &lease.id,
            &loaded.instance(),
            loaded.generation,
            Method::Load,
            params,
        ) else {
            return;
        };
        loaded.load_id = Some(format!("{}/{}", stamp.mono.run, stamp.mono.us));
        loaded.completion.begin();
        let bus = self.sessions.clone();
        let session = lease.id.clone();
        self.loading = Some(tokio::spawn(async move {
            let result = bus
                .finish_action(&session, reply)
                .await
                .map_err(|e| e.to_string())?;
            if result.ok() {
                Ok(())
            } else {
                Err("coded editor Load refused".into())
            }
        }));
    }
    pub(in super::super) fn play_coded(&mut self, command: PreviewCommand, reply: Reply) {
        match self.begin_coded_play(command) {
            Ok(()) => {
                self.lease
                    .as_mut()
                    .expect("checked")
                    .coded
                    .as_mut()
                    .expect("checked")
                    .reply = Some(reply)
            }
            Err(e) => {
                let _ = reply.send(Err(e));
            }
        }
    }
    fn begin_coded_play(&mut self, command: PreviewCommand) -> Result<(), PreviewError> {
        let PreviewCommand::PlayCoded {
            lease_id,
            document_revision,
            request_id,
            edit_sequence,
            draft_hash,
            target,
        } = command
        else {
            return Err(PreviewError::Invalid);
        };
        if !self.lease_active(Instant::now())
            || self.lease.as_ref().is_none_or(|l| l.id != lease_id)
        {
            return Err(PreviewError::LeaseGone);
        }
        let lease = self.lease.as_mut().expect("checked");
        let loaded = lease.coded.as_mut().ok_or(PreviewError::Invalid)?;
        if self.loading.is_some()
            || loaded.reply.is_some()
            || !matches!(lease.phase, Phase::Running(_))
            || self.cap_sent.unwrap_or(0) == 0
        {
            return Err(PreviewError::Unavailable);
        }
        if document_revision != loaded.identity.document_revision
            || edit_sequence != loaded.identity.edit_sequence
            || draft_hash != loaded.draft.hash
        {
            return Err(PreviewError::Stale);
        }
        if request_id.is_empty() || request_id.len() > 256 {
            return Err(PreviewError::Invalid);
        }
        let (method, params, label) = match target {
            CodedPlayTarget::In {} => (Method::PlayAction, json!({"goto":0}), "in".into()),
            CodedPlayTarget::Step { step }
                if loaded.draft.steps == -1 || i64::from(step.get()) < loaded.draft.steps =>
            {
                (
                    Method::PlayAction,
                    json!({"goto":step.get()}),
                    format!("step:{}", step.get()),
                )
            }
            CodedPlayTarget::Out {} => (Method::StopAction, json!({}), "out".into()),
            _ => return Err(PreviewError::Invalid),
        };
        let (_, response) = self
            .sessions
            .begin_action(
                &lease.id,
                &loaded.instance(),
                loaded.generation,
                method,
                params,
            )
            .map_err(|_| PreviewError::Unavailable)?;
        loaded.identity.request_id = request_id.clone();
        lease.request_id = request_id;
        loaded.command_seq += 1;
        loaded.label = label;
        loaded.completion.begin();
        lease.phase = Phase::Starting;
        let bus = self.sessions.clone();
        let session = lease.id.clone();
        self.loading = Some(tokio::spawn(async move {
            let result = bus
                .finish_action(&session, response)
                .await
                .map_err(|e| e.to_string())?;
            if result.ok() {
                Ok(())
            } else {
                Err("coded editor action refused".into())
            }
        }));
        self.publish_identity();
        self.announce();
        Ok(())
    }
    pub(in super::super) fn coded_acknowledged(&mut self) {
        if let Some(loaded) = self.lease.as_mut().and_then(|l| l.coded.as_mut()) {
            loaded.completion.acknowledged = true;
        }
        self.finish_coded();
    }
    pub(in super::super) fn coded_paint(&mut self, live: Live) {
        if let Some(loaded) = self.lease.as_mut().and_then(|l| l.coded.as_mut()) {
            loaded.completion.paint = Some(live);
        }
        self.finish_coded();
    }
    fn finish_coded(&mut self) {
        let Some(lease) = &mut self.lease else { return };
        let Some(loaded) = &mut lease.coded else {
            return;
        };
        let Some(paint) = loaded.completion.finish() else {
            return;
        };
        let reply = loaded.reply.take();
        lease.phase = Phase::Running(paint);
        self.publish_identity();
        self.announce();
        if let Some(reply) = reply {
            let _ = reply.send(Ok(self.status(self.lease.as_ref().expect("checked"))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paint() -> Live {
        Live {
            frame_seq: 1,
            draft_hash: "a".repeat(64),
            segment_id: Some("in".into()),
            time_ms: 0.0,
            paused: false,
            looping: false,
        }
    }
    #[test]
    fn coded_completion_requires_both_ack_and_own_paint_and_keeps_a_deadline_until_then() {
        for paint_first in [false, true] {
            let mut c = Completion::default();
            assert!(c.deadline.is_none());
            c.begin();
            assert!(c.deadline.is_some());
            if paint_first {
                c.paint = Some(paint());
            } else {
                c.acknowledged = true;
            }
            assert!(c.finish().is_none());
            assert!(c.deadline.is_some());
            if paint_first {
                c.acknowledged = true;
            } else {
                c.paint = Some(paint());
            }
            assert_eq!(c.finish().unwrap().frame_seq, 1);
            assert!(c.deadline.is_none());
        }
    }
}
