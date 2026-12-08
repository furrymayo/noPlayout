use crate::*;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// A transaction result names every changed variable, including follower side effects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mutation {
    pub id: Uuid,
    pub changed: Vec<Uuid>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddResult {
    pub value: i64,
    pub clamped: bool,
    pub mutation: Mutation,
}
#[derive(Debug, Clone, Default)]
pub struct VariableStore {
    variables: Vec<Variable>,
    clocks: HashMap<Uuid, Clock>,
}
impl VariableStore {
    pub fn from_persisted(
        saved: Vec<Variable>,
        wall_utc_ms: i64,
        server_us: i64,
    ) -> Result<Self, VariableError> {
        validate(&saved)?;
        let mut clocks = HashMap::new();
        for v in &saved {
            if let VariableData::Clock {
                direction,
                running,
                value_ms,
                anchor_utc_ms,
                ..
            } = v.data
            {
                clocks.insert(
                    v.id,
                    Clock::from_persisted(
                        direction,
                        running,
                        value_ms,
                        anchor_utc_ms,
                        wall_utc_ms,
                        server_us,
                    ),
                );
            }
        }
        let mut store = Self {
            variables: saved,
            clocks,
        };
        store.sync();
        Ok(store)
    }
    pub fn variables(&self) -> &[Variable] {
        &self.variables
    }
    pub fn to_persisted(&self) -> Vec<Variable> {
        self.variables.clone()
    }
    pub fn get(&self, remote: &str) -> Result<&Variable, VariableError> {
        self.variables
            .iter()
            .find(|v| v.remote_name == remote)
            .ok_or_else(|| VariableError::NotFound(remote.into()))
    }
    pub fn by_id(&self, id: Uuid) -> Option<&Variable> {
        self.variables.iter().find(|v| v.id == id)
    }
    pub fn clock(&self, id: Uuid) -> Option<&Clock> {
        self.clocks.get(&id)
    }
    pub fn display(&self, id: Uuid, server_us: i64) -> Option<String> {
        let v = self.by_id(id)?;
        Some(match &v.data {
            VariableData::Number { value, .. } => value.to_string(),
            VariableData::Text { value, .. } => value.clone(),
            VariableData::YesNo { value, .. } => if *value { "Yes" } else { "No" }.into(),
            VariableData::Clock {
                direction,
                tenths_under_minute,
                ..
            } => clock::display(
                self.clocks[&id].value_us(server_us),
                *direction,
                *tenths_under_minute,
            ),
        })
    }
    /// Identity generation stays outside this pure crate. The supplied fallback is used only
    /// when the caller didn't request an undo id.
    pub fn create(
        &mut self,
        draft: VariableDraft,
        generated_id: Uuid,
        server_us: i64,
        wall_ms: i64,
    ) -> Result<Mutation, VariableError> {
        let id = draft.id.unwrap_or(generated_id);
        let used = self
            .variables
            .iter()
            .map(|v| v.remote_name.clone())
            .collect();
        let variable = Variable {
            id,
            name: draft.name.trim().into(),
            sub_label: draft.sub_label,
            remote_name: draft
                .remote_name
                .unwrap_or_else(|| remote_name(&draft.name, &used)),
            in_playout: draft.in_playout,
            data: draft.settings.into_data(),
        };
        let mut staged = self.clone();
        if let VariableData::Clock {
            direction,
            value_ms,
            ..
        } = variable.data
        {
            staged.clocks.insert(
                id,
                Clock::from_persisted(direction, false, value_ms, None, wall_ms, server_us),
            );
        }
        staged.variables.push(variable);
        // Validate identity before an optional set can accidentally target an existing id.
        validate(&staged.variables)?;
        if let Some(value) = draft.value {
            staged.set_id(id, value, server_us, wall_ms)?;
        }
        validate(&staged.variables)?;
        *self = staged;
        Ok(Mutation {
            id,
            changed: vec![id],
        })
    }
    pub fn update(
        &mut self,
        remote: &str,
        patch: VariablePatch,
        linked: &dyn Fn(Uuid) -> bool,
        server_us: i64,
        wall_ms: i64,
    ) -> Result<Mutation, VariableError> {
        let id = self.get(remote)?.id;
        let mut staged = self.clone();
        let index = staged.variables.iter().position(|v| v.id == id).unwrap();
        let old = staged.variables[index].clone();
        let changed_type = patch
            .variable_type
            .is_some_and(|t| t != old.data.variable_type());
        if changed_type && linked(id) {
            return Err(VariableError::invalid(
                "type",
                "Fields are linked to this variable, so its type can't change. Make a new variable instead.",
            ));
        }
        let v = &mut staged.variables[index];
        if let Some(name) = patch.name {
            v.name = name.trim().into();
        }
        if let Some(label) = patch.sub_label {
            v.sub_label = label;
        }
        if let Some(remote) = patch.remote_name {
            v.remote_name = remote;
        }
        if let Some(in_playout) = patch.in_playout {
            v.in_playout = in_playout;
        }
        if changed_type {
            v.data = match patch.variable_type.unwrap() {
                VariableType::Number => VariableSettings::Number {
                    start: 0,
                    min: None,
                    max: None,
                    steps: vec![-1, 1, 2, 3],
                },
                VariableType::Text => VariableSettings::Text {
                    start: String::new(),
                    quick_values: vec![],
                },
                VariableType::YesNo => VariableSettings::YesNo { start: false },
                VariableType::Clock => VariableSettings::Clock {
                    direction: ClockDirection::Down,
                    reset_values_ms: vec![0],
                    tenths_under_minute: true,
                    follows: None,
                },
            }
            .into_data();
            staged.clocks.remove(&id);
        }
        let invalid_settings =
            VariableError::invalid("type", "Those settings don't fit this variable type.");
        let has_number = patch.min.is_some() || patch.max.is_some() || patch.steps.is_some();
        let has_clock = patch.direction.is_some()
            || patch.reset_values_ms.is_some()
            || patch.tenths_under_minute.is_some()
            || patch.follows.is_some();
        let t = v.data.variable_type();
        if (has_number && t != VariableType::Number)
            || (has_clock && t != VariableType::Clock)
            || (patch.quick_values.is_some() && t != VariableType::Text)
            || (patch.start.is_some() && t == VariableType::Clock)
        {
            return Err(invalid_settings);
        }
        match &mut v.data {
            VariableData::Number {
                start,
                value,
                min,
                max,
                steps,
            } => {
                if let Some(s) = patch.start {
                    *start = s
                        .as_i64()
                        .ok_or_else(|| VariableError::invalid("start", "Type a whole number."))?;
                }
                if let Some(m) = patch.min {
                    *min = m;
                }
                if let Some(m) = patch.max {
                    *max = m;
                }
                if let Some(s) = patch.steps {
                    *steps = s;
                }
                if min.zip(*max).is_some_and(|(a, b)| a > b) {
                    return Err(VariableError::invalid(
                        "min",
                        "Lowest can't be more than Highest.",
                    ));
                }
                *value = clamp(*value, *min, *max);
                if changed_type {
                    *value = *start;
                }
            }
            VariableData::Text {
                start,
                value,
                quick_values,
            } => {
                if let Some(s) = patch.start {
                    *start = s
                        .as_str()
                        .ok_or_else(|| VariableError::invalid("start", "Type some text."))?
                        .into();
                }
                if let Some(q) = patch.quick_values {
                    *quick_values = q;
                }
                if changed_type {
                    *value = start.clone();
                }
            }
            VariableData::YesNo { start, value } => {
                if let Some(s) = patch.start {
                    *start = s
                        .as_bool()
                        .ok_or_else(|| VariableError::invalid("start", "Choose Yes or No."))?;
                }
                if changed_type {
                    *value = *start;
                }
            }
            VariableData::Clock {
                direction,
                reset_values_ms,
                tenths_under_minute,
                follows,
                value_ms,
                ..
            } => {
                if let Some(d) = patch.direction {
                    *direction = d;
                }
                if let Some(r) = patch.reset_values_ms {
                    *reset_values_ms = r;
                }
                if let Some(t) = patch.tenths_under_minute {
                    *tenths_under_minute = t;
                }
                if let Some(f) = patch.follows {
                    *follows = f;
                }
                if changed_type {
                    *value_ms = reset_values_ms.first().copied().unwrap_or(0);
                    staged.clocks.insert(
                        id,
                        Clock::from_persisted(
                            *direction, false, *value_ms, None, wall_ms, server_us,
                        ),
                    );
                } else if let Some(d) = patch.direction {
                    let c = staged.clocks.get_mut(&id).unwrap();
                    // Re-anchor at the operation's timestamp when direction changes.
                    let now_ms = c.value_ms(server_us);
                    c.direction = d;
                    c.set(now_ms, server_us, wall_ms);
                }
            }
        }
        staged.sync();
        validate(&staged.variables)?;
        let mut order_changed = false;
        if let Some(to) = patch.order {
            if to >= staged.variables.len() {
                return Err(VariableError::invalid(
                    "order",
                    format!("Use a position from 0 to {}.", staged.variables.len() - 1),
                ));
            }
            order_changed = index != to;
            let v = staged.variables.remove(index);
            staged.variables.insert(to, v);
        }
        let changed =
            order_changed || staged.by_id(id) != Some(&old) || staged.clock(id) != self.clock(id);
        *self = staged;
        Ok(Mutation {
            id,
            changed: if changed { vec![id] } else { vec![] },
        })
    }
    pub fn delete(&mut self, remote: &str) -> Result<Mutation, VariableError> {
        let id = self.get(remote)?.id;
        // A referenced leader cannot disappear before its followers' settings are cleared.
        let mut changed = Vec::new();
        for v in &mut self.variables {
            if let VariableData::Clock { follows, .. } = &mut v.data
                && *follows == Some(id)
            {
                *follows = None;
                changed.push(v.id);
            }
        }
        self.variables.retain(|v| v.id != id);
        self.clocks.remove(&id);
        Ok(Mutation { id, changed })
    }
    pub fn set(
        &mut self,
        remote: &str,
        input: serde_json::Value,
        server_us: i64,
        wall_ms: i64,
    ) -> Result<Mutation, VariableError> {
        let id = self.get(remote)?.id;
        let mut staged = self.clone();
        staged.set_id(id, input, server_us, wall_ms)?;
        validate(&staged.variables)?;
        let changed = self.by_id(id) != staged.by_id(id) || self.clock(id) != staged.clock(id);
        *self = staged;
        Ok(Mutation {
            id,
            changed: if changed { vec![id] } else { vec![] },
        })
    }
    fn set_id(
        &mut self,
        id: Uuid,
        input: serde_json::Value,
        server_us: i64,
        wall_ms: i64,
    ) -> Result<(), VariableError> {
        let v = self.by_id(id).unwrap();
        let f = if v.data.variable_type() == VariableType::Clock {
            LinkFormat::MssTenths
        } else {
            LinkFormat::Identity
        };
        let value = format::parse_for_variable(&input, f, v)
            .map_err(|e| VariableError::invalid("value", e.to_string()))?;
        let v = self.variables.iter_mut().find(|v| v.id == id).unwrap();
        match (&mut v.data, value) {
            (VariableData::Number { value, .. }, VariableValue::Number(n)) => *value = n,
            (VariableData::Text { value, .. }, VariableValue::Text(s)) => *value = s,
            (VariableData::YesNo { value, .. }, VariableValue::YesNo(b)) => *value = b,
            (VariableData::Clock { direction, .. }, VariableValue::Clock(ms)) => {
                if *direction == ClockDirection::Down && ms < 0 {
                    return Err(VariableError::invalid("value", "Lowest is 0"));
                }
                self.clocks
                    .get_mut(&id)
                    .unwrap()
                    .set(ms, server_us, wall_ms);
            }
            _ => unreachable!(),
        }
        self.sync();
        Ok(())
    }
    pub fn add(&mut self, remote: &str, by: i64) -> Result<AddResult, VariableError> {
        let id = self.get(remote)?.id;
        let v = self.variables.iter_mut().find(|v| v.id == id).unwrap();
        let VariableData::Number {
            value, min, max, ..
        } = &mut v.data
        else {
            return Err(VariableError::invalid("type", "Add works on numbers only."));
        };
        let previous = *value;
        let (sum, overflow) = value.overflowing_add(by);
        let sum = if overflow {
            if by > 0 { i64::MAX } else { i64::MIN }
        } else {
            sum
        };
        *value = clamp(sum, *min, *max);
        Ok(AddResult {
            value: *value,
            clamped: overflow || *value != sum,
            mutation: Mutation {
                id,
                changed: if previous != *value { vec![id] } else { vec![] },
            },
        })
    }
    pub fn start(
        &mut self,
        remote: &str,
        server_us: i64,
        wall_ms: i64,
    ) -> Result<Mutation, VariableError> {
        self.run_op(remote, true, server_us, wall_ms)
    }
    pub fn stop(&mut self, remote: &str, server_us: i64) -> Result<Mutation, VariableError> {
        self.run_op(remote, false, server_us, 0)
    }
    fn run_op(
        &mut self,
        remote: &str,
        start: bool,
        server_us: i64,
        wall_ms: i64,
    ) -> Result<Mutation, VariableError> {
        let id = self.get(remote)?.id;
        if !self.clocks.contains_key(&id) {
            return Err(VariableError::invalid(
                "type",
                if start {
                    "Start works on clocks only."
                } else {
                    "Stop works on clocks only."
                },
            ));
        }
        let followers: Vec<_> = self.variables.iter().filter(|v| matches!(v.data, VariableData::Clock {follows: Some(target), ..} if target == id)).map(|v| v.id).collect();
        let mut changed = vec![];
        for target in std::iter::once(id).chain(followers) {
            let c = self.clocks.get_mut(&target).unwrap();
            if if start {
                c.start(server_us, wall_ms)
            } else {
                c.stop(server_us)
            } {
                changed.push(target);
            }
        }
        self.sync();
        Ok(Mutation { id, changed })
    }
    pub fn reset(
        &mut self,
        remote: &str,
        to: usize,
        server_us: i64,
        wall_ms: i64,
    ) -> Result<Mutation, VariableError> {
        let v = self.get(remote)?;
        let VariableData::Clock {
            reset_values_ms, ..
        } = &v.data
        else {
            return Err(VariableError::invalid(
                "type",
                "Reset works on clocks only.",
            ));
        };
        let ms = reset_values_ms.get(to).ok_or_else(|| {
            let n = reset_values_ms.len();
            VariableError::invalid(
                "to",
                format!("This clock has {n} reset values: use 0 to {}.", n - 1),
            )
        })?;
        self.set(remote, serde_json::json!({"ms": ms}), server_us, wall_ms)
    }
    pub fn reset_all(&mut self, server_us: i64, wall_ms: i64) {
        for v in &mut self.variables {
            match &mut v.data {
                VariableData::Number { start, value, .. } => *value = *start,
                VariableData::Text { start, value, .. } => *value = start.clone(),
                VariableData::YesNo { start, value } => *value = *start,
                VariableData::Clock {
                    reset_values_ms, ..
                } => {
                    let c = self.clocks.get_mut(&v.id).unwrap();
                    c.stop(server_us);
                    c.set(reset_values_ms[0], server_us, wall_ms);
                }
            }
        }
        self.sync();
    }
    pub fn next_zero_server_us(&self) -> Option<i64> {
        self.clocks
            .values()
            .filter_map(Clock::next_zero_server_us)
            .min()
    }
    pub fn reach_zero(&mut self, server_us: i64) -> Vec<Uuid> {
        let mut changed = Vec::new();
        // Document order makes simultaneous zero events deterministic.
        for v in &self.variables {
            if let Some(c) = self.clocks.get_mut(&v.id)
                && c.reach_zero(server_us)
            {
                changed.push(v.id);
            }
        }
        self.sync();
        changed
    }
    fn sync(&mut self) {
        for v in &mut self.variables {
            if let VariableData::Clock {
                value_ms,
                running,
                anchor_utc_ms,
                ..
            } = &mut v.data
            {
                let c = &self.clocks[&v.id];
                *value_ms = c.anchor_value_ms();
                *running = c.running;
                *anchor_utc_ms = c.anchor_utc_ms;
            }
        }
    }
}
fn clamp(value: i64, min: Option<i64>, max: Option<i64>) -> i64 {
    value
        .max(min.unwrap_or(i64::MIN))
        .min(max.unwrap_or(i64::MAX))
}
fn validate(vars: &[Variable]) -> Result<(), VariableError> {
    validate_variables(vars)
        .into_iter()
        .next()
        .map_or(Ok(()), Err)
}

/// Linked-id set helper for callers that already walked the document's links.
pub fn linked_ids(ids: impl IntoIterator<Item = Uuid>) -> HashSet<Uuid> {
    ids.into_iter().collect()
}
