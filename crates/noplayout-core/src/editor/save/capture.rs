//! Production clean-thumbnail adapter. No JPEG conversion, placeholder or old thumbnail.
use super::*;
use crate::editor::{
    drafts::Inventory,
    preview::{PreviewError, PreviewHandle},
};

pub struct ProductionThumbnailer {
    preview: Option<PreviewHandle>,
    uploads: PathBuf,
    runtime: RuntimeArtifact,
    admission: Arc<tokio::sync::Semaphore>,
}
impl ProductionThumbnailer {
    pub fn new(preview: Option<PreviewHandle>, uploads: PathBuf, runtime: RuntimeArtifact) -> Self {
        Self {
            preview,
            uploads,
            runtime,
            admission: Arc::new(tokio::sync::Semaphore::new(1)),
        }
    }
}
fn unavailable(cause: &str) -> Issue {
    tracing::warn!(
        operation = "save thumbnail",
        cause,
        "editor thumbnail capture unavailable; Save not committed"
    );
    Issue {
        reason_code: "thumbnailUnavailable".into(),
        reason: package::wording::THUMBNAIL_UNAVAILABLE.into(),
        r#where: "Package".into(),
        technical: Some(cause.into()),
        schema_path: None,
    }
}
impl Thumbnailer for ProductionThumbnailer {
    fn capture(&self, document: &Document) -> BoxFuture<'_, Result<Vec<u8>, Issue>> {
        let preview = self.preview.clone();
        let document = document.clone();
        let runtime = self.runtime.clone();
        let uploads = self.uploads.clone();
        let admission = self.admission.clone();
        Box::pin(async move {
            let Some(preview) = preview else {
                return Err(unavailable("editor renderer is unavailable"));
            };
            let permit = admission
                .try_acquire_owned()
                .map_err(|_| unavailable("thumbnail capture is already in progress"))?;
            // Keep admission until preparation AND restoration end, even after HTTP cancellation.
            tokio::spawn(async move {
                let _permit = permit;
                let built = tokio::task::spawn_blocking(move || {
                    let store = crate::editor::uploads::Uploads::open(&uploads).ok();
                    Inventory::build(&Sources {
                        document: &document,
                        revision: 0,
                        runtime: &runtime,
                        thumbnail_png: &[],
                        asset: &|hash| store.as_ref()?.asset(hash).ok().flatten(),
                        font: &|hash| store.as_ref()?.font(hash).ok().flatten(),
                        allow_font_fallback: false,
                    })
                })
                .await
                .map_err(|_| unavailable("thumbnail draft preparation failed"))?
                .map_err(|_| unavailable("thumbnail draft could not be prepared"))?;
                preview.thumbnail(built).await.map_err(|e| {
                    unavailable(match e {
                        PreviewError::LeaseHeld => "editor renderer is in use",
                        PreviewError::LeaseGone => "editor preview ended during capture",
                        PreviewError::Invalid => "editor capture identity or PNG is invalid",
                        PreviewError::Stale => "editor capture was superseded",
                        PreviewError::Unavailable => {
                            "editor renderer could not complete a clean capture"
                        }
                    })
                })
            })
            .await
            .map_err(|_| unavailable("thumbnail capture worker failed"))?
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::preview::{Meter, PreviewConfig, Priority, Sample};

    struct NoMeter;
    impl Meter for NoMeter {
        fn sample(&mut self, _: u32) -> Option<Sample> {
            None
        }
    }
    struct NoPriority;
    impl Priority for NoPriority {
        fn lower(&self, _: u32) -> Result<String, String> {
            panic!("an occupied thumbnailer must not launch a renderer")
        }
    }

    #[tokio::test]
    async fn thumbnail_unavailable_has_its_own_retry_words_without_changing_invalid_png_words() {
        let document = crate::editor::testing::example_document();
        for error in [
            NoThumbnailer.capture(&document).await.unwrap_err(),
            unavailable("fixture cause"),
        ] {
            assert_eq!(error.reason_code, "thumbnailUnavailable");
            assert_eq!(
                error.reason,
                "The thumbnail couldn't be captured from the preview. Wait until the preview shows the graphic, then Save again."
            );
        }
        assert_eq!(
            package::wording::THUMBNAIL_INVALID,
            "The thumbnail couldn't be rendered."
        );
    }
    #[tokio::test]
    async fn preparation_is_bounded_before_any_asset_io_or_renderer_launch() {
        let root = crate::editor::testing::temp_dir("thumbnail-admission");
        let uploads = root.join("not-created");
        let preview = PreviewHandle::start(
            PreviewConfig::new(root.join("missing-renderer"), root.join("cache")),
            Box::new(NoMeter),
            Arc::new(NoPriority),
            crate::health::HealthState::new(),
        );
        let thumbnailer = ProductionThumbnailer::new(
            Some(preview.clone()),
            uploads.clone(),
            RuntimeArtifact::embedded(),
        );
        let _occupied = thumbnailer.admission.clone().acquire_owned().await.unwrap();
        let document = crate::editor::testing::example_document();
        let error = thumbnailer.capture(&document).await.unwrap_err();
        assert_eq!(error.reason_code, "thumbnailUnavailable");
        assert_eq!(
            error.technical.as_deref(),
            Some("thumbnail capture is already in progress")
        );
        assert!(!uploads.exists(), "refusal precedes asset preparation");
        preview.shutdown().await;
        let _ = std::fs::remove_dir_all(root);
    }
}
