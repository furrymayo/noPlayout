//! Actor-side reservation and native receipt admission. File bytes are read off the actor.
use super::*;
use crate::designed::api::PreviewIdentity;
use std::io::Read;

fn check_capture_token(current: Option<&str>, requested: &str) -> Result<(), PreviewError> {
    match current {
        Some(token) if token == requested => Ok(()),
        Some(_) => Err(PreviewError::Stale),
        // Launch failure/stop clears the reservation. That is loss of the renderer, not
        // supersession by a different capture; all private saga steps use this distinction.
        None => Err(PreviewError::Unavailable),
    }
}

pub(in super::super) struct Pending {
    request: u64,
    reply: oneshot::Sender<Result<NativeReceipt, PreviewError>>,
    origin: String,
    hash: String,
    document_hash: String,
    live: Live,
    raster: Raster,
    source_kind: PreviewSourceKind,
    pub(in super::super) deadline: Instant,
}
impl Actor {
    pub(in super::super) async fn capture_message(&mut self, message: Message) {
        match message {
            Message::Begin(token, command, reply) => {
                let _ = reply.send(self.begin_capture(token, command));
            }
            Message::Control(token, request, reply) => {
                match check_capture_token(self.capture_token.as_deref(), &token) {
                    Ok(()) => self.queue_control(request, reply),
                    Err(error) => {
                        let _ = reply.send(Err(error));
                    }
                }
            }
            Message::Start(token, start, reply) => {
                let result = check_capture_token(self.capture_token.as_deref(), &token)
                    .and_then(|()| self.start(start));
                let _ = reply.send(result);
            }
            Message::Swap(token, draft, reply) => {
                let result = self.capture_swap(&token, draft);
                let _ = reply.send(result);
            }
            Message::Native(token, reply) => self.capture_native(&token, reply).await,
            Message::End(token, identity, reply) => {
                let result = if let Err(error) =
                    check_capture_token(self.capture_token.as_deref(), &token)
                {
                    Err(error)
                } else if let Some(identity) = identity {
                    if let Some(lease) = &mut self.lease {
                        if let Some(loaded) = &mut lease.loaded {
                            loaded.identity = identity.clone();
                        }
                        lease.request_id = identity.request_id;
                    }
                    self.capture_token = None;
                    self.publish_identity();
                    self.announce();
                    Ok(())
                } else {
                    let id = self.lease.as_ref().map(|l| l.id.clone());
                    if let Some(id) = id {
                        let _ = self.stop(&id).await;
                    }
                    self.capture_token = None;
                    Ok(())
                };
                let _ = reply.send(result);
            }
            Message::Abort(token) => {
                if self.capture_token.as_deref() == Some(&token) {
                    self.teardown().await;
                    self.fail(
                        "captureCancelled",
                        wording::CRASHED,
                        Some("capture could not restore its private preview".into()),
                    );
                    self.announce();
                }
            }
            Message::Store(id, bytes, reply) => {
                self.captures.insert(id, bytes, Instant::now());
                let _ = reply.send(());
            }
            Message::Asset(id, reply) => {
                let _ = reply.send(self.captures.get(&id, Instant::now()));
            }
        }
    }
    fn begin_capture(
        &mut self,
        token: String,
        command: Option<PreviewCommand>,
    ) -> Result<Option<Snapshot>, PreviewError> {
        if self.capture_token.is_some()
            || self.loading.is_some()
            || !self.controls.idle()
            || !self.admission()
        {
            return Err(PreviewError::Unavailable);
        }
        if !self.lease_active(Instant::now()) {
            if command.is_some() {
                return Err(PreviewError::LeaseGone);
            }
            // Expiry can precede the next supervisor tick. A temporary Save lease must not
            // start another editor while the expired lease's tree/launch still exists.
            if self.tree.is_some() || self.launching.is_some() {
                return Err(PreviewError::Unavailable);
            }
            self.capture_token = Some(token);
            return Ok(None);
        }
        let lease = self.lease.as_ref().expect("active");
        let live = lease
            .phase
            .live()
            .cloned()
            .ok_or(PreviewError::Unavailable)?;
        let (identity, hash, draft, data, hidden) = if let Some(l) = &lease.loaded {
            (
                l.identity.clone(),
                l.draft.hash().to_owned(),
                Some(l.draft.clone()),
                l.data.clone(),
                l.hidden.clone(),
            )
        } else if let Some(c) = &lease.coded {
            (
                c.identity.clone(),
                lease.draft_hash.clone().ok_or(PreviewError::Unavailable)?,
                None,
                serde_json::json!({}),
                Vec::new(),
            )
        } else {
            return Err(PreviewError::Unavailable);
        };
        let snapshot = Snapshot {
            identity,
            hash,
            source_kind: lease.source_kind,
            raster: lease.raster.clone(),
            live,
            draft,
            data,
            hidden,
        };
        if let Some(command) = command {
            let (lease_id, revision, request, sequence, hash) = match &command {
                PreviewCommand::Capture {
                    lease_id,
                    document_revision,
                    request_id,
                    edit_sequence,
                    draft_hash,
                    ..
                }
                | PreviewCommand::CaptureCurrent {
                    lease_id,
                    document_revision,
                    request_id,
                    edit_sequence,
                    draft_hash,
                    ..
                } => (
                    lease_id,
                    *document_revision,
                    request_id,
                    *edit_sequence,
                    draft_hash,
                ),
                _ => return Err(PreviewError::Invalid),
            };
            if lease_id != &lease.id {
                return Err(PreviewError::LeaseGone);
            }
            if request.is_empty()
                || request.len() > 256
                || revision > 9_007_199_254_740_991
                || sequence > 9_007_199_254_740_991
            {
                return Err(PreviewError::Invalid);
            }
            if revision != snapshot.identity.document_revision
                || sequence != snapshot.identity.edit_sequence
                || hash != &snapshot.hash
            {
                return Err(PreviewError::Stale);
            }
            if let PreviewCommand::Capture {
                segment_id,
                time_ms,
                ..
            } = command
            {
                let Some(draft) = &snapshot.draft else {
                    return Err(PreviewError::Invalid);
                };
                if !time_ms.is_finite()
                    || time_ms < 0.0
                    || !draft
                        .document()
                        .segments
                        .iter()
                        .any(|s| s.id == segment_id && time_ms <= s.duration_ms)
                {
                    return Err(PreviewError::Invalid);
                }
            }
        } else if snapshot.source_kind != PreviewSourceKind::Designed {
            return Err(PreviewError::Unavailable);
        }
        self.capture_token = Some(token);
        Ok(Some(snapshot))
    }
    fn capture_swap(
        &mut self,
        token: &str,
        draft: crate::editor::drafts::Inventory,
    ) -> Result<PreviewStatus, PreviewError> {
        check_capture_token(self.capture_token.as_deref(), token)?;
        if !self.lease_active(Instant::now()) {
            return Err(PreviewError::Unavailable);
        }
        let lease = self.lease.as_mut().ok_or(PreviewError::LeaseGone)?;
        if lease.source_kind != PreviewSourceKind::Designed
            || lease.document_id != draft.document().id
            || lease.raster != draft.document().raster
        {
            return Err(PreviewError::Unavailable);
        }
        let prior = lease.loaded.as_ref().map(|l| (l.instance(), l.generation));
        let generation = lease.loaded.as_ref().map_or(1, |l| l.generation + 1);
        let identity = PreviewIdentity {
            lease_id: lease.id.clone(),
            document_revision: lease.document_revision,
            edit_sequence: lease.edit_sequence,
            request_id: crate::new_token(),
        };
        let mut loaded = load::Loaded::new(identity.clone(), draft.clone(), generation);
        loaded.prior = prior;
        lease.draft_hash = Some(draft.hash().to_owned());
        lease.draft = Some(draft);
        lease.loaded = Some(loaded);
        lease.request_id = identity.request_id;
        lease.phase = Phase::Starting;
        self.publish_identity();
        self.announce();
        Ok(self.status(self.lease.as_ref().expect("checked")))
    }
    async fn capture_native(
        &mut self,
        token: &str,
        reply: oneshot::Sender<Result<NativeReceipt, PreviewError>>,
    ) {
        let prepare = (|| {
            check_capture_token(self.capture_token.as_deref(), token)?;
            if self.capture_pending.is_some()
                || !self.admission()
                || !self.lease_active(Instant::now())
            {
                return Err(PreviewError::Unavailable);
            }
            let lease = self.lease.as_ref().ok_or(PreviewError::LeaseGone)?;
            let live = lease
                .phase
                .live()
                .cloned()
                .ok_or(PreviewError::Unavailable)?;
            let (load, seq, document_hash) = if let Some(l) = &lease.loaded {
                (
                    l.load_id.clone().ok_or(PreviewError::Unavailable)?,
                    l.command_seq,
                    l.draft.document_hash().to_owned(),
                )
            } else {
                lease
                    .coded
                    .as_ref()
                    .and_then(|l| l.binding())
                    .ok_or(PreviewError::Unavailable)?
            };
            let request = self.next_capture;
            self.next_capture = self
                .next_capture
                .checked_add(1)
                .ok_or(PreviewError::Unavailable)?;
            Ok((
                request,
                format!("{load}/{seq}"),
                live,
                document_hash,
                lease.raster.clone(),
                lease.source_kind,
            ))
        })();
        let (request, origin, live, document_hash, raster, source_kind) = match prepare {
            Ok(v) => v,
            Err(e) => {
                let _ = reply.send(Err(e));
                return;
            }
        };
        self.capture_pending = Some(Pending {
            request,
            reply,
            origin,
            hash: live.draft_hash.clone(),
            document_hash,
            live,
            raster,
            source_kind,
            deadline: Instant::now() + crate::editor::session::COMMAND_TIMEOUT,
        });
        let cache = self.config.cache_dir.clone();
        tokio::task::spawn_blocking(move || retire_prior_capture(&cache, request));
        let sent = match &self.tree {
            Some(tree) => tree.send(Down::CaptureEditor { request }).await.is_ok(),
            None => false,
        };
        if !sent {
            self.cancel_native_capture();
        }
    }
    pub(in super::super) fn cancel_native_capture(&mut self) {
        if let Some(pending) = self.capture_pending.take() {
            let _ = pending.reply.send(Err(PreviewError::Unavailable));
        }
    }
    pub(in super::super) fn captured_event(&mut self, event: Event) {
        let (request, width, height, path, hash) = match event {
            Event::EditorCaptured {
                request,
                width,
                height,
                path,
                sha256,
            } => (request, width, height, path, sha256),
            Event::EditorCaptureFailed { request, .. } => {
                if self
                    .capture_pending
                    .as_ref()
                    .is_some_and(|p| p.request == request)
                    && let Some(p) = self.capture_pending.take()
                {
                    tracing::warn!(
                        request,
                        operation = "editor capture",
                        "editor renderer did not complete the native capture"
                    );
                    let path = capture_path(&self.config.cache_dir, request);
                    tokio::task::spawn_blocking(move || {
                        remove_capture(&path);
                        let _ = p.reply.send(Err(PreviewError::Unavailable));
                    });
                }
                return;
            }
            _ => return,
        };
        if !self
            .capture_pending
            .as_ref()
            .is_some_and(|p| p.request == request)
        {
            // A cancelled encoder can finish after its failure receipt. Retire old owned
            // results, but never race the most recent request's in-flight verifier.
            if let Some(path) =
                late_capture_path(&self.config.cache_dir, request, self.next_capture)
            {
                tokio::task::spawn_blocking(move || remove_capture(&path));
            }
            return;
        }
        let pending = self.capture_pending.take().expect("matched request");
        let expected = capture_path(&self.config.cache_dir, request);
        tokio::task::spawn_blocking(move || {
            let result = (|| {
                if std::path::Path::new(&path) != expected
                    || (width, height) != (pending.raster.width, pending.raster.height)
                {
                    return Err(PreviewError::Invalid);
                }
                let bytes = read_bounded(&expected, MAX_ARTIFACT_BYTES)?;
                verify_png(&bytes, &hash, width, height)?;
                let proof = read_bounded(&expected.with_extension("png.proof"), 4096)?;
                let (frame, origin): (noplayout_proto::EditorPaint, String) =
                    noplayout_proto::read_frame(&mut std::io::Cursor::new(proof))
                        .map_err(|_| PreviewError::Invalid)?;
                validate_proof(&pending, &origin, &frame)?;
                Ok(NativeReceipt {
                    frame,
                    bytes: bytes.into(),
                    hash,
                })
            })();
            remove_capture(&expected);
            if let Err(cause) = &result {
                tracing::warn!(
                    request,
                    ?cause,
                    operation = "editor capture",
                    "native capture artifact was refused"
                );
            }
            let _ = pending.reply.send(result);
        });
    }
}
fn validate_proof(
    pending: &Pending,
    origin: &str,
    frame: &noplayout_proto::EditorPaint,
) -> Result<(), PreviewError> {
    if origin != pending.origin
        || frame.document_hash != pending.document_hash
        || frame.draft_hash != pending.hash
        || frame.frame_seq <= pending.live.frame_seq
        || frame.width != pending.raster.width
        || frame.height != pending.raster.height
        || frame.segment_id != pending.live.segment_id.as_deref().unwrap_or_default()
        || !f64::from_bits(frame.time_ms_bits).is_finite()
        || f64::from_bits(frame.time_ms_bits) < 0.0
        || frame.paused != pending.live.paused
        || frame.looping != pending.live.looping
        || (pending.source_kind == PreviewSourceKind::Designed
            && if pending.live.paused {
                frame.time_ms_bits != pending.live.time_ms.to_bits()
            } else {
                // Capture-current never pauses a playing source. Its own identified paint
                // may advance (or wrap with loop), not borrow an older non-looping pose.
                !pending.live.looping && f64::from_bits(frame.time_ms_bits) < pending.live.time_ms
            })
    {
        return Err(PreviewError::Stale);
    }
    Ok(())
}
fn late_capture_path(cache: &std::path::Path, request: u64, next: u64) -> Option<PathBuf> {
    (request > 0 && request < next.saturating_sub(1)).then(|| capture_path(cache, request))
}
fn retire_prior_capture(cache: &std::path::Path, request: u64) {
    if request > 1 {
        remove_capture(&capture_path(cache, request - 1));
    }
}
fn capture_path(cache: &std::path::Path, request: u64) -> PathBuf {
    cache
        .join("captures")
        .join(format!("capture-{request}.png"))
}
fn remove_capture(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("png.proof"));
}
pub(in super::super) fn cleanup_spool(cache: &std::path::Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(cache.join("captures")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
fn read_bounded(path: &std::path::Path, limit: usize) -> Result<Vec<u8>, PreviewError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| PreviewError::Unavailable)?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return Err(PreviewError::Invalid);
    }
    let file = std::fs::File::open(path).map_err(|_| PreviewError::Unavailable)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| PreviewError::Unavailable)?;
    if bytes.len() > limit {
        return Err(PreviewError::Invalid);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("proof-tests.rs");
}
