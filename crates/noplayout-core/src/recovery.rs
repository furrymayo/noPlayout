//! Engine-owned recovery declarations and pure per-copy diagnostics (E-052/058/059).
use crate::{hostbus::wire::Method, time::Ts};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const SIDECAR: &str = "noplayout.recovery.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Declaration {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    time: Option<TimeDeclaration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recovery: Option<Restore>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum TimeDeclaration {
    None(NoTime),
    Timers(Timers),
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum NoTime {
    #[serde(rename = "none")]
    None,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Timers {
    timers: Vec<Timer>,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Restore {
    #[serde(rename = "checkpoint")]
    Checkpoint,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Timer {
    pub id: String,
    pub kind: TimerKind,
    pub label: String,
    pub started_by: Starts,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TimerKind {
    Clock,
    Timer,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Starts {
    #[serde(default)]
    pub actions: Vec<ActionTrigger>,
    #[serde(default)]
    pub data_true: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ActionTrigger {
    Id(String),
    Conditional(ConditionalAction),
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ConditionalAction {
    pub id: String,
    pub payload_gt: BTreeMap<String, f64>,
}
impl Declaration {
    pub fn parse(value: Value) -> Result<Self> {
        let d: Self = serde_json::from_value(value.clone())?;
        ensure!(
            d.time.is_some() || d.recovery.is_some(),
            "empty recovery declaration"
        );
        ensure!(
            !value.get("time").is_some_and(Value::is_null)
                && !value.get("recovery").is_some_and(Value::is_null),
            "null recovery declaration"
        );
        let mut ids = BTreeSet::new();
        if let Some(TimeDeclaration::Timers(t)) = &d.time {
            ensure!(
                !t.timers.is_empty(),
                "empty timers declaration; use time:none"
            );
            for timer in &t.timers {
                ensure!(
                    !timer.id.is_empty() && !timer.label.is_empty() && ids.insert(&timer.id),
                    "empty or duplicate timer id/label"
                );
                ensure!(
                    !timer.started_by.actions.is_empty() || !timer.started_by.data_true.is_empty(),
                    "timer has no entry points"
                );
                ensure!(
                    timer.started_by.data_true.iter().all(|s| !s.is_empty()),
                    "empty data trigger"
                );
                for a in &timer.started_by.actions {
                    match a {
                        ActionTrigger::Id(id) => ensure!(!id.is_empty(), "empty action id"),
                        ActionTrigger::Conditional(c) => ensure!(
                            !c.id.is_empty()
                                && c.payload_gt.len() == 1
                                && c.payload_gt
                                    .iter()
                                    .all(|(k, v)| !k.is_empty() && v.is_finite()),
                            "payloadGt requires one numeric field threshold"
                        ),
                    }
                }
            }
        }
        Ok(d)
    }
    pub fn checkpoint(&self) -> bool {
        self.recovery == Some(Restore::Checkpoint)
    }
    pub fn timers(&self) -> Vec<Timer> {
        match &self.time {
            Some(TimeDeclaration::None(_)) => vec![],
            Some(TimeDeclaration::Timers(t)) => t.timers.clone(),
            None if self.checkpoint() => vec![],
            None => vec![Timer {
                id: "self".into(),
                kind: TimerKind::Timer,
                label: "own timing".into(),
                started_by: Starts {
                    actions: vec![ActionTrigger::Id("load".into())],
                    data_true: vec![],
                },
            }],
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeclarationSource {
    Implicit,
    Manifest,
    Sidecar,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedDeclaration {
    pub declaration: Declaration,
    pub source: DeclarationSource,
    pub graphic_name: String,
}
impl Default for ResolvedDeclaration {
    fn default() -> Self {
        Self {
            declaration: Declaration::default(),
            source: DeclarationSource::Implicit,
            graphic_name: "Graphic".into(),
        }
    }
}

/// Validate ALL entries, not just the imported graphic; malformed declarations fail import.
pub fn sidecar(bytes: &[u8]) -> Result<BTreeMap<String, Declaration>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Sidecar {
        version: u64,
        graphics: BTreeMap<String, Value>,
    }
    let raw: Sidecar = serde_json::from_slice(bytes)?;
    ensure!(raw.version == 1, "unsupported recovery sidecar version");
    raw.graphics
        .into_iter()
        .map(|(id, v)| {
            ensure!(!id.is_empty(), "empty graphic id");
            Ok((id, Declaration::parse(v)?))
        })
        .collect()
}

pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}
impl Timer {
    pub fn matches(&self, method: Method, params: &Value, data: &Value) -> bool {
        if matches!(method, Method::Load | Method::UpdateAction)
            && self
                .started_by
                .data_true
                .iter()
                .any(|key| truthy(&data[key]))
        {
            return true;
        }
        let id = match method {
            Method::Load => "load",
            Method::PlayAction => "playAction",
            Method::UpdateAction => "updateAction",
            Method::StopAction => "stopAction",
            Method::CustomAction => params["id"].as_str().unwrap_or(""),
            Method::Dispose => "dispose",
        };
        self.started_by.actions.iter().any(|a| match a {
            ActionTrigger::Id(a) => a == id,
            ActionTrigger::Conditional(c) => {
                c.id == id
                    && c.payload_gt.iter().any(|(field, threshold)| {
                        params["payload"][field]
                            .as_f64()
                            .is_none_or(|n| n > *threshold)
                    })
            }
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fidelity {
    Live,
    Checkpointed,
    ReplayedTimed,
    Replayed,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerFlag {
    pub timer_id: String,
    pub kind: TimerKind,
    pub label: String,
    pub exposed_at: Ts,
    /// Only a clock has a bound; a timer's replay age is diagnostic, never a bound.
    pub behind_us: Option<u64>,
    pub replay_age_us: Option<u64>,
    pub indicator: String,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyRecord {
    pub instance_id: String,
    pub generation: u64,
    pub graphic_name: String,
    pub declaration_source: DeclarationSource,
    pub declaration_indicator: &'static str,
    pub fidelity: Fidelity,
    pub rebuilt_at: Option<Ts>,
    pub timers: Vec<TimerFlag>,
}
impl CopyRecord {
    pub fn new(
        id: String,
        generation: u64,
        d: &ResolvedDeclaration,
        fidelity: Fidelity,
        rebuilt_at: Option<Ts>,
    ) -> Self {
        Self {
            instance_id: id,
            generation,
            graphic_name: d.graphic_name.clone(),
            declaration_source: d.source,
            declaration_indicator: match d.source {
                DeclarationSource::Sidecar => "recovery declared by sidecar",
                DeclarationSource::Manifest => "recovery declared by manifest",
                DeclarationSource::Implicit => "recovery undeclared",
            },
            fidelity,
            rebuilt_at,
            timers: vec![],
        }
    }
    pub fn expose(&mut self, timer: &Timer, at: &Ts) {
        if self.fidelity != Fidelity::Replayed || self.timers.iter().any(|f| f.timer_id == timer.id)
        {
            return;
        }
        let age = self
            .rebuilt_at
            .as_ref()
            .filter(|r| r.mono.run == at.mono.run)
            .map(|r| r.mono.us.saturating_sub(at.mono.us));
        // A different monotonic run cannot yield a clock bound. Never use wall-clock subtraction.
        let behind_us = (timer.kind == TimerKind::Clock).then_some(age).flatten();
        let indicator = if timer.kind == TimerKind::Clock {
            match behind_us {
                Some(us) => format!(
                    "{} {} may be up to {} behind",
                    self.graphic_name,
                    timer.label,
                    duration(us)
                ),
                None => format!("{} {} may differ", self.graphic_name, timer.label),
            }
        } else if timer.id == "self" && self.declaration_source == DeclarationSource::Implicit {
            format!("{} may differ (own timing)", self.graphic_name)
        } else {
            format!("{} {} may differ", self.graphic_name, timer.label)
        };
        self.timers.push(TimerFlag {
            timer_id: timer.id.clone(),
            kind: timer.kind,
            label: timer.label.clone(),
            exposed_at: at.clone(),
            behind_us,
            replay_age_us: age,
            indicator,
        });
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StandbyEligibility {
    Exact,
    ReadyInexact,
    #[default]
    NotReady,
}
impl StandbyEligibility {
    pub fn promotable(self) -> bool {
        self != Self::NotReady
    }
}
/// Pure policy shared by publication and promotion. Fingerprint equality cannot heal timers.
/// `current_seq` is the channel's settled seq (dispatched at least the apply grace ago, ADR 0068)
/// and `in_flight` the seqs still unanswered on the channel or committed inside the grace
/// (ADR 0079): a standby still running one of those is not behind.
pub fn eligibility(
    page: Option<&crate::hostbus::state::PageView>,
    current_seq: u64,
    control_healthy: bool,
    instances: &[crate::hostbus::state::InstanceView],
    in_flight: &[u64],
) -> StandbyEligibility {
    let Some(page) = page else {
        return StandbyEligibility::NotReady;
    };
    // Caught up: it has applied the settled seq, or (ADR 0079) it has accepted it live and every
    // seq it is still running up to there is one the channel has not finished either. A beat
    // without the progress fields (an older page, or more than 16 outstanding) has only the
    // first test, as before.
    let applied = page
        .synced_seq
        .unwrap_or(0)
        .max(page.last_applied_seq.unwrap_or(0));
    let running_the_same_actions = page
        .accepted_seq
        .zip(page.outstanding.as_deref())
        .is_some_and(|(accepted, outstanding)| {
            accepted >= current_seq
                && outstanding
                    .iter()
                    .filter(|seq| **seq <= current_seq)
                    .all(|seq| in_flight.contains(seq))
        });
    if !control_healthy
        || page.diverged
        || page.synced_seq.is_none()
        || page.last_beat.is_none()
        || page.beat_age_ms >= 500
        || (applied < current_seq && !running_the_same_actions)
        || instances.iter().any(|i| {
            !page
                .recovery
                .iter()
                .any(|r| r.instance_id == i.instance_id && r.generation == i.generation)
        })
    {
        return StandbyEligibility::NotReady;
    }
    if page.recovery.iter().any(|r| {
        !r.timers.is_empty()
            && instances
                .iter()
                .any(|i| !i.cued && i.instance_id == r.instance_id && i.generation == r.generation)
    }) {
        StandbyEligibility::ReadyInexact
    } else {
        StandbyEligibility::Exact
    }
}
pub fn standby_indicator(
    state: StandbyEligibility,
    page: Option<&crate::hostbus::state::PageView>,
    instances: &[crate::hostbus::state::InstanceView],
) -> String {
    match state {
        StandbyEligibility::Exact => "Standby: exact".into(),
        StandbyEligibility::NotReady => "Standby: rebuilding / not ready".into(),
        StandbyEligibility::ReadyInexact => {
            let flags = page
                .into_iter()
                .flat_map(|p| &p.recovery)
                .filter(|r| {
                    instances.iter().any(|i| {
                        !i.cued && i.instance_id == r.instance_id && i.generation == r.generation
                    })
                })
                .flat_map(|r| {
                    r.timers.iter().map(move |t| {
                        let bound = t
                            .behind_us
                            .map(|us| format!(" (up to {})", duration(us)))
                            .unwrap_or_default();
                        format!("{} {}{}", r.graphic_name, t.label, bound)
                    })
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("Standby: ready — not exact for {flags}")
        }
    }
}

/// The exposed-timer flags of a page's on-air (not cued) copies, by name (§2.13.3a).
pub fn onair_flags(
    page: Option<&crate::hostbus::state::PageView>,
    instances: &[crate::hostbus::state::InstanceView],
) -> Vec<String> {
    page.into_iter()
        .flat_map(|p| &p.recovery)
        .filter(|r| {
            instances
                .iter()
                .any(|i| !i.cued && i.instance_id == r.instance_id && i.generation == r.generation)
        })
        .flat_map(|r| r.timers.iter().map(|t| t.indicator.clone()))
        .collect()
}

pub fn duration(us: u64) -> String {
    let seconds = us / 1_000_000;
    if seconds >= 60 {
        format!("{} min {} s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds} s")
    }
}
