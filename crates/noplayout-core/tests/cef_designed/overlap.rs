//! Edge 3 variant: C resolves while A is held; first cut is n+2 and the restore tail is empty.
use super::cef_designed::{Engine, case, check, counters_of, one_result_each};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::time::Duration;

fn verify_cut_order(journal: &[Value]) -> Result<(), String> {
    let mut pending = BTreeSet::new();
    for record in journal {
        match record["kind"].as_str() {
            Some("load") => {
                pending.insert(record["seq"].as_u64().ok_or("load sequence missing")?);
            }
            Some("action") => {
                pending.insert(
                    record["entry"]["seq"]
                        .as_u64()
                        .ok_or("action sequence missing")?,
                );
            }
            Some("result") => {
                pending.remove(
                    &record["result"]["seq"]
                        .as_u64()
                        .ok_or("result sequence missing")?,
                );
            }
            Some("checkpoint") => {
                let frontier = record["checkpoint"]["frontierSeq"]
                    .as_u64()
                    .ok_or("checkpoint frontier missing")?;
                check(
                    pending.range(..=frontier).next().is_none(),
                    format!("cut {frontier} overtakes pending {pending:?}"),
                )?;
            }
            _ => {}
        }
    }
    Ok(())
}

#[test]
fn cut_order_rejects_any_frontier_that_overtakes_an_unresolved_action() {
    let dispatched = json!([
        {"kind":"action", "entry":{"seq":2}},
        {"kind":"action", "entry":{"seq":3}},
        {"kind":"action", "entry":{"seq":4}},
        {"kind":"result", "result":{"seq":3}},
        {"kind":"result", "result":{"seq":4}}
    ])
    .as_array()
    .unwrap()
    .clone();
    let cut = json!({"kind":"checkpoint", "checkpoint":{"frontierSeq":4}});
    let mut premature = dispatched.clone();
    premature.push(cut.clone());
    assert!(
        verify_cut_order(&premature).is_err(),
        "B and C resolved, but A is still held"
    );
    let mut complete = dispatched;
    complete.push(json!({"kind":"result", "result":{"seq":2}}));
    complete.push(cut);
    assert!(verify_cut_order(&complete).is_ok());
    let c_held = json!([
        {"kind":"action", "entry":{"seq":4}},
        {"kind":"checkpoint", "checkpoint":{"frontierSeq":4}}
    ]);
    assert!(verify_cut_order(c_held.as_array().unwrap()).is_err());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF held-latch variant; renderer bundle and M5 test-hook build required"]
async fn edge3_c_while_a_held_cuts_at_n_plus_2_and_restores_with_empty_tail() {
    case(super::TARGET, "edge3_c_while_a_held_cuts_at_n_plus_2_and_restores_with_empty_tail", async {
        let e = Engine::start("edge3-c-held", super::options(2000)).await?;
        e.wait_standby_ready().await?;
        e.load_probe().await?;
        let n = e.last_seq().await? + 1;
        check(e.journal_checkpoints().is_empty(), "no cut before the held pair")?;
        // Both holds stay below the existing 5 s method guard; no guard/tolerance change.
        let a = e.bump_background("a", 4000);
        tokio::time::sleep(Duration::from_millis(200)).await;
        let b = e.bump_background("b", 500);
        e.wait_counter("checkpointDeferred", 1, 15).await?;
        let b = b.await.map_err(|e| e.to_string())??;
        check(b["result"]["statusCode"] == 200, format!("B: {b}"))?;
        check(!a.is_finished(), "A must still be held when C is dispatched")?;
        check(e.counter("checkpointRecorded") == 0 && e.journal_checkpoints().is_empty(), "no cut after B while A is held")?;
        // Unlike the n+1 case, C is dispatched AND resolves before A's result.
        let c = e.bump("c", Some(500)).await?;
        check(c["result"]["statusCode"] == 200, format!("C: {c}"))?;
        check(c["dispatched"]["seq"] == n + 2, "C must be seq n+2")?;
        check(!a.is_finished(), "A must remain held after C resolves")?;
        check(e.counter("checkpointRecorded") == 0 && e.journal_checkpoints().is_empty(), "still no cut after B and C resolved, A pending")?;
        let a = a.await.map_err(|e| e.to_string())??;
        check(a["result"]["statusCode"] == 200, format!("A: {a}"))?;
        e.wait_counter("checkpointRecorded", 1, 15).await?;
        check(e.until(10, |e| !e.journal_checkpoints().is_empty()).await, "first cut not flushed")?;
        let (frontier, state, _) = e.journal_checkpoints().first().cloned().unwrap();
        check(frontier == n + 2, format!("first cut {frontier}, expected n+2={}", n+2))?;
        check(counters_of(&state) == (1, 1, 1, 0), format!("first cut counters: {:?}", counters_of(&state)))?;
        check(e.last_seq().await? == frontier, "the restore tail must be empty")?;
        verify_cut_order(&e.journal())?;
        let journal = e.journal();
        let result_order: Vec<u64> = journal.iter().filter(|v| v["kind"] == "result")
            .filter_map(|v| v["result"]["seq"].as_u64()).filter(|seq| *seq >= n).collect();
        check(result_order == [n+1, n+2, n], format!("expected result order B,C,A, got {result_order:?}"))?;
        // First kill feeds the cut to a fresh replacement; second promotes THAT page.
        e.kill_renderer().await?;
        e.wait_standby_ready().await?;
        let standby = super::wait_standby_copy(&e).await?;
        check(standby == noplayout_core::health::CopyFidelity::CheckpointExact, format!("replacement copy: {standby:?}"))?;
        check(e.last_seq().await? == frontier, "no actions may enter the restore tail")?;
        let cuts_before_second = e.journal_checkpoints().len();
        e.kill_renderer().await?;
        check(super::on_air_fidelity(&e) == Some(noplayout_core::health::CopyFidelity::CheckpointExact), "the restored page must be promoted")?;
        check(e.until(30, |e| e.journal_checkpoints().len() > cuts_before_second).await, "promoted page produced no cut")?;
        let (restored_frontier, restored, _) = e.journal_checkpoints().last().cloned().unwrap();
        check(restored_frontier == frontier, "empty-tail restore must retain n+2")?;
        check(counters_of(&restored) == (1,1,1,0), format!("restored counters: {:?}", counters_of(&restored)))?;
        verify_cut_order(&e.journal())?;
        one_result_each(&e.journal_results(), frontier)?;
        let detail = format!("n={n} frontier={frontier} results=B,C,A checkpointDeferred={} storedWhileHeld=0 tail=empty restored=(a=1,b=1,c=1) onAir=CheckpointExact", e.counter("checkpointDeferred"));
        e.ctl(&["dispose", super::cef_designed::LAYER]).await?;
        e.stop().await?;
        Ok(detail)
    }).await;
}
