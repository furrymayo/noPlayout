//! A pass reports once, after all of its queued checks (including revalidation) finish.
use super::*;

impl Actor {
    pub(super) fn media_begin_pass(&mut self, trigger: MediaTrigger, targets: BTreeSet<String>) {
        let initial: BTreeMap<String, String> = self
            .show
            .document()
            .media_pins
            .iter()
            .map(|(url, pin)| (url.clone(), pin.sha256.clone()))
            .collect();
        let mut checks = targets.clone();
        if trigger == MediaTrigger::ShowOpen {
            checks.extend(initial.keys().cloned());
        }
        self.media.pass = Some(Pass {
            trigger,
            checks,
            targets,
            pending: BTreeSet::new(),
            initial,
            changed: BTreeSet::new(),
            failed_kept: BTreeSet::new(),
        });
    }

    pub(super) fn media_pass_queued(&mut self, url: &str) {
        if let Some(pass) = &mut self.media.pass
            && pass.checks.contains(url)
        {
            pass.pending.insert(url.to_owned());
        }
    }

    pub(super) fn media_pass_done(&mut self, url: &str, verified: bool, failed: bool) {
        let pin = self
            .media
            .saved_copy(&self.show.document().media_pins, url)
            .cloned();
        if let Some(pass) = &mut self.media.pass
            && pass.pending.contains(url)
        {
            if !verified {
                pass.pending.remove(url);
            }
            // Retained unused pins delay completion, but are not rundown image counts.
            if pass.targets.contains(url) {
                if failed && pin.is_some() {
                    pass.failed_kept.insert(url.to_owned());
                }
                if pin.is_some_and(|p| pass.initial.get(url).is_some_and(|sha| sha != &p.sha256)) {
                    pass.changed.insert(url.to_owned());
                }
            }
        }
    }

    pub(super) fn media_finish_pass(&mut self) {
        if self
            .media
            .pass
            .as_ref()
            .is_none_or(|p| !p.pending.is_empty())
        {
            return;
        }
        let pass = self.media.pass.take().expect("checked");
        if pass.targets.is_empty() {
            return;
        }
        let mut saved = 0;
        let mut blanked = 0;
        for url in &pass.targets {
            if self
                .media
                .saved_copy(&self.show.document().media_pins, url)
                .is_some()
            {
                saved += 1;
            } else if self.media.blank_reason(url).is_some() {
                blanked += 1;
            }
        }
        let summary = MediaSummary {
            trigger: pass.trigger,
            total: pass.targets.len(),
            saved,
            not_saved: pass.targets.len() - saved,
            blanked,
            changed: pass.changed.len(),
            failed_kept_copy: pass.failed_kept.len(),
        };
        let mut clauses = vec![];
        if summary.saved > 0 {
            clauses.push(format!("{} saved", summary.saved));
        }
        if summary.not_saved > 0 {
            clauses.push(format!("{} not saved", summary.not_saved));
        }
        if summary.changed > 0 {
            clauses.push(format!(
                "{} {}",
                summary.changed,
                if pass.trigger == MediaTrigger::ShowOpen {
                    "changed on the website"
                } else {
                    "changed"
                }
            ));
        }
        let prefix = if pass.trigger == MediaTrigger::ShowOpen {
            "Web images checked at show open"
        } else {
            "Web images checked"
        };
        self.health.event(
            if summary.not_saved > 0 {
                crate::health::EventTone::Warn
            } else {
                crate::health::EventTone::Ok
            },
            format!("{prefix}: {}", clauses.join(", ")),
        );
        self.emit(EventKind::Media, json!({"summary":summary}));
    }
}
