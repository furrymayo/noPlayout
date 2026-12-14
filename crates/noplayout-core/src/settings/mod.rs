//! Transactional per-computer settings (PLAN §2.11; ADRs 0115–0116).
mod api;
pub use api::{
    keep_stored_lan_hosts, keep_stored_token, openapi, pending_routes, routes, snapshot_for_peer,
};
#[cfg(test)]
mod api_tests;
#[cfg(test)]
mod engine_resource_tests;
mod engine_resources;
#[cfg(test)]
mod listener_tests;
pub use engine_resources::*;
mod document;
pub mod fs;
#[cfg(test)]
mod matrix_tests;
mod resources;
#[cfg(test)]
mod startup_tests;
mod store;
pub use store::*;
#[cfg(test)]
mod store_tests;
pub use resources::*;
#[cfg(test)]
mod resource_tests;
pub use document::*;
#[cfg(test)]
mod fs_tests;
#[cfg(test)]
mod validation_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_field_is_additive_nullable_boolean_and_never_changes_channel_specs() {
        let doc = Settings::default();
        let mut old = serde_json::to_value(&doc).unwrap();
        old["ui"].as_object_mut().unwrap().remove("previewMonitors");
        assert_eq!(parse_document(old).unwrap().ui.preview_monitors, None);
        for value in [
            serde_json::json!(true),
            serde_json::json!(false),
            serde_json::Value::Null,
        ] {
            let mut wire = serde_json::to_value(&doc).unwrap();
            wire["ui"]["previewMonitors"] = value.clone();
            let parsed = parse_document(wire).unwrap();
            assert_eq!(
                serde_json::to_value(&parsed).unwrap()["ui"]["previewMonitors"],
                value
            );
            assert_eq!(to_channel_specs(&parsed), to_channel_specs(&doc));
        }
        for bad in [
            serde_json::json!("true"),
            serde_json::json!(1),
            serde_json::json!({}),
        ] {
            let mut wire = serde_json::to_value(&doc).unwrap();
            wire["ui"]["previewMonitors"] = bad;
            assert_eq!(
                parse_document(wire).unwrap_err()[0].path,
                "/ui/previewMonitors"
            );
        }
    }
    #[test]
    fn clean_profile_document_maps_to_one_main_channel_and_round_trips_opaque_sources() {
        let mut doc = Settings::default();
        doc.source_connections.insert(
            "score".into(),
            serde_json::json!({"future": [1, {"transport": "opaque"}]}),
        );
        let value = serde_json::to_value(&doc).unwrap();
        assert_eq!(value["schemaVersion"], 1);
        assert_eq!(value["channels"][0]["format"]["rateNum"], 60000);
        assert_eq!(parse_document(value).unwrap(), doc);
        let specs = to_channel_specs(&doc);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].name, "Main");
        let ndi = specs[0].output.ndi.as_ref().unwrap();
        assert_eq!(ndi.name, "NOPLAYOUT Main");
        assert_eq!(ndi.fill_type, noplayout_proto::FillType::Unshaped);
    }
}
