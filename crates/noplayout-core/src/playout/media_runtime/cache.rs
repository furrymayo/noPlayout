//! Definition/link caches and read-only on-air reporting. Publication never resolves a show.
use super::*;
use crate::playout::effective::Effective;

struct WarningsOnly;
impl MediaView for WarningsOnly {
    fn resolve(&self, _: &str) -> MediaResolution {
        unreachable!("image inspection disabled")
    }
    fn inspect_images(&self) -> bool {
        false
    }
}

impl Actor {
    pub(in crate::playout) fn media_cache_link_warnings(&mut self, item: &RundownItem) {
        if let Ok(graphic) = self.graphic(&item.graphic) {
            let warnings = effective_data(
                item,
                &self.variables,
                self.time.now().utc_us,
                &graphic.fields,
                &WarningsOnly,
            )
            .warnings;
            if let Some(cached) = self.media.definitions.get_mut(&item.id) {
                cached.warnings = warnings;
            }
        }
    }

    pub(in crate::playout) fn media_cache_definition(&mut self, item: &RundownItem) {
        let effective = if let Ok(graphic) = self.graphic(&item.graphic) {
            effective_data(
                item,
                &self.variables,
                self.time.now().utc_us,
                &graphic.fields,
                &NoMedia,
            )
        } else {
            Effective {
                data: item.data.clone(),
                warnings: vec![],
                media_warnings: vec![],
                image_urls: item
                    .data
                    .iter()
                    .filter_map(|(key, value)| {
                        Some((key.clone(), crate::media::link_key(value.as_str()?)?))
                    })
                    .collect(),
            }
        };
        self.media.definitions.insert(item.id, effective);
    }

    pub(in crate::playout) fn media_rebuild_links(&mut self) {
        #[cfg(test)]
        self.media
            .scans
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.media.definitions.clear();
        self.media.uses.clear();
        for item in self.show.document().items.clone() {
            self.media_cache_definition(&item);
            for (key, url) in &self.media.definitions[&item.id].image_urls {
                self.media
                    .uses
                    .entry(url.clone())
                    .or_default()
                    .push((item.id, key.clone()));
            }
        }
        self.media_recount();
    }

    pub(in crate::playout) fn media_recount(&mut self) {
        let pins = &self.show.document().media_pins;
        self.media.total = self.media.uses.len();
        self.media.not_saved = 0;
        self.media.blanked = 0;
        for url in self.media.uses.keys() {
            if self.media.saved_copy(pins, url).is_none() {
                self.media.not_saved += 1;
                self.media.blanked += usize::from(self.media.blank_reason(url).is_some());
            }
        }
    }

    fn next_image(&self, url: &str) -> String {
        match self.media_view().resolve(url) {
            MediaResolution::Pinned(path) => path,
            MediaResolution::Blanked(_) => String::new(),
            MediaResolution::Passthrough => url.to_owned(),
        }
    }

    fn image_hold(&self, origin: &Origin, key: &str, url: &str) -> Option<OnAirHold> {
        let held = origin.data.get(key).and_then(Value::as_str).unwrap_or("");
        let next = self.next_image(url);
        if held == next {
            return None;
        }
        let identity = origin.images.get(key).map_or(url, String::as_str);
        let held_fetched_at = self
            .show
            .document()
            .media_pins
            .get(identity)
            .and_then(|pin| {
                if route_path(&pin.sha256, pin.media_type) == held {
                    return Some(pin.fetched_at);
                }
                pin.previous
                    .as_ref()
                    .filter(|old| route_path(&old.sha256, old.media_type) == held)
                    .map(|old| old.fetched_at)
            });
        Some(OnAirHold {
            held: delivery(held),
            held_fetched_at,
            next: delivery(&next),
        })
    }

    pub(super) fn media_field_uses(&self, url: &str) -> Vec<MediaFieldUse> {
        self.media
            .uses
            .get(url)
            .into_iter()
            .flatten()
            .map(|(item, key)| {
                let on_air = self
                    .on_air_of(*item)
                    .into_iter()
                    .find_map(|(ch, instance)| {
                        self.image_hold(self.origin(&ch, &instance.instance_id)?, key, url)
                    });
                MediaFieldUse {
                    item: *item,
                    key: key.clone(),
                    on_air,
                }
            })
            .collect()
    }

    pub(in crate::playout::actor) fn media_instance_warnings(
        &self,
        origin: &Origin,
        effective: &Effective,
    ) -> (Vec<String>, crate::health::PlayoutWarningTone) {
        use crate::health::PlayoutWarningTone;
        let mut warnings = vec![];
        let mut tone = PlayoutWarningTone::Warn;
        for (key, url) in &effective.image_urls {
            let Some(spec) = origin.graphic.fields.get(key) else {
                continue;
            };
            let field = if spec.label_is_key {
                format!("“{}”", spec.label)
            } else {
                spec.label.clone()
            };
            if let Some(hold) = self.image_hold(origin, key, url) {
                if hold.held == MediaDelivery::None {
                    tone = PlayoutWarningTone::Error;
                }
                warnings.push(format!("{field}: {}", wording::media::on_air(&hold)));
            }
            if self
                .media
                .saved_copy(&self.show.document().media_pins, url)
                .is_none()
            {
                if let Some(attempt) = self
                    .media
                    .attempt(url)
                    .filter(|a| a.category.blanks_without_copy())
                {
                    let reason =
                        wording::media::reason(attempt.category, attempt.approval_host.as_deref());
                    warnings.push(wording::fill(
                        wording::media::REFUSED,
                        &[("field", &field), ("reason", &reason)],
                    ));
                } else {
                    warnings.push(wording::fill(
                        wording::media::NOT_SAVED,
                        &[("field", &field)],
                    ));
                }
            }
        }
        (warnings, tone)
    }

    pub(super) fn media_note_refusals(&mut self) {
        let refused: Vec<_> = self
            .media
            .uses
            .keys()
            .filter(|url| {
                !self.media.refused_reported.contains(*url)
                    && self
                        .media
                        .attempt(url)
                        .is_some_and(|a| a.category.blanks_without_copy())
            })
            .cloned()
            .collect();
        for url in refused {
            let Some((item, key)) = self.media.uses[&url].first() else {
                continue;
            };
            let Some(definition) = self.show.document().items.iter().find(|i| i.id == *item) else {
                continue;
            };
            let field = self
                .graphics_cache
                .get(&definition.graphic.version_hash)
                .and_then(|g| g.fields.get(key))
                .map_or(key.as_str(), |s| s.label.as_str());
            let attempt = self.media.attempt(&url).expect("checked");
            let reason = wording::media::reason(attempt.category, attempt.approval_host.as_deref());
            self.health.event(
                crate::health::EventTone::Warn,
                format!(
                    "{} {} · {field}: {reason}",
                    definition.take_id, definition.name
                ),
            );
            self.media.refused_reported.insert(url);
        }
    }
}

fn delivery(value: &str) -> MediaDelivery {
    if value
        .strip_prefix("/media/")
        .and_then(crate::media::store::parse_file_name)
        .is_some()
    {
        MediaDelivery::Copy
    } else if crate::media::parse_link(value).is_some() {
        MediaDelivery::Web
    } else {
        MediaDelivery::None
    }
}
