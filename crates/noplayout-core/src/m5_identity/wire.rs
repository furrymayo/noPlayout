//! Diagnostic-only wire metadata: never modifies bus state, the journal, counters or dispatch.
use crate::hostbus::wire::{HostDown, Method};
use serde_json::{Value, json};

pub fn characteristics(mut original: Value, load_seq: u64, restore_seq: Option<u64>) -> Value {
    original["v_noplayout_m5_identity"] = json!({"loadSeq": u32::try_from(load_seq).ok(), "restoreSeq": restore_seq.and_then(|seq| u32::try_from(seq).ok())});
    original
}
fn params(params: &mut Value, seq: u64, method: Method) {
    let seq = u32::try_from(seq).ok();
    if method == Method::Load {
        params["renderCharacteristics"]["v_noplayout_m5_identity"] =
            json!({"loadSeq": seq, "restoreSeq": null});
    } else {
        params["v_noplayout_m5_identity_seq"] = json!(seq);
    }
}
/// Pure serialization seam. The ordinary build keeps its original serde serializer.
pub fn message(frame: &HostDown) -> Result<String, serde_json::Error> {
    let mut value = serde_json::to_value(frame)?;
    match frame {
        HostDown::Action(action) => params(&mut value["params"], action.seq, action.method),
        HostDown::Snapshot(snapshot) => {
            for (index, layer) in snapshot.layers.iter().enumerate() {
                for (n, entry) in layer.journal.iter().enumerate() {
                    params(
                        &mut value["layers"][index]["journal"][n]["params"],
                        entry.seq,
                        entry.method,
                    );
                }
            }
            if let Some(layer) = &snapshot.cued {
                for (n, entry) in layer.journal.iter().enumerate() {
                    params(
                        &mut value["cued"]["journal"][n]["params"],
                        entry.seq,
                        entry.method,
                    );
                }
            }
        }
        _ => {}
    }
    serde_json::to_string(&value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hostbus::wire::{Action, CheckpointRec, JournalEntry, Snapshot, SnapshotLayer};
    #[test]
    fn load_restore_and_tail_identity_never_use_another_instances_last_seq() {
        let ts = crate::time::TimeSource::with_run("identity-wire".into()).now();
        let layer = SnapshotLayer {
            layer: 10,
            instance_id: "a".into(),
            generation: 1,
            graphic_url: "/g".into(),
            data_at_load: json!({}),
            render_characteristics: characteristics(
                json!({"resolution":{"width":1920,"height":1080}}),
                11,
                Some(17),
            ),
            load_ts: ts.clone(),
            checkpoint: Some(CheckpointRec {
                state: json!({}),
                frontier_seq: 17,
                cut_ts: ts.clone(),
            }),
            journal: vec![JournalEntry {
                seq: 19,
                ts: ts.clone(),
                method: Method::PlayAction,
                params: json!({}),
                quarantined: false,
                replay: Some(true),
            }],
        };
        let snapshot = HostDown::Snapshot(Box::new(Snapshot {
            revision: 1,
            last_seq: 999,
            server_now: ts.clone(),
            layers: vec![layer],
            cued: None,
            flags: vec![],
        }));
        let before = snapshot.clone();
        let value: Value = serde_json::from_str(&message(&snapshot).unwrap()).unwrap();
        assert_eq!(snapshot, before);
        assert_eq!(value["lastSeq"], 999);
        assert_eq!(
            value["layers"][0]["renderCharacteristics"]["v_noplayout_m5_identity"],
            json!({"loadSeq":11,"restoreSeq":17})
        );
        assert_eq!(
            value["layers"][0]["journal"][0]["params"]["v_noplayout_m5_identity_seq"],
            19
        );
        for (seq, expected) in [
            (0, json!(0)),
            (u32::MAX as u64, json!(u32::MAX)),
            (u32::MAX as u64 + 1, Value::Null),
            (u64::MAX, Value::Null),
        ] {
            let action = HostDown::Action(Action {
                revision: 1,
                seq,
                ts: ts.clone(),
                instance_id: "a".into(),
                generation: 1,
                method: Method::PlayAction,
                params: json!({}),
            });
            let value: Value = serde_json::from_str(&message(&action).unwrap()).unwrap();
            assert_eq!(value["params"]["v_noplayout_m5_identity_seq"], expected);
            assert_eq!(
                characteristics(json!({}), seq, Some(seq))["v_noplayout_m5_identity"],
                json!({"loadSeq":expected,"restoreSeq":expected})
            );
        }
    }
}
