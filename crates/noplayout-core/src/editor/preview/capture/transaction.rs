//! Capture saga runs outside the actor; cancellation of an HTTP waiter cannot skip cleanup.
use super::*;
use serde_json::{Value, json};
#[cfg(test)]
#[path = "restore-tests.rs"]
mod tests;

struct Context {
    identity: PreviewIdentity,
    hash: String,
}
struct Restore {
    inventory: bool,
    looping: bool,
    presentation: bool,
}
impl From<&Snapshot> for Context {
    fn from(snapshot: &Snapshot) -> Self {
        Self {
            identity: snapshot.identity.clone(),
            hash: snapshot.hash.clone(),
        }
    }
}

struct Cleanup {
    p: PreviewHandle,
    token: String,
    armed: bool,
}
impl Drop for Cleanup {
    fn drop(&mut self) {
        if self.armed {
            let p = self.p.clone();
            let token = self.token.clone();
            tokio::spawn(async move {
                let _ = p.tx.send(Msg::Capture(Message::Abort(token))).await;
            });
        }
    }
}
struct Renew(tokio::task::JoinHandle<()>);
impl Drop for Renew {
    fn drop(&mut self) {
        self.0.abort();
    }
}
fn renew(p: PreviewHandle, lease: String) -> Renew {
    Renew(tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            if p.renew(lease.clone()).await.is_err() {
                break;
            }
        }
    }))
}
impl PreviewHandle {
    async fn wait_capture_load(&self, id: &str) -> Result<PreviewStatus, PreviewError> {
        let mut events = self.subscribe();
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let state = self.state(id.to_owned()).await?;
                match &state {
                    PreviewStatus::Running { .. } => return Ok(state),
                    PreviewStatus::Failed { .. } | PreviewStatus::Stopped { .. } => {
                        return Err(PreviewError::Unavailable);
                    }
                    _ => {}
                }
                let _ = events.recv().await.map_err(|_| PreviewError::Unavailable)?;
            }
        })
        .await
        .map_err(|_| PreviewError::Unavailable)?
    }
    async fn capture_control(
        &self,
        token: &str,
        context: &Context,
        kind: Value,
    ) -> Result<PreviewStatus, PreviewError> {
        let operation = kind["kind"].as_str().unwrap_or("invalid").to_owned();
        let mut value = json!({"leaseId":context.identity.lease_id,"documentRevision":context.identity.document_revision,"editSequence":context.identity.edit_sequence,"requestId":crate::new_token(),"draftHash":context.hash});
        value
            .as_object_mut()
            .expect("object")
            .extend(kind.as_object().ok_or(PreviewError::Invalid)?.clone());
        let command = serde_json::from_value(value).map_err(|_| PreviewError::Invalid)?;
        let request = control::Request::parse(command)?;
        tracing::debug!(%operation, "editor capture control queued");
        let result = self
            .capture_ask(|reply| Message::Control(token.into(), request, reply))
            .await;
        tracing::debug!(%operation, cause=?result.as_ref().err(), "editor capture control finished");
        result
    }
    async fn restore_capture(
        &self,
        token: &str,
        original: &Snapshot,
        changed: Restore,
    ) -> Result<(), PreviewError> {
        let mut context = Context::from(original);
        if changed.inventory {
            let draft = original.draft.clone().ok_or(PreviewError::Unavailable)?;
            self.capture_ask(|reply| Message::Swap(token.into(), draft, reply))
                .await?;
            let status = self.wait_capture_load(&original.identity.lease_id).await?;
            context = from_status(&status)?;
            self.capture_control(
                token,
                &context,
                json!({"kind":"setData","data":original.data}),
            )
            .await?;
        }
        if changed.looping {
            self.capture_control(
                token,
                &context,
                json!({"kind":"loop","enabled":original.live.looping}),
            )
            .await?;
        }
        self.capture_control(token,&context,json!({"kind":"seek","segmentId":original.live.segment_id,"timeMs":original.live.time_ms})).await?;
        if changed.presentation {
            self.capture_control(
                token,
                &context,
                json!({"kind":"setPresentation","hiddenElementIds":original.hidden}),
            )
            .await?;
        }
        if !original.live.paused {
            // Seek above restored the captured canonical position while paused. Resume
            // retains it; Play would incorrectly restart the segment. The same control
            // actor requires this command's own load/command-bound paint before replying.
            let request = control::Request::resume(context.identity, context.hash);
            tracing::debug!(operation = "resume", "editor capture control queued");
            let result = self
                .capture_ask(|reply| Message::Control(token.into(), request, reply))
                .await;
            tracing::debug!(operation = "resume", cause=?result.as_ref().err(), "editor capture control finished");
            result?;
        }
        Ok(())
    }
    pub(super) async fn capture_transaction(
        &self,
        command: PreviewCommand,
    ) -> Result<CaptureResult, PreviewError> {
        let token = crate::new_token();
        let original = self
            .capture_ask(|reply| Message::Begin(token.clone(), Some(command.clone()), reply))
            .await?
            .ok_or(PreviewError::LeaseGone)?;
        let mut cleanup = Cleanup {
            p: self.clone(),
            token: token.clone(),
            armed: true,
        };
        let _renew = renew(self.clone(), original.identity.lease_id.clone());
        self.viewers.send_modify(|n| *n += 1);
        let _view = ViewerGuard(self.viewers.clone());
        let (request, clean, target) = match &command {
            PreviewCommand::Capture {
                request_id,
                clean,
                segment_id,
                time_ms,
                ..
            } => (
                request_id.clone(),
                *clean,
                Some((segment_id.clone(), *time_ms)),
            ),
            PreviewCommand::CaptureCurrent { request_id, .. } => (request_id.clone(), false, None),
            _ => return Err(PreviewError::Invalid),
        };
        let changed = Restore {
            inventory: false,
            // Only the inclusive terminal pose wraps under the frozen loop time model.
            looping: original.live.looping
                && target.as_ref().is_some_and(|(segment, time)| {
                    original.draft.as_ref().is_some_and(|draft| {
                        draft
                            .document()
                            .segments
                            .iter()
                            .any(|s| &s.id == segment && s.duration_ms == *time)
                    })
                }),
            presentation: clean && !original.hidden.is_empty(),
        };
        #[cfg(noplayout_m5_identity)]
        let mut m5_identity_action = None;
        let result = async {
            if let Some((segment, time)) = &target {
                let context = Context::from(&original);
                // The frozen runtime also wraps paused terminal seeks while loop is enabled.
                // Sample the requested pose, then restore the original loop in restore_capture.
                if changed.looping {
                    self.capture_control(&token, &context, json!({"kind":"loop","enabled":false}))
                        .await?;
                }
                if changed.presentation {
                    self.capture_control(
                        &token,
                        &context,
                        json!({"kind":"setPresentation","hiddenElementIds":[]}),
                    )
                    .await?;
                }
                self.capture_control(
                    &token,
                    &context,
                    json!({"kind":"seek","segmentId":segment,"timeMs":time}),
                )
                .await?;
            }
            let receipt = self
                .capture_ask(|reply| Message::Native(token.clone(), reply))
                .await?;
            if let Some((segment, time)) = &target {
                receipt.check_pose(segment, *time)?;
            }
            #[cfg(noplayout_m5_identity)]
            {
                m5_identity_action = self
                    .sessions
                    .m5_identity_action(&original.identity.lease_id);
            }
            Ok::<_, PreviewError>(receipt)
        }
        .await;
        // capture-current samples the current frame without issuing a transport/data/eye
        // command. Replaying a paused pose here is unnecessary mutation, not restoration.
        if original.source_kind == PreviewSourceKind::Designed && target.is_some() {
            self.restore_capture(&token, &original, changed).await?;
        }
        self.capture_ask(|reply| {
            Message::End(token.clone(), Some(original.identity.clone()), reply)
        })
        .await?;
        cleanup.armed = false;
        let receipt = result?;
        let id = crate::new_token();
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Msg::Capture(Message::Store(id.clone(), receipt.bytes, tx)))
            .await
            .map_err(|_| PreviewError::Unavailable)?;
        rx.await.map_err(|_| PreviewError::Unavailable)?;
        Ok(CaptureResult {
            #[cfg(noplayout_m5_identity)]
            m5_identity_action,
            source_kind: original.source_kind,
            hash: receipt.hash,
            clean,
            lease_id: original.identity.lease_id,
            document_revision: original.identity.document_revision,
            request_id: request,
            edit_sequence: original.identity.edit_sequence,
            draft_hash: original.hash,
            frame_seq: receipt.frame.frame_seq,
            segment_id: receipt.frame.segment_id,
            time_ms: f64::from_bits(receipt.frame.time_ms_bits),
            raster: original.raster,
            media_type: crate::designed::api::PngMediaType::Png,
            capture_id: id.clone(),
            download_url: format!("/api/v1/editor/captures/{id}"),
        })
    }
    pub(super) async fn thumbnail_transaction(
        &self,
        draft: crate::editor::drafts::Inventory,
    ) -> Result<Vec<u8>, PreviewError> {
        let token = crate::new_token();
        let original = self
            .capture_ask(|reply| Message::Begin(token.clone(), None, reply))
            .await?;
        let mut cleanup = Cleanup {
            p: self.clone(),
            token: token.clone(),
            armed: true,
        };
        let document = draft.document();
        let terminal = document.segments[0].duration_ms;
        let segment = document.segments[0].id.clone();
        let lease = if let Some(old) = &original {
            old.identity.lease_id.clone()
        } else {
            let status = self
                .capture_ask(|reply| {
                    Message::Start(
                        token.clone(),
                        PreviewStart::Designed {
                            document_id: document.id.clone(),
                            document_revision: 0,
                            request_id: crate::new_token(),
                            edit_sequence: 0,
                            raster: document.raster.clone(),
                        },
                        reply,
                    )
                })
                .await?;
            status_lease(&status)
        };
        let _renew = renew(self.clone(), lease.clone());
        self.viewers.send_modify(|n| *n += 1);
        let _view = ViewerGuard(self.viewers.clone());
        let swapped = self
            .capture_ask(|reply| Message::Swap(token.clone(), draft, reply))
            .await;
        let did_swap = swapped.is_ok();
        let result = async {
            swapped?;
            let status = self.wait_capture_load(&lease).await?;
            let context = from_status(&status)?;
            self.capture_control(
                &token,
                &context,
                json!({"kind":"seek","segmentId":segment,"timeMs":terminal}),
            )
            .await?;
            let receipt = self
                .capture_ask(|reply| Message::Native(token.clone(), reply))
                .await?;
            receipt.check_pose(&segment, terminal)?;
            Ok::<_, PreviewError>(receipt)
        }
        .await;
        if let Some(old) = &original
            && did_swap
        {
            self.restore_capture(
                &token,
                old,
                Restore {
                    inventory: true,
                    looping: old.live.looping,
                    presentation: !old.hidden.is_empty(),
                },
            )
            .await?;
        }
        self.capture_ask(|reply| Message::End(token.clone(), original.map(|s| s.identity), reply))
            .await?;
        cleanup.armed = false;
        Ok(result?.bytes.to_vec())
    }
}
fn status_lease(status: &PreviewStatus) -> String {
    match status {
        PreviewStatus::Starting { lease_id, .. }
        | PreviewStatus::Running { lease_id, .. }
        | PreviewStatus::Failed { lease_id, .. }
        | PreviewStatus::Stopped { lease_id, .. } => lease_id.clone(),
    }
}
fn from_status(status: &PreviewStatus) -> Result<Context, PreviewError> {
    let PreviewStatus::Running {
        lease_id,
        document_revision,
        request_id,
        edit_sequence,
        draft_hash,
        ..
    } = status
    else {
        return Err(PreviewError::Unavailable);
    };
    Ok(Context {
        identity: PreviewIdentity {
            lease_id: lease_id.clone(),
            document_revision: *document_revision,
            request_id: request_id.clone(),
            edit_sequence: *edit_sequence,
        },
        hash: draft_hash.clone(),
    })
}
