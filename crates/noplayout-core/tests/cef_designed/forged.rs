//! A persisted forged frontier, not a page pretending to have authority. Only an isolated,
//! stopped test engine's journal is modified. Restart exercises the actual host refusal and
//! the engine's automatic per-page older-cut/load-frontier resend.
use crate::cef_designed::{
    Engine, EngineOptions, INTERVAL_OUT_OF_REACH_MS, case, check, counters_of,
};
use noplayout_core::health::CopyFidelity;
use serde_json::Value;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF; the M5 recovery kit runs this case serially"]
async fn edge2_forged_persisted_frontier_falls_back_without_an_on_air_flag() {
    case(
        super::TARGET,
        "edge2_forged_persisted_frontier_falls_back_without_an_on_air_flag",
        async {
            let mut details = Vec::new();
            for keep_older in [true, false] {
                let e = Engine::start(
                    "forged",
                    EngineOptions {
                        standby: false,
                        checkpoint_interval_ms: 1500,
                        root: None,
                    },
                )
                .await?;
                e.load_probe().await?;
                check(
                    e.bump("a", None).await?["result"]["statusCode"] == 200,
                    "bump a",
                )?;
                e.wait_counter("checkpointRecorded", 1, 20).await?;
                check(
                    e.bump("b", None).await?["result"]["statusCode"] == 200,
                    "bump b",
                )?;
                check(
                    e.until(20, |e| {
                        e.journal_checkpoints()
                            .last()
                            .is_some_and(|(_, s, _)| counters_of(s).1 == 1)
                    })
                    .await,
                    "second cut missing",
                )?;
                let last = e.last_seq().await?;
                let root = e.die().await;
                let journals: Vec<_> = std::fs::read_dir(root.join("shows"))
                    .map_err(|e| e.to_string())?
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.to_string_lossy().ends_with(".onair.jsonl"))
                    .collect();
                check(journals.len() == 1, "one isolated show journal required")?;
                let mut rows: Vec<Value> = std::fs::read_to_string(&journals[0])
                    .map_err(|e| e.to_string())?
                    .lines()
                    .map(serde_json::from_str)
                    .collect::<Result<_, _>>()
                    .map_err(|e| e.to_string())?;
                let newest = rows
                    .iter()
                    .rposition(|r| r["kind"] == "checkpoint")
                    .ok_or("no cut to forge")?;
                rows[newest]["checkpoint"]["frontierSeq"] = (last + 1000).into();
                if !keep_older {
                    rows = rows
                        .into_iter()
                        .enumerate()
                        .filter_map(|(i, r)| {
                            (r["kind"] != "checkpoint" || i == newest).then_some(r)
                        })
                        .collect();
                }
                let body = rows
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>()
                    .join("\n")
                    + "\n";
                std::fs::write(&journals[0], body).map_err(|e| e.to_string())?;
                let e = Engine::start(
                    "forged",
                    EngineOptions {
                        standby: false,
                        checkpoint_interval_ms: INTERVAL_OUT_OF_REACH_MS,
                        root: Some(root),
                    },
                )
                .await?;
                e.restore(true).await?;
                e.wait_counter("checkpointDiscarded", 1, 30).await?;
                check(
                    e.until(30, |e| super::on_air_fidelity(e).is_some()).await,
                    "no restored copy",
                )?;
                let expected = if keep_older {
                    CopyFidelity::CheckpointExact
                } else {
                    CopyFidelity::ReplayedTimed
                };
                check(
                    super::on_air_fidelity(&e) == Some(expected),
                    format!("expected {expected:?}, got {:?}", e.recovery()),
                )?;
                check(
                    e.recovery().is_some_and(|r| {
                        r.instances
                            .iter()
                            .all(|i| i.copy_on_air.as_ref().is_some_and(|c| c.timers.is_empty()))
                    }),
                    "no on-air timer shortfall flag",
                )?;
                // Ask the real page for its state using the normal checkpoint action path. This
                // does not fabricate or resend a Snapshot and does not modify the stored cuts.
                let cut = e
                    .ctl(&[
                        "custom",
                        crate::cef_designed::LAYER,
                        "v_noplayout_checkpoint",
                        "{}",
                    ])
                    .await?;
                let state = &cut["result"]["payload"];
                check(
                    counters_of(state) == (1, 1, 0, 0),
                    format!("restored state {state}"),
                )?;
                details.push(format!(
                    "older={keep_older} discarded={} fidelity={expected:?} counters=1/1/0",
                    e.counter("checkpointDiscarded")
                ));
                e.ctl(&["dispose", crate::cef_designed::LAYER]).await?;
                e.stop().await?;
            }
            Ok(details.join("; "))
        },
    )
    .await;
}
