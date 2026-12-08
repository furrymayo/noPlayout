//! Show-variable actor seam (ADR 0171–0173). No link resolution or on-air sends in S1-store.
use super::{Actor, Msg, Reply};
use crate::playout::{ErrorKind, EventKind, PlayoutError, PlayoutHandle};
use crate::time::Ts;
use noplayout_datasource::{
    ClockDirection, Variable, VariableData, VariableDraft, VariableError, VariablePatch,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum VariableViewData {
    Number {
        start: i64,
        value: i64,
        #[schema(required = true)]
        min: Option<i64>,
        #[schema(required = true)]
        max: Option<i64>,
        steps: Vec<i64>,
    },
    Text {
        start: String,
        value: String,
        #[serde(rename = "quickValues")]
        quick_values: Vec<String>,
    },
    YesNo {
        start: bool,
        value: bool,
    },
    Clock {
        direction: ClockDirection,
        #[serde(rename = "resetValuesMs")]
        reset_values_ms: Vec<i64>,
        #[serde(rename = "tenthsUnderMinute")]
        tenths_under_minute: bool,
        #[schema(required = true)]
        follows: Option<Uuid>,
        running: bool,
        #[serde(rename = "valueMs")]
        value_ms: i64,
        #[serde(rename = "anchorServerUs")]
        #[schema(required = true)]
        anchor_server_us: Option<i64>,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VariableView {
    pub id: Uuid,
    pub name: String,
    #[schema(required = true)]
    pub sub_label: Option<String>,
    pub remote_name: String,
    pub in_playout: bool,
    #[serde(flatten)]
    pub data: VariableViewData,
    pub display: String,
}
impl VariableView {
    fn new(v: &Variable, store: &noplayout_datasource::VariableStore, now: &Ts) -> Self {
        let data = match &v.data {
            VariableData::Number {
                start,
                value,
                min,
                max,
                steps,
            } => VariableViewData::Number {
                start: *start,
                value: *value,
                min: *min,
                max: *max,
                steps: steps.clone(),
            },
            VariableData::Text {
                start,
                value,
                quick_values,
            } => VariableViewData::Text {
                start: start.clone(),
                value: value.clone(),
                quick_values: quick_values.clone(),
            },
            VariableData::YesNo { start, value } => VariableViewData::YesNo {
                start: *start,
                value: *value,
            },
            VariableData::Clock {
                direction,
                reset_values_ms,
                tenths_under_minute,
                follows,
                running,
                value_ms,
                ..
            } => VariableViewData::Clock {
                direction: *direction,
                reset_values_ms: reset_values_ms.clone(),
                tenths_under_minute: *tenths_under_minute,
                follows: *follows,
                running: *running,
                value_ms: *value_ms,
                anchor_server_us: store
                    .clock(v.id)
                    .filter(|c| c.running)
                    .map(|c| c.anchor_server_us),
            },
        };
        Self {
            id: v.id,
            name: v.name.clone(),
            sub_label: v.sub_label.clone(),
            remote_name: v.remote_name.clone(),
            in_playout: v.in_playout,
            data,
            display: store.display(v.id, now.utc_us).unwrap_or_default(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VariablesResponse {
    pub rev: u64,
    pub server_now: Ts,
    pub variables: Vec<VariableView>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnlinkedField {
    pub item_id: Uuid,
    pub field_key: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
pub struct VariableDeleted {
    pub id: Uuid,
    pub unlinked: Vec<UnlinkedField>,
}
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
pub struct VariableAdded {
    pub value: i64,
    pub clamped: bool,
    pub variable: VariableView,
}
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VariableChanged {
    pub id: Uuid,
    pub server_now: Ts,
    pub variable: VariableView,
}
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VariablesEvent {
    pub server_now: Ts,
    pub variables: Vec<VariableView>,
}

pub(in crate::playout) enum Request {
    List(Reply<VariablesResponse>),
    Create(VariableDraft, Reply<VariableView>),
    Update(String, VariablePatch, Reply<VariableView>),
    Delete(String, Reply<VariableDeleted>),
    Set(String, Value, Reply<VariableView>),
    Add(String, i64, Reply<VariableAdded>),
    Start(String, Reply<VariableView>),
    Stop(String, Reply<VariableView>),
    Reset(String, usize, Reply<VariableView>),
    ResetAll(Reply<VariablesResponse>),
}
impl PlayoutHandle {
    pub async fn variables(&self) -> Result<VariablesResponse, PlayoutError> {
        self.ask(|r| Msg::Variables(Request::List(r))).await
    }
    pub async fn variable_create(
        &self,
        draft: VariableDraft,
    ) -> Result<VariableView, PlayoutError> {
        self.ask(|r| Msg::Variables(Request::Create(draft, r)))
            .await
    }
    pub async fn variable_update(
        &self,
        remote: &str,
        patch: VariablePatch,
    ) -> Result<VariableView, PlayoutError> {
        self.ask(|r| Msg::Variables(Request::Update(remote.into(), patch, r)))
            .await
    }
    pub async fn variable_delete(&self, remote: &str) -> Result<VariableDeleted, PlayoutError> {
        self.ask(|r| Msg::Variables(Request::Delete(remote.into(), r)))
            .await
    }
    pub async fn variable_set(
        &self,
        remote: &str,
        value: Value,
    ) -> Result<VariableView, PlayoutError> {
        self.ask(|r| Msg::Variables(Request::Set(remote.into(), value, r)))
            .await
    }
    pub async fn variable_add(&self, remote: &str, by: i64) -> Result<VariableAdded, PlayoutError> {
        self.ask(|r| Msg::Variables(Request::Add(remote.into(), by, r)))
            .await
    }
    pub async fn variable_start(&self, remote: &str) -> Result<VariableView, PlayoutError> {
        self.ask(|r| Msg::Variables(Request::Start(remote.into(), r)))
            .await
    }
    pub async fn variable_stop(&self, remote: &str) -> Result<VariableView, PlayoutError> {
        self.ask(|r| Msg::Variables(Request::Stop(remote.into(), r)))
            .await
    }
    pub async fn variable_reset(
        &self,
        remote: &str,
        to: usize,
    ) -> Result<VariableView, PlayoutError> {
        self.ask(|r| Msg::Variables(Request::Reset(remote.into(), to, r)))
            .await
    }
    pub async fn variables_reset_all(&self) -> Result<VariablesResponse, PlayoutError> {
        self.ask(|r| Msg::Variables(Request::ResetAll(r))).await
    }
}
impl From<VariableError> for PlayoutError {
    fn from(e: VariableError) -> Self {
        let message = e.to_string();
        match e {
            VariableError::NotFound(_) => Self::not_found(message),
            VariableError::Conflict(_) => Self::conflict(message),
            VariableError::Invalid { field, .. } => {
                Self::invalid(message.clone()).with_fields(vec![crate::show::ValidationError {
                    path: field,
                    message,
                }])
            }
        }
    }
}
pub(in crate::playout) fn wall_ms() -> i64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_millis()).unwrap_or(i64::MAX),
    }
}
impl Actor {
    pub(super) fn variable_views(&self, now: &Ts) -> Vec<VariableView> {
        self.variables
            .variables()
            .iter()
            .map(|v| VariableView::new(v, &self.variables, now))
            .collect()
    }
    fn variable_view(&self, id: Uuid, now: &Ts) -> VariableView {
        VariableView::new(
            self.variables
                .by_id(id)
                .expect("successful op retains its target"),
            &self.variables,
            now,
        )
    }
    fn variables_response(&self, now: Ts) -> VariablesResponse {
        VariablesResponse {
            rev: self.rev,
            variables: self.variable_views(&now),
            server_now: now,
        }
    }
    pub(super) fn emit_variables(&mut self) {
        let now = self.time.now();
        self.emit(
            EventKind::Variables,
            json!(VariablesEvent {
                variables: self.variable_views(&now),
                server_now: now
            }),
        );
    }
    fn linked(&self, id: Uuid) -> bool {
        self.show
            .document()
            .items
            .iter()
            .any(|i| i.links.values().any(|l| l.variable_id == id))
    }
    fn persist_variables(&mut self) -> Result<(), PlayoutError> {
        if self.show.store_variables(self.variables.to_persisted())? {
            self.mark_dirty();
        }
        Ok(())
    }
    fn variable_changes(&mut self, ids: Vec<Uuid>, now: &Ts) -> Result<(), PlayoutError> {
        if ids.is_empty() {
            return Ok(());
        }
        self.persist_variables()?;
        self.linked_variable_changes(&ids);
        for id in ids {
            self.emit(
                EventKind::VariableChanged,
                json!(VariableChanged {
                    id,
                    server_now: now.clone(),
                    variable: self.variable_view(id, now)
                }),
            );
        }
        Ok(())
    }
    /// One deadline for the earliest countdown. The exact zero anchor is chosen by the store,
    /// never by the timer's eventual fire time.
    pub(super) fn variable_deadline(&self) -> Option<tokio::time::Instant> {
        let at = self.variables.next_zero_server_us()?;
        let delta = (i128::from(at) - i128::from(self.time.now().utc_us)).max(0);
        tokio::time::Instant::now().checked_add(std::time::Duration::from_micros(
            u64::try_from(delta).unwrap_or(u64::MAX),
        ))
    }
    pub(super) fn variable_zero(&mut self) {
        let now = self.time.now();
        let changed = self.variables.reach_zero(now.utc_us);
        if let Err(e) = self.variable_changes(changed, &now) {
            tracing::error!("variable zero could not be persisted: {e}");
        }
    }
    pub(super) fn handle_variables(&mut self, request: Request) {
        let now = self.time.now();
        let wall = wall_ms();
        match request {
            Request::List(reply) => {
                let _ = reply.send(Ok(self.variables_response(now)));
            }
            Request::Create(draft, reply) => {
                let result = self
                    .variables
                    .create(draft, Uuid::now_v7(), now.utc_us, wall)
                    .map_err(PlayoutError::from)
                    .and_then(|m| {
                        self.variable_changes(m.changed, &now)?;
                        Ok(self.variable_view(m.id, &now))
                    });
                let _ = reply.send(result);
            }
            Request::Update(remote, patch, reply) => {
                let linked: std::collections::HashSet<_> = self
                    .show
                    .document()
                    .items
                    .iter()
                    .flat_map(|i| i.links.values().map(|l| l.variable_id))
                    .collect();
                let result = self
                    .variables
                    .update(&remote, patch, &|id| linked.contains(&id), now.utc_us, wall)
                    .map_err(PlayoutError::from)
                    .and_then(|m| {
                        self.variable_changes(m.changed, &now)?;
                        Ok(self.variable_view(m.id, &now))
                    });
                let _ = reply.send(result);
            }
            Request::Delete(remote, reply) => {
                let result = (|| {
                    let id = self.variables.get(&remote)?.id;
                    if self.linked(id) {
                        return Err(PlayoutError::new(
                            ErrorKind::NotImplemented,
                            crate::playout::wording::LINKED_DELETE_PENDING,
                        ));
                    }
                    let m = self.variables.delete(&remote)?;
                    self.variable_changes(m.changed, &now)?;
                    self.persist_variables()?;
                    let result = VariableDeleted {
                        id,
                        unlinked: vec![],
                    };
                    self.emit(EventKind::VariableDeleted, json!(result));
                    Ok(result)
                })();
                let _ = reply.send(result);
            }
            Request::Add(remote, by, reply) => {
                let result = self
                    .variables
                    .add(&remote, by)
                    .map_err(PlayoutError::from)
                    .and_then(|a| {
                        self.variable_changes(a.mutation.changed, &now)?;
                        Ok(VariableAdded {
                            value: a.value,
                            clamped: a.clamped,
                            variable: self.variable_view(a.mutation.id, &now),
                        })
                    });
                let _ = reply.send(result);
            }
            Request::Set(remote, value, reply) => {
                let result = self
                    .variables
                    .set(&remote, value, now.utc_us, wall)
                    .map_err(PlayoutError::from)
                    .and_then(|m| {
                        self.variable_changes(m.changed, &now)?;
                        Ok(self.variable_view(m.id, &now))
                    });
                let _ = reply.send(result);
            }
            Request::Start(remote, reply) => {
                let result = self
                    .variables
                    .start(&remote, now.utc_us, wall)
                    .map_err(PlayoutError::from)
                    .and_then(|m| {
                        self.variable_changes(m.changed, &now)?;
                        Ok(self.variable_view(m.id, &now))
                    });
                let _ = reply.send(result);
            }
            Request::Stop(remote, reply) => {
                let result = self
                    .variables
                    .stop(&remote, now.utc_us)
                    .map_err(PlayoutError::from)
                    .and_then(|m| {
                        self.variable_changes(m.changed, &now)?;
                        Ok(self.variable_view(m.id, &now))
                    });
                let _ = reply.send(result);
            }
            Request::Reset(remote, to, reply) => {
                let result = self
                    .variables
                    .reset(&remote, to, now.utc_us, wall)
                    .map_err(PlayoutError::from)
                    .and_then(|m| {
                        self.variable_changes(m.changed, &now)?;
                        Ok(self.variable_view(m.id, &now))
                    });
                let _ = reply.send(result);
            }
            Request::ResetAll(reply) => {
                self.variables.reset_all(now.utc_us, wall);
                let result = self.persist_variables().map(|()| {
                    let ids = self
                        .variables
                        .variables()
                        .iter()
                        .map(|v| v.id)
                        .collect::<Vec<_>>();
                    self.linked_variable_changes(&ids);
                    self.emit_variables();
                    self.variables_response(now)
                });
                let _ = reply.send(result);
            }
        }
    }
}
