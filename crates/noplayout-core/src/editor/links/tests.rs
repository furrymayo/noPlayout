use super::*;
use crate::editor::testing::example_document;
use crate::show::{GraphicRef, ItemLink, Target};
use noplayout_datasource::VariableDraft;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const SCORE: &str = "019b0000-0000-7000-8000-000000000103";
const PERIOD: &str = "019b0000-0000-7000-8000-000000000105";
const GAME_CLOCK: &str = "019b0000-0000-7000-8000-000000000101";
const SHOT_CLOCK: &str = "019b0000-0000-7000-8000-000000000102";
const LIVE: &str = "019b0000-0000-7000-8000-000000000110";
const GONE: &str = "019b0000-0000-7000-8000-0000000001ff";

/// The basketball-s1 variables (same ids and values as the fixture) plus a Yes/No one.
fn variables() -> Vec<Variable> {
    let drafts = [
        (
            GAME_CLOCK,
            json!({"name": "Game clock", "type": "clock", "direction": "down", "resetValuesMs": [1200000], "tenthsUnderMinute": true}),
        ),
        (
            SHOT_CLOCK,
            json!({"name": "Shot clock", "type": "clock", "direction": "down", "resetValuesMs": [30000, 20000], "tenthsUnderMinute": false}),
        ),
        (
            SCORE,
            json!({"name": "Home score", "type": "number", "start": 0, "min": 0, "max": 999, "steps": [-1, 1, 2, 3]}),
        ),
        (
            PERIOD,
            json!({"name": "Period", "type": "text", "start": "1ST", "quickValues": ["1ST", "2ND", "3RD", "4TH", "OT"]}),
        ),
        (
            LIVE,
            json!({"name": "Live", "type": "yesNo", "start": true}),
        ),
    ];
    let mut store = noplayout_datasource::VariableStore::default();
    for (id, draft) in drafts {
        store
            .create(
                serde_json::from_value::<VariableDraft>(draft).unwrap(),
                id.parse().unwrap(),
                0,
                0,
            )
            .unwrap();
    }
    store.to_persisted()
}

/// The contract example plus scorebug-like fields the links point at.
pub(crate) fn saved() -> Document {
    let mut value: Value = serde_json::to_value(example_document()).unwrap();
    let fields = value["fields"].as_array_mut().unwrap();
    fields.push(json!({"kind": "number", "id": "homeScore", "label": "Home score", "required": true, "default": 0, "min": 0, "max": 199}));
    fields.push(json!({"kind": "choice", "id": "period", "label": "Period", "required": true, "default": "1ST", "choices": [
        {"value": "1ST", "label": "1st"}, {"value": "2ND", "label": "2nd"}, {"value": "OT", "label": "Overtime"}]}));
    fields.push(json!({"kind": "text", "id": "gameClock", "label": "Game clock", "required": true, "default": "20:00", "multiline": false}));
    fields.push(json!({"kind": "number", "id": "shotClock", "label": "Shot clock", "required": true, "default": 30}));
    fields.push(json!({"kind": "boolean", "id": "live", "label": "Live", "required": false, "default": false}));
    let document: Document = serde_json::from_value(value).unwrap();
    document.validate().unwrap();
    document
}
pub(crate) fn with_fields(edit: impl FnOnce(&mut Vec<Value>)) -> Document {
    let mut value: Value = serde_json::to_value(saved()).unwrap();
    edit(value["fields"].as_array_mut().unwrap());
    let document: Document = serde_json::from_value(value).unwrap();
    document.validate().unwrap();
    document
}
pub(crate) fn field_mut<'a>(fields: &'a mut [Value], id: &str) -> &'a mut Value {
    fields.iter_mut().find(|f| f["id"] == id).unwrap()
}
fn item(take_id: u16, name: &str, links: &[(&str, &str, LinkFormat)]) -> RundownItem {
    RundownItem {
        id: Uuid::now_v7(),
        take_id,
        name: name.into(),
        group_id: None,
        graphic: GraphicRef {
            id: Uuid::now_v7(),
            version_hash: "a".repeat(64),
        },
        data: serde_json::Map::new(),
        target: Target {
            channel_id: "1".into(),
            layer: 1,
        },
        live_update: true,
        mappings: vec![],
        pinned_actions: vec![],
        links: links
            .iter()
            .map(|(key, variable, format)| {
                (
                    (*key).to_string(),
                    ItemLink {
                        variable_id: variable.parse().unwrap(),
                        format: *format,
                    },
                )
            })
            .collect::<BTreeMap<_, _>>(),
        hidden_actions: vec![],
    }
}
fn scorebug() -> RundownItem {
    item(
        10,
        "Scorebug",
        &[
            ("homeScore", SCORE, LinkFormat::Identity),
            ("period", PERIOD, LinkFormat::MatchChoice),
            ("gameClock", GAME_CLOCK, LinkFormat::MssTenths),
            ("shotClock", SHOT_CLOCK, LinkFormat::Seconds),
            ("live", LIVE, LinkFormat::Identity),
            ("headline", PERIOD, LinkFormat::Identity),
            ("names", PERIOD, LinkFormat::Identity),
            ("accent", GONE, LinkFormat::Identity),
        ],
    )
}
fn impact(draft: &Document, items: &[&RundownItem]) -> LinkImpact {
    inspect(&saved(), draft, Some(Uuid::nil()), items, &variables())
}
fn breaks(impact: &LinkImpact) -> Vec<(u16, &str, BreakControl, &str)> {
    impact
        .breaks
        .iter()
        .map(|b| {
            (
                b.use_.take_id,
                b.use_.field_id.as_str(),
                b.control,
                b.detail.as_str(),
            )
        })
        .collect()
}

#[test]
fn unchanged_draft_lists_every_link_with_its_saved_resolution_and_breaks_nothing() {
    let bug = scorebug();
    let other = item(12, "Bug 2", &[("homeScore", SCORE, LinkFormat::Identity)]);
    let result = impact(&saved(), &[&bug, &other]);
    assert_eq!(result.show_id, Some(Uuid::nil()));
    assert!(result.breaks.is_empty());
    assert_eq!(result.uses.len(), 9);
    let by_key = |key: &str| result.uses.iter().find(|u| u.field_id == key).unwrap();
    for key in [
        "homeScore",
        "period",
        "gameClock",
        "shotClock",
        "live",
        "headline",
    ] {
        assert!(by_key(key).resolves, "{key}");
    }
    // A List field was never linkable and a gone variable never resolves: listed, not broken.
    assert!(!by_key("names").resolves);
    let gone = by_key("accent");
    assert!(!gone.resolves && gone.variable_name.is_none() && gone.variable_type.is_none());
    let score = by_key("homeScore");
    assert_eq!(score.field_label, "Home score");
    assert_eq!(score.variable_name.as_deref(), Some("Home score"));
    assert_eq!(score.variable_type, Some(VariableType::Number));
    assert_eq!(score.item_name, "Scorebug");
    assert_eq!(score.take_id, 10);
    // Wire shape: camelCase, flattened use inside a break, codes not sentences.
    let json = serde_json::to_value(&result).unwrap();
    let score_json = json["uses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["fieldId"] == "homeScore")
        .unwrap();
    assert_eq!(score_json["variableType"], "number");
    assert_eq!(score_json["format"], "identity");
    assert_eq!(score_json["variableId"], SCORE);
}

#[test]
fn id_change_breaks_every_item_and_names_the_new_id() {
    let draft = with_fields(|fields| field_mut(fields, "homeScore")["id"] = json!("home_score"));
    let bug = scorebug();
    let other = item(12, "Bug 2", &[("homeScore", SCORE, LinkFormat::Identity)]);
    let result = impact(&draft, &[&bug, &other]);
    assert_eq!(
        breaks(&result),
        vec![
            (10, "homeScore", BreakControl::Id, "home_score"),
            (12, "homeScore", BreakControl::Id, "home_score"),
        ]
    );
    assert!(result.breaks.iter().all(|b| b.field_kind.is_none()));
    let json = serde_json::to_value(&result.breaks[0]).unwrap();
    assert_eq!(json["control"], "id");
    assert_eq!(json["fieldId"], "homeScore");
    assert_eq!(json["itemName"], "Scorebug");
}

#[test]
fn deleting_a_field_is_a_delete_unless_exactly_one_new_field_matches_label_and_kind() {
    let draft = with_fields(|fields| fields.retain(|f| f["id"] != "live"));
    let bug = scorebug();
    assert_eq!(
        breaks(&impact(&draft, &[&bug])),
        vec![(10, "live", BreakControl::Deleted, "")]
    );
    // Same label, different kind: not a rename.
    let draft = with_fields(|fields| {
        let live = field_mut(fields, "live");
        *live = json!({"kind": "text", "id": "liveText", "label": "Live", "required": false, "default": "", "multiline": false});
    });
    assert_eq!(
        breaks(&impact(&draft, &[&bug])),
        vec![(10, "live", BreakControl::Deleted, "")]
    );
    // Two new fields with the label and kind: ambiguous, so a delete.
    let draft = with_fields(|fields| {
        field_mut(fields, "live")["id"] = json!("liveA");
        fields.push(json!({"kind": "boolean", "id": "liveB", "label": "Live", "required": false, "default": false}));
    });
    assert_eq!(
        breaks(&impact(&draft, &[&bug])),
        vec![(10, "live", BreakControl::Deleted, "")]
    );
}

#[test]
fn kind_changes_break_only_when_the_stored_format_leaves_the_engine_table() {
    let bug = scorebug();
    // Choice → Text with a match-choice link: Text↔Text has no match-choice.
    let draft = with_fields(|fields| {
        *field_mut(fields, "period") = json!({"kind": "text", "id": "period", "label": "Period", "required": true, "default": "1ST", "multiline": false});
    });
    let result = impact(&draft, &[&bug]);
    assert_eq!(
        breaks(&result),
        vec![(10, "period", BreakControl::Kind, "match-choice")]
    );
    assert_eq!(result.breaks[0].field_kind.as_deref(), Some("text"));
    // Number → Yes/No with a Number variable: no format at all.
    let draft = with_fields(|fields| {
        *field_mut(fields, "homeScore") = json!({"kind": "boolean", "id": "homeScore", "label": "Home score", "required": true, "default": false});
    });
    assert_eq!(
        breaks(&impact(&draft, &[&bug])),
        vec![(10, "homeScore", BreakControl::Kind, "identity")]
    );
    // Number → List: a List field can't be linked.
    let draft = with_fields(|fields| {
        *field_mut(fields, "homeScore") = json!({"kind": "list", "id": "homeScore", "label": "Home score", "required": true, "default": [0], "items": {"kind": "number"}});
    });
    let result = impact(&draft, &[&bug]);
    assert_eq!(
        breaks(&result),
        vec![(10, "homeScore", BreakControl::Kind, "identity")]
    );
    assert_eq!(result.breaks[0].field_kind.as_deref(), Some("list"));
    // Number → Text with a clock link in `seconds`: still in the table, nothing breaks.
    let draft = with_fields(|fields| {
        *field_mut(fields, "shotClock") = json!({"kind": "text", "id": "shotClock", "label": "Shot clock", "required": true, "default": "30", "multiline": false});
    });
    assert!(impact(&draft, &[&bug]).breaks.is_empty());
    // Text → Colour with a clock link: Colour counts as Text, mss-tenths still fits.
    let draft = with_fields(|fields| {
        *field_mut(fields, "gameClock") = json!({"kind": "colour", "id": "gameClock", "label": "Game clock", "required": true, "default": "#000000"});
    });
    assert!(impact(&draft, &[&bug]).breaks.is_empty());
    // Text → Choice with a clock link: a clock has no format into a Choice field.
    let draft = with_fields(|fields| {
        *field_mut(fields, "gameClock") = json!({"kind": "choice", "id": "gameClock", "label": "Game clock", "required": true, "default": "20:00", "choices": [{"value": "20:00", "label": "Start"}]});
    });
    assert_eq!(
        breaks(&impact(&draft, &[&bug])),
        vec![(10, "gameClock", BreakControl::Kind, "mss-tenths")]
    );
}

#[test]
fn choice_edits_break_only_when_the_current_value_matches_neither_value_nor_label() {
    let bug = scorebug();
    // Drop the choice the variable currently holds.
    let draft = with_fields(|fields| {
        field_mut(fields, "period")["choices"] = json!([{"value": "2ND", "label": "2nd"}]);
        field_mut(fields, "period")["default"] = json!("2ND");
    });
    let result = impact(&draft, &[&bug]);
    assert_eq!(
        breaks(&result),
        vec![(10, "period", BreakControl::Choices, "1ST")]
    );
    assert_eq!(result.breaks[0].field_kind.as_deref(), Some("choice"));
    // Value renamed but the label still reads 1ST: MatchChoice matches labels too.
    let draft = with_fields(|fields| {
        field_mut(fields, "period")["choices"] =
            json!([{"value": "first", "label": "1ST"}, {"value": "2ND", "label": "2nd"}]);
        field_mut(fields, "period")["default"] = json!("first");
    });
    assert!(impact(&draft, &[&bug]).breaks.is_empty());
    // Label edit that removes the last match breaks.
    let draft = with_fields(|fields| {
        field_mut(fields, "period")["choices"] =
            json!([{"value": "first", "label": "First"}, {"value": "2ND", "label": "2nd"}]);
        field_mut(fields, "period")["default"] = json!("first");
    });
    assert_eq!(
        breaks(&impact(&draft, &[&bug])),
        vec![(10, "period", BreakControl::Choices, "1ST")]
    );
    // Adding choices never breaks.
    let draft = with_fields(|fields| {
        field_mut(fields, "period")["choices"]
            .as_array_mut()
            .unwrap()
            .push(json!({"value": "3RD", "label": "3rd"}));
    });
    assert!(impact(&draft, &[&bug]).breaks.is_empty());
}

#[test]
fn label_default_required_and_bounds_never_break() {
    let bug = scorebug();
    let draft = with_fields(|fields| {
        let score = field_mut(fields, "homeScore");
        score["label"] = json!("HOME");
        score["default"] = json!(7);
        score["required"] = json!(false);
        score["min"] = json!(5);
        score["max"] = json!(10);
        let clock = field_mut(fields, "gameClock");
        clock["multiline"] = json!(true);
        clock["label"] = json!("Clock");
        field_mut(fields, "live")["default"] = json!(true);
    });
    let result = impact(&draft, &[&bug]);
    assert!(result.breaks.is_empty(), "{:?}", result.breaks);
    // The saved label is reported (what the designer sees before Save).
    assert_eq!(
        result
            .uses
            .iter()
            .find(|u| u.field_id == "homeScore")
            .unwrap()
            .field_label,
        "Home score"
    );
}

#[test]
fn already_broken_links_and_gone_variables_are_never_counted_as_new_breaks() {
    // Delete the list field (never linkable) and the colour field (gone variable). The example
    // document binds both, so the draft drops those bindings to keep validating.
    let mut value: Value = serde_json::to_value(saved()).unwrap();
    value["fields"]
        .as_array_mut()
        .unwrap()
        .retain(|f| f["id"] != "names" && f["id"] != "accent");
    for element in value["elements"].as_array_mut().unwrap() {
        if let Some(bindings) = element["bindings"].as_object_mut() {
            bindings.retain(|_, b| b["fieldId"] != "names" && b["fieldId"] != "accent");
        }
    }
    let draft: Document = serde_json::from_value(value).unwrap();
    draft.validate().unwrap();
    let bug = scorebug();
    let result = impact(&draft, &[&bug]);
    assert!(result.breaks.is_empty(), "{:?}", result.breaks);
    assert_eq!(result.uses.len(), 8);
}

#[test]
fn no_items_means_no_uses_and_no_show_means_null() {
    let result = inspect(&saved(), &saved(), None, &[], &variables());
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        json!({"showId": null, "uses": [], "breaks": []})
    );
}
