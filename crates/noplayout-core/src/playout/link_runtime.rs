//! Linked-field scheduling (ADR 0174): one gate per item shared with typed live updates.
use super::*;
use noplayout_datasource::clock::next_change_server_us;
use noplayout_datasource::{Clock, LinkFormat};

pub const LINK_PUSH_MIN_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Default)]
pub(super) struct Runtime {
    sends: BTreeMap<Uuid, (BTreeSet<String>, Instant)>,
    last_sent: BTreeMap<Uuid, Instant>,
    clocks: BTreeMap<(Uuid, String), (Clock, LinkFormat, Option<i64>)>,
    incarnations: BTreeMap<String, u64>,
}

impl Actor {
    pub(super) fn sync_link_incarnations(&mut self) {
        self.links
            .incarnations
            .retain(|ch, _| self.layers.contains_key(ch));
        let mut recovered = vec![];
        for (channel, view) in &self.layers {
            if let Some(inc) = view.active_incarnation
                && self
                    .links
                    .incarnations
                    .insert(channel.clone(), inc)
                    .is_some_and(|old| old != inc)
            {
                recovered.push(channel.clone());
            }
        }
        for channel in recovered {
            self.repush_linked_channel(&channel);
        }
    }

    pub(super) fn repush_linked_channel(&mut self, channel: &str) {
        let ids: BTreeSet<_> = self
            .layers
            .get(channel)
            .into_iter()
            .flat_map(|v| &v.instances)
            .filter(|i| !i.cued)
            .filter_map(|i| {
                self.origin(channel, &i.instance_id)?
                    .item
                    .as_ref()
                    .map(|(id, ..)| *id)
            })
            .collect();
        for id in ids {
            let Ok(item) = self.item(id) else {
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
                &self.media_view(),
            );
            let mut keys: BTreeSet<_> = item
                .links
                .keys()
                .filter(|key| !effective.refuses(key))
                .cloned()
                .collect();
            // An image key whose typed URL is the one an instance went on with is held on that
            // instance (ADR 0177 §3.3): a frozen item must not list it as pending either.
            keys.retain(|key| {
                !effective.image_urls.get(key).is_some_and(|url| {
                    self.on_air_of(id).iter().all(|(ch, i)| {
                        self.origin(ch, &i.instance_id)
                            .is_some_and(|o| o.images.get(key) == Some(url))
                    })
                })
            });
            if !item.live_update {
                keys.retain(|key| {
                    self.on_air_of(id).iter().any(|(ch, i)| {
                        self.origin(ch, &i.instance_id)
                            .and_then(|o| o.data.get(key))
                            != effective.data.get(key)
                    })
                });
            }
            self.enqueue_keys(&item, keys);
        }
    }

    pub(super) fn enqueue_keys(&mut self, item: &RundownItem, keys: BTreeSet<String>) {
        if keys.is_empty() || self.on_air_of(item.id).is_empty() {
            return;
        }
        if !item.live_update {
            self.note_data_change(item, keys);
            return;
        }
        let now = Instant::now();
        let due = self
            .links
            .last_sent
            .get(&item.id)
            .map_or(now, |at| (*at + LINK_PUSH_MIN_INTERVAL).max(now));
        let entry = self
            .links
            .sends
            .entry(item.id)
            .or_insert_with(|| (BTreeSet::new(), due));
        entry.0.extend(keys);
        // A later change merges into, never postpones, the scheduled send.
        entry.1 = entry.1.min(due);
    }

    pub(super) fn linked_variable_changes(&mut self, ids: &[Uuid]) {
        let affected: Vec<_> = self
            .show
            .document()
            .items
            .iter()
            .filter_map(|item| {
                let keys: BTreeSet<_> = item
                    .links
                    .iter()
                    .filter(|(_, l)| ids.contains(&l.variable_id))
                    .map(|(key, _)| key.clone())
                    .collect();
                (!keys.is_empty()).then(|| ((**item).clone(), keys))
            })
            .collect();
        let mut image_items = vec![];
        for (item, keys) in affected {
            if self.graphic(&item.graphic).is_ok_and(|g| {
                keys.iter()
                    .any(|key| g.fields.get(key).is_some_and(|s| s.image))
            }) {
                image_items.push(item.id);
            } else {
                self.media_cache_link_warnings(&item);
            }
            self.enqueue_keys(&item, keys);
        }
        if !image_items.is_empty() {
            self.media_rebuild_links();
            self.media_schedule(&image_items);
        }
        self.publish_health();
    }

    /// Preserve an already armed boundary across actor requests, even when it has just become
    /// due. Replacing it on every score press would starve the clock timer.
    pub(super) fn sync_clock_links(&mut self) {
        let now = self.time.now().utc_us;
        let items: Vec<_> = self
            .show
            .document()
            .items
            .iter()
            .filter(|i| !self.on_air_of(i.id).is_empty())
            .cloned()
            .collect();
        let active: BTreeSet<_> = items.iter().map(|i| i.id).collect();
        self.links.sends.retain(|id, _| active.contains(id));
        self.links.last_sent.retain(|id, _| active.contains(id));
        let mut clocks = BTreeMap::new();
        for item in items {
            if !item.live_update {
                let mut keys = self
                    .links
                    .sends
                    .remove(&item.id)
                    .map(|v| v.0)
                    .unwrap_or_default();
                if let Some((typed, _)) = self.live.remove(&item.id) {
                    keys.extend(typed);
                }
                self.note_data_change(&item, keys);
            }
            for (key, link) in &item.links {
                let Some(clock) = self.variables.clock(link.variable_id).filter(|c| c.running)
                else {
                    continue;
                };
                let identity = (item.id, key.clone());
                let prior = self
                    .links
                    .clocks
                    .get(&identity)
                    .filter(|(old, format, _)| old == clock && *format == link.format);
                let due = if item.live_update {
                    prior
                        .and_then(|(_, _, due)| *due)
                        .or_else(|| next_change_server_us(clock, clock.direction, link.format, now))
                } else {
                    None
                };
                let clock = clock.clone();
                if !item.live_update && prior.is_none_or(|(_, _, due)| due.is_some()) {
                    self.note_data_change(&item, [key.clone()].into());
                }
                clocks.insert(identity, (clock, link.format, due));
            }
        }
        self.links.clocks = clocks;
    }

    pub(super) fn link_deadline(&self) -> Option<Instant> {
        let mut due = self.links.sends.values().map(|(_, at)| *at).min();
        if let Some(at) = self
            .links
            .clocks
            .values()
            .filter_map(|(_, _, due)| *due)
            .min()
        {
            let delta = (i128::from(at) - i128::from(self.time.now().utc_us)).max(1_000);
            let clock_due = Instant::now().checked_add(Duration::from_micros(
                u64::try_from(delta).unwrap_or(u64::MAX),
            ));
            due = min_opt(due, clock_due);
        }
        due
    }

    pub(super) async fn link_tick(&mut self) {
        let now = self.time.now().utc_us;
        let mut keys: BTreeMap<Uuid, BTreeSet<String>> = BTreeMap::new();
        for ((id, key), (clock, format, due)) in &mut self.links.clocks {
            if due.is_some_and(|at| at <= now) {
                keys.entry(*id).or_default().insert(key.clone());
                *due = next_change_server_us(clock, clock.direction, *format, now);
            }
        }
        for (id, keys) in keys {
            if let Ok(item) = self.item(id) {
                self.enqueue_keys(&item, keys);
            }
        }
        let due: Vec<_> = self
            .links
            .sends
            .iter()
            .filter(|(_, (_, at))| *at <= Instant::now())
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            if let Some((keys, _)) = self.links.sends.remove(&id)
                && let Err(error) = self.send_keys(id, &keys).await
            {
                tracing::warn!("linked update could not be sent: {error}");
            }
        }
    }

    pub(super) fn note_link_send(&mut self, item: Uuid) {
        let now = Instant::now();
        self.links.last_sent.insert(item, now);
        // Update now can interrupt an armed gate; its next send must respect that send too.
        if let Some((_, due)) = self.links.sends.get_mut(&item) {
            *due = now + LINK_PUSH_MIN_INTERVAL;
        }
    }
    pub(super) fn clear_link_keys(&mut self, item: Uuid) {
        self.links.sends.remove(&item);
    }
}
