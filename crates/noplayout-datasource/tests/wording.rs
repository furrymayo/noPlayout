use noplayout_datasource::VariableStore;
use serde_json::json;
use uuid::Uuid;

#[test]
fn reset_refusal_reports_the_actual_count_and_zero_based_range() {
    for n in [1, 2, 8] {
        let mut store = VariableStore::default();
        store
            .create(
                serde_json::from_value(json!({
                    "name": "Clock", "type": "clock", "direction": "down",
                    "resetValuesMs": vec![30000; n],
                }))
                .unwrap(),
                Uuid::now_v7(),
                0,
                0,
            )
            .unwrap();
        assert_eq!(
            store.reset("clock", n, 0, 0).unwrap_err().to_string(),
            format!("This clock has {n} reset values: use 0 to {}.", n - 1)
        );
    }
}

#[test]
fn order_refusal_reports_the_current_list_range() {
    let mut store = VariableStore::default();
    for n in 1..=3 {
        store
            .create(
                serde_json::from_value(json!({
                    "name": format!("Score {n}"), "type": "number", "start": 0,
                }))
                .unwrap(),
                Uuid::now_v7(),
                0,
                0,
            )
            .unwrap();
        assert_eq!(
            store
                .update(
                    "score-1",
                    serde_json::from_value(json!({"order": n})).unwrap(),
                    &|_| false,
                    0,
                    0
                )
                .unwrap_err()
                .to_string(),
            format!("Use a position from 0 to {}.", n - 1)
        );
    }
}
