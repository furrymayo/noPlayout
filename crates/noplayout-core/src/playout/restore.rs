//! The cold-start restore offer (ADR 0122 §5; UI.md §2.6 "Graphics were on air when noPlayout
//! closed. Restore them?"): built from the open show's on-air journal at engine start, held
//! until the operator answers, never replayed on its own.

use super::error::wording;
use crate::hostbus::onair::RestoredInstance;
use crate::hostbus::state::LoadOrigin;
use crate::hostbus::wire::Method;
use serde::Serialize;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RestoreInstance {
    pub layer: u32,
    pub instance_id: String,
    /// "10 Scorebug" when the instance came from a rundown item, else "API: <graphic name>".
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take_id: Option<u16>,
    /// The last committed step (`None` after a stop or for a graphic that ended).
    pub step: Option<u64>,
    pub graphic_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RestoreChannel {
    pub channel: String,
    /// The channel runs now; a channel that does not is listed and skipped with `note`.
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub instances: Vec<RestoreInstance>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RestoreOffer {
    pub channels: Vec<RestoreChannel>,
}

impl RestoreOffer {
    /// Per channel, in id order. `graphic_name` names a graphic by its manifest URL (the
    /// library's name, else the URL's last path segment).
    pub fn build(
        live: &[RestoredInstance],
        running: impl Fn(&str) -> bool,
        graphic_name: impl Fn(&str) -> String,
    ) -> Self {
        let mut channels: BTreeMap<String, RestoreChannel> = BTreeMap::new();
        for i in live {
            // Preloads are not on air; they are not offered (TAKE preloads afresh).
            if i.cued {
                continue;
            }
            let entry = channels.entry(i.channel.clone()).or_insert_with(|| {
                let running = running(&i.channel);
                RestoreChannel {
                    channel: i.channel.clone(),
                    running,
                    note: (!running)
                        .then(|| wording::fill(wording::CHANNEL_SKIPPED, &[("n", &i.channel)])),
                    instances: vec![],
                }
            });
            let name = graphic_name(&i.graphic_url);
            let (label, item_id, take_id) = match &i.origin {
                Some(LoadOrigin {
                    item_id,
                    take_id,
                    name,
                }) => (format!("{take_id} {name}"), Some(*item_id), Some(*take_id)),
                None => (
                    wording::fill(wording::API_INSTANCE, &[("name", &name)]),
                    None,
                    None,
                ),
            };
            entry.instances.push(RestoreInstance {
                layer: i.layer,
                instance_id: i.instance_id.clone(),
                label,
                item_id,
                take_id,
                step: current_step(i),
                graphic_name: name,
            });
        }
        for c in channels.values_mut() {
            c.instances.sort_by_key(|i| i.layer);
        }
        Self {
            channels: channels.into_values().collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.channels.iter().all(|c| c.instances.is_empty())
    }
}

/// The step the journal's committed results leave the instance at, in seq order; a result the
/// engine made up at a clean stop (504, R3-9) changes nothing here.
pub fn current_step(i: &RestoredInstance) -> Option<u64> {
    let mut step = None;
    for (entry, result) in &i.journal {
        let Some(r) = result else {
            continue;
        };
        if !r.ok() {
            continue;
        }
        match entry.method {
            Method::PlayAction => step = r.current_step,
            Method::StopAction => step = None,
            _ => {}
        }
    }
    step
}
