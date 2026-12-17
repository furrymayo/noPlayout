//! Link impact (UI.md rev 5.1 §3.6, ADR 0157): for the open show, which rundown-item links on
//! one Designed graphic exist, and which would stop resolving if the draft replaced the saved
//! version. Pure; the ONLY rule source is S1's builder: `fields_from_schema` over the contract
//! projection `Document::gdd_schema()`, `format::formats` and `format::format_value`, called
//! read-only. No wording here: U2 maps the codes to W1–W7.
use crate::designed::{Document, Field};
use crate::playout::effective::{FieldMap, fields_from_schema};
use crate::show::RundownItem;
use noplayout_datasource::format::{self, FormattedValue, LinkFormat};
use noplayout_datasource::{Variable, VariableType};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// `POST /api/v1/editor/documents/{id}/link-impact` body: the unsaved draft.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkImpactRequest {
    pub draft: Document,
}

/// Which control's change stops the link (UI.md §3.6.1 table rows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BreakControl {
    /// The field id changed; `detail` is the new id.
    Id,
    /// The field's kind changed and the stored format is not in the engine's table for it (a
    /// List field always); `detail` is the stored format's wire name.
    Kind,
    /// Same kind, but the variable's CURRENT value matches no choice (label or value); `detail`
    /// is that value.
    Choices,
    /// The field is gone and nothing in the draft looks like a rename; `detail` is empty.
    Deleted,
}

/// One link on this graphic in the open show. `variable*` are `None` when the variable is gone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedUse {
    pub item_id: Uuid,
    pub item_name: String,
    pub take_id: u16,
    pub field_id: String,
    /// The saved field's label (the key when the saved version has no such field).
    pub field_label: String,
    pub variable_id: Uuid,
    pub variable_name: Option<String>,
    pub variable_type: Option<VariableType>,
    pub format: LinkFormat,
    /// Whether the link resolves with the SAVED version (Health already warns when false).
    pub resolves: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrokenUse {
    #[serde(flatten)]
    pub use_: LinkedUse,
    pub control: BreakControl,
    pub detail: String,
    /// The draft field's kind wire name (`text`, `number`, `boolean`, `colour`, `image`,
    /// `choice`, `list`) when the field still exists; `None` for id/deleted.
    pub field_kind: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkImpact {
    /// The open show; `None` when no show is open (then both lists are empty).
    pub show_id: Option<Uuid>,
    pub uses: Vec<LinkedUse>,
    pub breaks: Vec<BrokenUse>,
}

fn kind_name(field: &Field) -> &'static str {
    match field {
        Field::Text { .. } => "text",
        Field::Number { .. } => "number",
        Field::Boolean { .. } => "boolean",
        Field::Colour { .. } => "colour",
        Field::Image { .. } => "image",
        Field::Choice { .. } => "choice",
        Field::List { .. } => "list",
    }
}
fn label(field: &Field) -> &str {
    match field {
        Field::Text { label, .. }
        | Field::Number { label, .. }
        | Field::Boolean { label, .. }
        | Field::Colour { label, .. }
        | Field::Image { label, .. }
        | Field::Choice { label, .. }
        | Field::List { label, .. } => label,
    }
}
fn field<'a>(document: &'a Document, id: &str) -> Option<&'a Field> {
    document.fields.iter().find(|f| f.id() == id)
}

/// The engine's own resolution (`playout::effective::effective_data`, minus the clock's live
/// value: a clock never fails on its value, and choice matching only concerns Text variables).
fn resolves(fields: &FieldMap, key: &str, link_format: LinkFormat, variable: &Variable) -> bool {
    let Some(field) = fields.get(key).and_then(|s| s.field.as_ref()) else {
        return false;
    };
    if !format::formats(variable.data.variable_type(), field.kind).contains(&link_format) {
        return false;
    }
    matches!(
        format::format_value(variable, None, link_format, field),
        Ok(FormattedValue::Value(_))
    )
}

/// A saved field missing from the draft is a rename when exactly one NEW draft field has the
/// saved field's label and kind (an id edit in Advanced changes nothing else, ADR 0164).
fn renamed_to<'a>(saved: &Document, draft: &'a Document, key: &str) -> Option<&'a str> {
    let gone = field(saved, key)?;
    let mut candidates = draft.fields.iter().filter(|f| {
        field(saved, f.id()).is_none() && label(f) == label(gone) && kind_name(f) == kind_name(gone)
    });
    let one = candidates.next()?;
    candidates.next().is_none().then(|| one.id())
}

/// `items` are the open show's items that use this graphic; `variables` the show's variables
/// (the persisted copy is current: every change persists before it is announced).
pub fn inspect(
    saved: &Document,
    draft: &Document,
    show_id: Option<Uuid>,
    items: &[&RundownItem],
    variables: &[Variable],
) -> LinkImpact {
    let saved_fields = fields_from_schema(&saved.gdd_schema());
    let draft_fields = fields_from_schema(&draft.gdd_schema());
    let mut uses = Vec::new();
    let mut breaks = Vec::new();
    for item in items {
        for (key, link) in &item.links {
            let variable = variables.iter().find(|v| v.id == link.variable_id);
            let resolves_saved =
                variable.is_some_and(|v| resolves(&saved_fields, key, link.format, v));
            let use_ = LinkedUse {
                item_id: item.id,
                item_name: item.name.clone(),
                take_id: item.take_id,
                field_id: key.clone(),
                field_label: field(saved, key).map_or_else(|| key.clone(), |f| label(f).into()),
                variable_id: link.variable_id,
                variable_name: variable.map(|v| v.name.clone()),
                variable_type: variable.map(|v| v.data.variable_type()),
                format: link.format,
                resolves: resolves_saved,
            };
            uses.push(use_.clone());
            let Some(variable) = variable else { continue };
            if !resolves_saved || resolves(&draft_fields, key, link.format, variable) {
                continue;
            }
            let (control, detail, field_kind) = match field(draft, key) {
                None => match renamed_to(saved, draft, key) {
                    Some(new_id) => (BreakControl::Id, new_id.to_string(), None),
                    None => (BreakControl::Deleted, String::new(), None),
                },
                Some(draft_field) => {
                    let kind = Some(kind_name(draft_field).to_string());
                    let same_kind = field(saved, key).is_some_and(|saved_field| {
                        kind_name(saved_field) == kind_name(draft_field)
                    });
                    let linkable = draft_fields.get(key).is_some_and(|s| s.field.is_some());
                    if same_kind && linkable {
                        let current = match &variable.data {
                            noplayout_datasource::VariableData::Text { value, .. } => value.clone(),
                            other => serde_json::to_value(other)
                                .ok()
                                .and_then(|v| v.get("value").cloned())
                                .map(|v| v.to_string())
                                .unwrap_or_default(),
                        };
                        (BreakControl::Choices, current, kind)
                    } else {
                        let format_name = serde_json::to_value(link.format)
                            .ok()
                            .and_then(|v| v.as_str().map(str::to_owned))
                            .unwrap_or_default();
                        (BreakControl::Kind, format_name, kind)
                    }
                }
            };
            breaks.push(BrokenUse {
                use_,
                control,
                detail,
                field_kind,
            });
        }
    }
    LinkImpact {
        show_id,
        uses,
        breaks,
    }
}

#[cfg(test)]
pub(crate) mod tests;
