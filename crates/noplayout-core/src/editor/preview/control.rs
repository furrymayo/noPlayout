//! Bounded editor-only command coordination; acknowledgements are not paint identities.
use super::*;
use crate::designed::api::{PreviewCommand, PreviewIdentity};
use crate::editor::session::{
    self,
    wire::{CommandKind, EditorCommand, EditorCommandResult},
};

type Reply = oneshot::Sender<Result<PreviewStatus, PreviewError>>;
type ResultJob = tokio::task::JoinHandle<Result<EditorCommandResult, session::SessionError>>;

pub(super) struct Request {
    identity: PreviewIdentity,
    hash: String,
    kind: CommandKind,
}
impl Request {
    /// Capture rollback only. Resume is private, not an additive public PreviewCommand.
    pub(super) fn resume(mut identity: PreviewIdentity, hash: String) -> Self {
        identity.request_id = crate::new_token();
        Self {
            identity,
            hash,
            kind: CommandKind::Resume,
        }
    }

    #[cfg(test)]
    pub(super) fn kind(&self) -> &CommandKind {
        &self.kind
    }

    pub fn parse(command: PreviewCommand) -> Result<Self, PreviewError> {
        use PreviewCommand as C;
        let (lease_id, document_revision, request_id, edit_sequence, hash) = match &command {
            C::Seek {
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash,
                ..
            }
            | C::Play {
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash,
                ..
            }
            | C::Pause {
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash,
            }
            | C::Loop {
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash,
                ..
            }
            | C::SetData {
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash,
                ..
            }
            | C::SetPresentation {
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
                draft_hash,
                ..
            } => (
                lease_id.clone(),
                *document_revision,
                request_id.clone(),
                *edit_sequence,
                draft_hash.clone(),
            ),
            _ => return Err(PreviewError::Invalid),
        };
        let kind = match command {
            C::Seek {
                segment_id,
                time_ms,
                ..
            } => CommandKind::Seek {
                segment_id,
                time_ms,
            },
            C::Play { segment_id, .. } => CommandKind::Play { segment_id },
            C::Pause { .. } => CommandKind::Pause,
            C::Loop { enabled, .. } => CommandKind::Loop { enabled },
            C::SetData { data, .. } => CommandKind::SetData {
                data: serde_json::to_value(data).map_err(|_| PreviewError::Invalid)?,
            },
            C::SetPresentation {
                hidden_element_ids, ..
            } => CommandKind::SetPresentation {
                lease_id: lease_id.clone(),
                document_revision,
                edit_sequence,
                draft_hash: hash.clone(),
                hidden_element_ids,
            },
            _ => unreachable!("matched above"),
        };
        Ok(Self {
            identity: PreviewIdentity {
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
            },
            hash,
            kind,
        })
    }
    fn validate(&self, loaded: &load::Loaded) -> Result<(), PreviewError> {
        if self.identity.request_id.is_empty()
            || self.identity.request_id.len() > 256
            || self.identity.edit_sequence > 9_007_199_254_740_991
            || self.identity.document_revision > 9_007_199_254_740_991
        {
            return Err(PreviewError::Invalid);
        }
        if self.identity.lease_id != loaded.identity.lease_id
            || self.identity.document_revision != loaded.identity.document_revision
            || self.identity.edit_sequence != loaded.identity.edit_sequence
            || self.hash != loaded.draft.hash()
        {
            return Err(PreviewError::Stale);
        }
        validate_kind(loaded, &self.kind)
    }
    fn group(&self) -> u8 {
        match self.kind {
            CommandKind::Seek { .. } => 0,
            CommandKind::SetData { .. } => 1,
            CommandKind::Play { .. } | CommandKind::Pause | CommandKind::Resume => 2,
            CommandKind::Loop { .. } => 3,
            CommandKind::SetPresentation { .. } => 4,
        }
    }
}

fn validate_kind(loaded: &load::Loaded, kind: &CommandKind) -> Result<(), PreviewError> {
    let doc = loaded.draft.document();
    let invalid = || PreviewError::Invalid;
    match kind {
        CommandKind::Seek {
            segment_id,
            time_ms,
        } => {
            let segment = doc
                .segments
                .iter()
                .find(|s| s.id == *segment_id)
                .ok_or_else(invalid)?;
            if !time_ms.is_finite() || *time_ms < 0.0 || *time_ms > segment.duration_ms {
                return Err(invalid());
            }
        }
        CommandKind::Play { segment_id } => {
            if !doc.segments.iter().any(|s| s.id == *segment_id) {
                return Err(invalid());
            }
        }
        CommandKind::SetPresentation {
            hidden_element_ids, ..
        } => {
            let mut seen = std::collections::BTreeSet::new();
            if hidden_element_ids.len() > doc.elements.len()
                || hidden_element_ids
                    .iter()
                    .any(|id| !seen.insert(id) || !doc.elements.iter().any(|e| e.id() == id))
            {
                return Err(invalid());
            }
        }
        CommandKind::SetData { data } => {
            // Reuse the frozen document's default-value rules (including image membership,
            // choices and list items) instead of inventing a second field validator.
            let mut candidate = serde_json::to_value(doc).map_err(|_| invalid())?;
            let fields = candidate["fields"].as_array_mut().ok_or_else(invalid)?;
            for (key, value) in data.as_object().ok_or_else(invalid)? {
                let field = fields
                    .iter_mut()
                    .find(|f| f["id"] == *key)
                    .ok_or_else(invalid)?;
                field["default"] = value.clone();
            }
            let bytes = serde_json::to_vec(&candidate).map_err(|_| invalid())?;
            crate::designed::parse_document(&bytes).map_err(|_| invalid())?;
        }
        CommandKind::Pause | CommandKind::Loop { .. } | CommandKind::Resume => {}
    }
    Ok(())
}

struct Queued {
    request: Request,
    reply: Reply,
}
struct Active {
    queued: Queued,
    prior_identity: PreviewIdentity,
    prior_live: Live,
    job: Option<ResultJob>,
    deadline: Instant,
    acknowledged: bool,
    paint: Option<Live>,
}
#[derive(Default)]
pub(super) struct Controls {
    pending: Vec<Queued>,
    active: Option<Active>,
}
impl Controls {
    pub(super) fn idle(&self) -> bool {
        self.active.is_none() && self.pending.is_empty()
    }
    fn enqueue(&mut self, queued: Queued) {
        if queued.reply.is_closed() {
            return;
        }
        self.pending.retain(|p| !p.reply.is_closed());
        if let Some(index) = self
            .pending
            .iter()
            .position(|p| p.request.group() == queued.request.group())
        {
            let old = self.pending.remove(index);
            let _ = old.reply.send(Err(PreviewError::Stale));
        }
        self.pending.push(queued);
    }
    pub fn cancel(&mut self, error: PreviewError) {
        if let Some(active) = self.active.take() {
            if let Some(job) = active.job {
                job.abort();
            }
            let _ = active.queued.reply.send(Err(error.clone()));
        }
        for queued in self.pending.drain(..) {
            let _ = queued.reply.send(Err(error.clone()));
        }
    }
    pub async fn result(
        &mut self,
    ) -> Result<Result<EditorCommandResult, session::SessionError>, tokio::task::JoinError> {
        match self.active.as_mut().and_then(|a| a.job.as_mut()) {
            Some(job) => job.await,
            None => std::future::pending().await,
        }
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.active.as_ref().map(|a| a.deadline)
    }
}

impl Actor {
    pub(super) fn queue_control(&mut self, request: Request, reply: Reply) {
        let check = if !self.lease_active(Instant::now())
            || self
                .lease
                .as_ref()
                .is_none_or(|l| l.id != request.identity.lease_id)
        {
            Err(PreviewError::LeaseGone)
        } else if self
            .lease
            .as_ref()
            .is_none_or(|l| l.source_kind != PreviewSourceKind::Designed)
        {
            Err(PreviewError::Invalid)
        } else {
            self.lease
                .as_ref()
                .and_then(|l| l.loaded.as_ref())
                .ok_or(PreviewError::Unavailable)
                .and_then(|l| request.validate(l))
        };
        if let Err(error) = check {
            let _ = reply.send(Err(error));
            return;
        }
        self.controls.enqueue(Queued { request, reply });
    }
    pub(super) fn drive_controls(&mut self) {
        if self.controls.active.is_some()
            || self.loading.is_some()
            || self.controls.pending.is_empty()
            || self.cap_sent.unwrap_or(0) == 0
            || !self.lease_active(Instant::now())
        {
            return;
        }
        let Some(lease) = &mut self.lease else { return };
        let Some(live) = lease.phase.live().cloned() else {
            return;
        };
        let Some(loaded) = &mut lease.loaded else {
            return;
        };
        let queued = self.controls.pending.remove(0);
        if queued.reply.is_closed() {
            return;
        }
        if let Err(error) = queued.request.validate(loaded) {
            let _ = queued.reply.send(Err(error));
            return;
        }
        let prior_identity = loaded.identity.clone();
        loaded.command_seq += 1;
        loaded.identity = queued.request.identity.clone();
        lease.request_id = loaded.identity.request_id.clone();
        lease.phase = Phase::Starting;
        let command = EditorCommand {
            instance_id: loaded.instance(),
            generation: loaded.generation,
            request_id: crate::new_token(),
            kind: queued.request.kind.clone(),
        };
        let bus = self.sessions.clone();
        let session = lease.id.clone();
        let job = tokio::spawn(async move { bus.command(&session, command).await });
        self.controls.active = Some(Active {
            queued,
            prior_identity,
            prior_live: live,
            job: Some(job),
            deadline: Instant::now() + session::COMMAND_TIMEOUT,
            acknowledged: false,
            paint: None,
        });
        self.publish_identity();
        self.announce();
    }
    pub(super) fn control_paint(&mut self, live: Live) {
        if let Some(active) = &mut self.controls.active {
            active.paint = Some(live);
            self.finish_control();
        } else {
            self.lease.as_mut().expect("validated paint").phase = Phase::Running(live);
            self.publish_identity();
            self.announce();
        }
    }
    fn finish_control(&mut self) {
        if !self
            .controls
            .active
            .as_ref()
            .is_some_and(|a| a.acknowledged && a.paint.is_some())
        {
            return;
        }
        let active = self.controls.active.take().expect("checked");
        let lease = self.lease.as_mut().expect("active command");
        if let Some(loaded) = &mut lease.loaded {
            match &active.queued.request.kind {
                CommandKind::SetData { data } => {
                    if let (Some(stored), Some(update)) =
                        (loaded.data.as_object_mut(), data.as_object())
                    {
                        stored.extend(update.clone());
                    }
                }
                CommandKind::SetPresentation {
                    hidden_element_ids, ..
                } => loaded.hidden = hidden_element_ids.clone(),
                _ => {}
            }
        }
        lease.phase = Phase::Running(active.paint.expect("checked"));
        self.publish_identity();
        self.announce();
        let _ = active
            .queued
            .reply
            .send(Ok(self.status(self.lease.as_ref().expect("checked"))));
    }
    pub(super) async fn control_result(
        &mut self,
        result: Result<Result<EditorCommandResult, session::SessionError>, tokio::task::JoinError>,
    ) {
        let Some(active) = &mut self.controls.active else {
            return;
        };
        active.job = None;
        if matches!(&result, Ok(Ok(r)) if r.status_code == 200 && r.painted) {
            active.acknowledged = true;
            self.finish_control();
            self.send_cap().await;
            return;
        }
        // A known atomic page refusal does not consume the private successful-command count.
        if matches!(&result, Ok(Ok(r)) if r.status_code == 422) && active.paint.is_none() {
            let active = self.controls.active.take().expect("checked");
            if let Some(lease) = &mut self.lease
                && let Some(loaded) = &mut lease.loaded
            {
                loaded.command_seq -= 1;
                loaded.identity = active.prior_identity;
                lease.request_id = loaded.identity.request_id.clone();
                lease.phase = Phase::Running(active.prior_live);
            }
            self.publish_identity();
            self.announce();
            let _ = active.queued.reply.send(Err(PreviewError::Invalid));
        } else {
            self.teardown().await;
            self.fail(
                "editorCommand",
                wording::CRASHED,
                Some("editor control did not receive a successful page result".into()),
            );
            self.announce();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(l: &load::Loaded, id: &str, kind: CommandKind) -> Request {
        Request {
            identity: PreviewIdentity {
                request_id: id.into(),
                ..l.identity.clone()
            },
            hash: l.draft.hash().into(),
            kind,
        }
    }
    #[test]
    fn closed_command_reply_does_not_replace_a_live_pending_seek() {
        let l = loaded();
        let mut controls = Controls::default();
        let (reply, mut rx) = oneshot::channel();
        controls.enqueue(Queued {
            request: request(
                &l,
                "live",
                CommandKind::Seek {
                    segment_id: "in".into(),
                    time_ms: 10.0,
                },
            ),
            reply,
        });
        let (reply, gone) = oneshot::channel();
        drop(gone);
        controls.enqueue(Queued {
            request: request(
                &l,
                "cancelled",
                CommandKind::Seek {
                    segment_id: "in".into(),
                    time_ms: 20.0,
                },
            ),
            reply,
        });
        assert_eq!(controls.pending.len(), 1);
        assert_eq!(controls.pending[0].request.identity.request_id, "live");
        assert!(matches!(
            rx.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
    }
    #[test]
    fn queued_seeks_and_updates_are_newest_wins_without_a_backlog() {
        let l = loaded();
        let mut controls = Controls::default();
        let mut replies = Vec::new();
        for i in 0..100 {
            let (reply, rx) = oneshot::channel();
            replies.push(rx);
            controls.enqueue(Queued {
                request: request(
                    &l,
                    &i.to_string(),
                    CommandKind::Seek {
                        segment_id: "in".into(),
                        time_ms: f64::from(i),
                    },
                ),
                reply,
            });
        }
        let (reply, mut data_rx) = oneshot::channel();
        controls.enqueue(Queued {
            request: request(
                &l,
                "data",
                CommandKind::SetData {
                    data: serde_json::json!({"elapsed":1}),
                },
            ),
            reply,
        });
        assert_eq!(controls.pending.len(), 2);
        assert_eq!(controls.pending[0].request.identity.request_id, "99");
        let mut latest = replies.pop().unwrap();
        for mut old in replies {
            assert_eq!(old.try_recv().unwrap(), Err(PreviewError::Stale));
        }
        assert!(matches!(
            latest.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        controls.cancel(PreviewError::LeaseGone);
        assert_eq!(latest.try_recv().unwrap(), Err(PreviewError::LeaseGone));
        assert_eq!(data_rx.try_recv().unwrap(), Err(PreviewError::LeaseGone));
    }
    #[test]
    fn controls_require_the_exact_loaded_base_hash_and_edit_sequence() {
        let l = loaded();
        let mut r = request(&l, "pause", CommandKind::Pause);
        assert!(r.validate(&l).is_ok());
        r.hash = "0".repeat(64);
        assert_eq!(r.validate(&l), Err(PreviewError::Stale));
        r.hash = l.draft.hash().into();
        r.identity.edit_sequence += 1;
        assert_eq!(r.validate(&l), Err(PreviewError::Stale));
        r.identity.edit_sequence -= 1;
        r.identity.document_revision += 1;
        assert_eq!(r.validate(&l), Err(PreviewError::Stale));
        r.identity.document_revision -= 1;
        r.identity.request_id.clear();
        assert_eq!(r.validate(&l), Err(PreviewError::Invalid));
    }
    #[test]
    fn private_resume_has_fresh_identity_and_the_same_loaded_scope_checks() {
        let l = loaded();
        let mut r = Request::resume(l.identity.clone(), l.draft.hash().into());
        assert!(matches!(r.kind, CommandKind::Resume));
        assert_ne!(r.identity.request_id, l.identity.request_id);
        assert!(r.validate(&l).is_ok());
        r.hash = "0".repeat(64);
        assert_eq!(r.validate(&l), Err(PreviewError::Stale));
        r.hash = l.draft.hash().into();
        r.identity.edit_sequence += 1;
        assert_eq!(r.validate(&l), Err(PreviewError::Stale));
        assert!(
            serde_json::from_value::<PreviewCommand>(serde_json::json!({
                "kind":"resume", "leaseId":"lease", "documentRevision":3,
                "requestId":"not-public", "editSequence":8, "draftHash":l.draft.hash()
            }))
            .is_err()
        );
    }
    fn loaded() -> load::Loaded {
        use crate::editor::{package::Sources, runtime::RuntimeArtifact, testing};
        let doc = testing::example_document();
        let draft = crate::editor::drafts::Inventory::build(&Sources {
            document: &doc,
            revision: 3,
            runtime: &RuntimeArtifact::from_code(testing::PLAYABLE_RUNTIME),
            thumbnail_png: &[],
            asset: &|_| Some(testing::example_asset()),
            font: &|_| None,
            allow_font_fallback: false,
        })
        .unwrap();
        load::Loaded::new(
            crate::designed::api::PreviewIdentity {
                lease_id: "lease".into(),
                document_revision: 3,
                request_id: "load".into(),
                edit_sequence: 8,
            },
            draft,
            1,
        )
    }
    #[test]
    fn controls_refuse_invalid_segments_times_data_and_eye_filters_before_mutation() {
        let l = loaded();
        for kind in [
            CommandKind::Seek {
                segment_id: "missing".into(),
                time_ms: 0.0,
            },
            CommandKind::Seek {
                segment_id: "in".into(),
                time_ms: f64::NAN,
            },
            CommandKind::Seek {
                segment_id: "in".into(),
                time_ms: -1.0,
            },
            CommandKind::Seek {
                segment_id: "in".into(),
                time_ms: 501.0,
            },
            CommandKind::Play {
                segment_id: "missing".into(),
            },
            CommandKind::SetData {
                data: serde_json::json!({"unknown": 1}),
            },
            CommandKind::SetData {
                data: serde_json::json!({"elapsed": "wrong type"}),
            },
            CommandKind::SetPresentation {
                lease_id: "lease".into(),
                document_revision: 3,
                edit_sequence: 8,
                draft_hash: l.draft.hash().into(),
                hidden_element_ids: vec!["missing".into()],
            },
        ] {
            assert_eq!(
                validate_kind(&l, &kind),
                Err(PreviewError::Invalid),
                "{kind:?}"
            );
        }
        assert!(
            validate_kind(
                &l,
                &CommandKind::Seek {
                    segment_id: "in".into(),
                    time_ms: 250.0
                }
            )
            .is_ok()
        );
        assert!(
            validate_kind(
                &l,
                &CommandKind::SetData {
                    data: serde_json::json!({"elapsed": 125.0})
                }
            )
            .is_ok()
        );
    }
}
