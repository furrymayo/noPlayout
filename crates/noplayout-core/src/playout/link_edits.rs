//! Undoable binding/presentation edits and atomic linked-field typing (ADR 0174).
use super::*;
use crate::playout::PlayoutHandle;
use crate::show::{ItemLink, LinkFieldEdit};
use noplayout_datasource::format;
use noplayout_datasource::{LinkFormat, VariableValue};

pub(in crate::playout) enum Request {
    Put(Uuid, String, Uuid, Option<LinkFormat>, Reply<Change>),
    Delete(Uuid, String, Reply<Change>),
    Hidden(Uuid, Vec<String>, Reply<Change>),
}
impl PlayoutHandle {
    pub async fn item_link_put(
        &self,
        item: Uuid,
        field: &str,
        variable: Uuid,
        format: Option<LinkFormat>,
    ) -> Result<Change, PlayoutError> {
        self.ask(|r| Msg::Links(Request::Put(item, field.into(), variable, format, r)))
            .await
    }
    pub async fn item_link_delete(&self, item: Uuid, field: &str) -> Result<Change, PlayoutError> {
        self.ask(|r| Msg::Links(Request::Delete(item, field.into(), r)))
            .await
    }
    pub async fn item_hidden_actions(
        &self,
        item: Uuid,
        actions: Vec<String>,
    ) -> Result<Change, PlayoutError> {
        self.ask(|r| Msg::Links(Request::Hidden(item, actions, r)))
            .await
    }
}
impl Actor {
    pub(super) async fn handle_links(&mut self, request: Request) {
        match request {
            Request::Put(item, field, variable, format, reply) => {
                let result = self.put_link(item, field, variable, format).await;
                let _ = reply.send(result);
            }
            Request::Delete(item, field, reply) => {
                let result = self.delete_link(item, field).await;
                let _ = reply.send(result);
            }
            Request::Hidden(item, actions, reply) => {
                let result = self.hidden_actions(item, actions).await;
                let _ = reply.send(result);
            }
        }
    }
    async fn put_link(
        &mut self,
        id: Uuid,
        key: String,
        variable_id: Uuid,
        requested: Option<LinkFormat>,
    ) -> Result<Change, PlayoutError> {
        self.ensure_no_restore()?;
        let item = self.item(id)?;
        let graphic = self.graphic(&item.graphic)?;
        let spec = graphic
            .fields
            .get(&key)
            .ok_or_else(|| PlayoutError::invalid(format!("This graphic has no field “{key}”.")))?;
        let field = spec
            .field
            .as_ref()
            .ok_or_else(|| PlayoutError::invalid("Lists and groups can't be linked yet."))?;
        let variable = self
            .variables
            .by_id(variable_id)
            .ok_or_else(|| PlayoutError::invalid("That variable isn't in this show."))?;
        if let Some(reason) = format::incompatible_reason(variable.data.variable_type(), field.kind)
        {
            return Err(PlayoutError::invalid(reason));
        }
        let formats = format::formats(variable.data.variable_type(), field.kind);
        let format = requested.unwrap_or(formats[0]);
        if !formats.contains(&format) {
            return Err(PlayoutError::invalid("That format doesn't fit this field."));
        }
        self.edit(Edit::SetLinkedFields {
            fields: vec![LinkFieldEdit {
                item_id: id,
                field_key: key,
                link: Some(ItemLink {
                    variable_id,
                    format,
                }),
                value: None,
            }],
        })
        .await
    }
    async fn delete_link(&mut self, id: Uuid, key: String) -> Result<Change, PlayoutError> {
        self.ensure_no_restore()?;
        let item = self.item(id)?;
        let now = self.time.now().utc_us;
        let fields = if item.links.contains_key(&key) {
            vec![self.unlinked_field(&item, &key, now)]
        } else {
            vec![]
        };
        self.convert_links(fields, now).await
    }
    /// Invalid/missing graphics keep the typed value, just like any unresolved link.
    fn unlinked_field(&mut self, item: &RundownItem, key: &str, now: i64) -> LinkFieldEdit {
        let fields = self
            .graphic(&item.graphic)
            .map(|g| g.fields.clone())
            .unwrap_or_default();
        // The typed-level value: a linked URL is baked as the URL, never as `/media/…`.
        let effective = effective_data(
            item,
            &self.variables,
            now,
            &fields,
            &crate::playout::effective::NoMedia,
        );
        LinkFieldEdit {
            item_id: item.id,
            field_key: key.into(),
            link: None,
            value: effective.data.get(key).cloned(),
        }
    }
    async fn convert_links(
        &mut self,
        fields: Vec<LinkFieldEdit>,
        now: i64,
    ) -> Result<Change, PlayoutError> {
        let edit = Edit::SetLinkedFields { fields };
        self.capped(&edit)?;
        let before = self.show.document().clone();
        let change = self.show.apply(edit)?;
        self.after_change_at(&before, &change, now).await;
        Ok(change)
    }
    async fn hidden_actions(
        &mut self,
        id: Uuid,
        actions: Vec<String>,
    ) -> Result<Change, PlayoutError> {
        self.ensure_no_restore()?;
        let item = self.item(id)?;
        let graphic = self.graphic(&item.graphic)?;
        let mut seen = BTreeSet::new();
        let mut unique = vec![];
        for action in actions {
            if graphic.action(&action).is_none() {
                return Err(PlayoutError::invalid(wording::fill(
                    wording::NO_SUCH_ACTION,
                    &[("id", &action)],
                )));
            }
            if seen.insert(action.clone()) {
                unique.push(action);
            }
        }
        self.edit(Edit::SetHiddenActions {
            item_id: id,
            actions: unique,
        })
        .await
    }
    pub(super) async fn delete_linked_variable(
        &mut self,
        remote: &str,
    ) -> Result<variables::VariableDeleted, PlayoutError> {
        self.ensure_no_restore()?;
        let id = self.variables.get(remote)?.id;
        let items = self.show.document().items.clone();
        let now = self.time.now();
        let mut fields = vec![];
        let mut unlinked = vec![];
        for item in items {
            for (key, link) in &item.links {
                if link.variable_id != id {
                    continue;
                }
                fields.push(self.unlinked_field(&item, key, now.utc_us));
                unlinked.push(variables::UnlinkedField {
                    item_id: item.id,
                    field_key: key.clone(),
                });
            }
        }
        let mut store = self.variables.clone();
        let mutation = store.delete(remote)?;
        // Conversion is one edit while the old store is still present. Effective before/after
        // values match, so after_change sends nothing. Deletion then cannot invalidate links.
        self.convert_links(fields, now.utc_us).await?;
        self.variables = store;
        self.variable_changes(mutation.changed, &now)?;
        self.persist_variables()?;
        let result = variables::VariableDeleted { id, unlinked };
        self.emit(EventKind::VariableDeleted, json!(result));
        Ok(result)
    }

    /// Generic edit messages cannot bypass the data-panel/HTTP linked-typing rule.
    pub(super) async fn edit_input(&mut self, edit: Edit) -> Result<Change, PlayoutError> {
        match edit {
            Edit::PatchData {
                item_id,
                field,
                value,
            } => self.edit_data(item_id, field, value).await,
            Edit::SetData { item_id, data } => {
                let item = self.item(item_id)?;
                let keys: BTreeSet<_> = item.data.keys().chain(data.keys()).cloned().collect();
                let fields = keys
                    .into_iter()
                    .map(|k| {
                        let v = data.get(&k).cloned();
                        (k, v)
                    })
                    .collect();
                self.edit_data_many(item_id, fields).await
            }
            edit @ Edit::ResetData { .. } => {
                self.ensure_no_restore()?;
                self.edit(edit).await
            }
            edit => self.edit(edit).await,
        }
    }

    /// Stage every field's caps, parse and store set before committing either document or
    /// variables. A linked field's typed fallback is never replaced by typing.
    pub(super) async fn typed_fields(
        &mut self,
        id: Uuid,
        fields: Vec<(String, Option<Value>)>,
    ) -> Result<Change, PlayoutError> {
        self.ensure_no_restore()?;
        let item = self.item(id)?;
        let mut store = self.variables.clone();
        let mut typed = vec![];
        let mut changed = BTreeSet::new();
        let mut errors = vec![];
        let now = self.time.now();
        let wall = variables::wall_ms();
        for (key, value) in fields {
            let staged = (|| -> Result<(), PlayoutError> {
                self.capped(&Edit::PatchData {
                    item_id: id,
                    field: key.clone(),
                    value: value.clone(),
                })?;
                if let Some(link) = item.links.get(&key) {
                    let variable = store.by_id(link.variable_id).ok_or_else(|| {
                        PlayoutError::invalid("That variable isn't in this show.")
                    })?;
                    let parsed = format::parse_for_variable(
                        value.as_ref().unwrap_or(&Value::Null),
                        link.format,
                        variable,
                    )
                    .map_err(|e| PlayoutError::invalid(e.to_string()))?;
                    let remote = variable.remote_name.clone();
                    let input = match parsed {
                        VariableValue::Clock(ms) => json!({"ms": ms}),
                        VariableValue::Number(n) => json!(n),
                        VariableValue::Text(s) => json!(s),
                        VariableValue::YesNo(b) => json!(b),
                    };
                    changed.extend(store.set(&remote, input, now.utc_us, wall)?.changed);
                } else {
                    typed.push((key.clone(), value));
                }
                Ok(())
            })();
            if let Err(error) = staged {
                errors.push(FieldError {
                    path: format!("/data/{}", key.replace('~', "~0").replace('/', "~1")),
                    message: error.message,
                });
            }
        }
        if let Some(first) = errors.first() {
            return Err(PlayoutError::invalid(first.message.clone()).with_fields(errors));
        }
        let edit = if typed.len() == 1 {
            let (field, value) = typed.remove(0);
            Edit::PatchData {
                item_id: id,
                field,
                value,
            }
        } else {
            let mut data = item.data.clone();
            for (key, value) in typed {
                match value {
                    Some(value) => {
                        data.insert(key, value);
                    }
                    None => {
                        data.remove(&key);
                    }
                }
            }
            Edit::SetData { item_id: id, data }
        };
        self.capped(&edit)?;
        // Validation of the saved variable list cannot fail after these staged operations.
        let before = self.show.document().clone();
        let change = match edit {
            Edit::PatchData {
                item_id,
                field,
                value,
            } => self
                .show
                .edit_data_field(item_id, field, value, self.started.elapsed())?,
            edit => self.show.apply(edit)?,
        };
        self.variables = store;
        self.variable_changes(changed.into_iter().collect(), &now)?;
        self.after_change(&before, &change).await;
        Ok(change)
    }
}
