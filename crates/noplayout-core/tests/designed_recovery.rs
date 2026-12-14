//! Package R recovery cases (PLAN §2.13.6, ADR 0149 §8, ADR 0153).
//!
//! Always-on: the checkpoint-probe document must stay a valid Designed document for the engine,
//! because the probe is a test-only wrapper over the real runtime, never a fork or a hand-written
//! graphic.
//!
//! Real CEF (`#[ignore]`, run with `--ignored --test-threads=1` as the M5 kit does): PLAN
//! load-frontier edge test 1, the cold recovery paths before any checkpoint exists — the K1
//! rebuild of a replayed instance and the K7 engine restart on the same journal — both exact
//! with `replayedTimed` copies and no checkpoint involved. Each case records its verdict in the
//! exercised-case receipt (`cef_designed/mod.rs`) when `NOPLAYOUT_DATA_DIR` is set.
//! Edge tests 2 and 3 and item 7 live in `cef_designed_protocol.rs`.

mod cef_designed;
#[path = "cef_designed/clocks.rs"]
mod clocks;

use cef_designed::{
    Engine, EngineOptions, INTERVAL_OUT_OF_REACH_MS, case, check, counters_of, one_result_each,
};
use noplayout_core::designed::{Element, parse_document};
use noplayout_core::health::CopyFidelity;

const TARGET: &str = "designed_recovery";
const PROBE: &[u8] = include_bytes!("../../../fixtures/designed/checkpoint-probe/document.json");

#[test]
fn checkpoint_probe_document_is_a_valid_designed_document_with_three_bound_counters() {
    let document = parse_document(PROBE).expect("checkpoint-probe document validates");
    assert_eq!(document.id, "noplayout-checkpoint-probe");
    // One Number field per latch key, each driving one rectangle's width: a number -> number
    // binding both validators accept, visible as a bar whose width is the effect count.
    let fields: Vec<&str> = document.fields.iter().map(|f| f.id()).collect();
    assert_eq!(fields, ["a", "b", "c"]);
    for key in ["a", "b", "c"] {
        let bound = document.elements.iter().any(|e| match e {
            Element::Rectangle(r) => r.bindings.values().any(|b| b.field_id == key),
            _ => false,
        });
        assert!(bound, "field {key} drives a rectangle");
    }
    // No fonts, assets or custom actions: the probe's `probe_bump` and reject-restore hooks live
    // in the wrapper, so a normal export of this document carries no test hook.
    assert!(document.fonts.is_empty());
    assert!(document.assets.is_empty());
    assert!(document.actions.is_empty());
}

/// Receipts never read as a pass by absence: the first test in name order opens this process's
/// receipt with an empty case list.
#[test]
#[ignore = "opens the exercised-case receipt for the kit run"]
fn a00_receipt_opens_empty() {
    cef_designed::open_receipt(TARGET);
}

fn fidelities(e: &Engine) -> (Option<CopyFidelity>, Option<CopyFidelity>) {
    let r = e.recovery();
    let on_air = r.as_ref().and_then(|r| {
        r.instances
            .iter()
            .find_map(|i| i.copy_on_air.as_ref().map(|c| c.fidelity))
    });
    let standby = r.as_ref().and_then(|r| {
        r.instances
            .iter()
            .find_map(|i| i.copy_in_standby.as_ref().map(|c| c.fidelity))
    });
    (on_air, standby)
}

/// After a K1 kill before any checkpoint: the promoted copy is the replayed standby, the new
/// standby is rebuilt by replay from the load frontier (`replayedTimed`), the on-air page keeps
/// every effect exactly once, and the journal has no checkpoint record.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF renderers; needs the renderer bundle, output and web host (cargo xtask)"]
async fn edge1_rebuild_before_the_first_checkpoint_replays_the_frontier_exactly() {
    case(TARGET, "edge1_rebuild_before_the_first_checkpoint_replays_the_frontier_exactly", async {
        let e = Engine::start(
            "edge1",
            EngineOptions {
                standby: true,
                checkpoint_interval_ms: INTERVAL_OUT_OF_REACH_MS,
                root: None,
            },
        )
        .await?;
        e.wait_standby_ready().await?;
        e.load_probe().await?;
        for key in ["a", "b", "a"] {
            check(e.bump(key, None).await?["result"]["statusCode"] == 200, format!("bump {key}"))?;
        }
        check(e.journal_checkpoints().is_empty(), "no cut may exist before the kill")?;
        check(e.counter("checkpointRecorded") == 0, "checkpointRecorded must be 0")?;
        e.kill_renderer().await?;
        e.wait_standby_ready().await?;
        check(
            e.until(40, |e| fidelities(e).1.is_some()).await,
            format!("no rebuilt standby copy: {:?}", e.recovery()),
        )?;
        let (on_air, standby) = fidelities(&e);
        check(
            standby == Some(CopyFidelity::ReplayedTimed),
            format!("the rebuilt standby reads {standby:?}, expected replayedTimed"),
        )?;
        check(e.journal_checkpoints().is_empty(), "the rebuild must not have involved a cut")?;
        check(e.counter("checkpointDiscarded") == 0, "nothing to discard without a cut")?;
        // The promoted page keeps every effect exactly once: one committed result per seq, the
        // next action lands on it, and no cut was ever involved.
        check(e.bump("c", None).await?["result"]["statusCode"] == 200, "bump c")?;
        let last_seq = e.last_seq().await?;
        one_result_each(&e.journal_results(), last_seq)?;
        let detail = format!(
            "onAir={on_air:?} rebuiltStandby={standby:?} lastSeq={last_seq} checkpoints=0 failovers={:?}",
            e.recovery().map(|r| r.failovers)
        );
        e.ctl(&["dispose", cef_designed::LAYER]).await?;
        e.stop().await?;
        Ok(detail)
    })
    .await;
}

/// K7 before any checkpoint: the engine dies and restarts on the same data directory; the show
/// is seeded from the journal (load frontier + committed results), the page is rebuilt by replay
/// with `replayedTimed` fidelity, and the first cut the restarted engine then takes (short
/// interval) shows every pre-death effect exactly once.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF renderers; needs the renderer bundle, output and web host (cargo xtask)"]
async fn edge1_k7_restart_before_the_first_checkpoint_seeds_from_the_frontier_exactly() {
    case(TARGET, "edge1_k7_restart_before_the_first_checkpoint_seeds_from_the_frontier_exactly", async {
        let e = Engine::start(
            "edge1k7",
            EngineOptions {
                standby: false,
                checkpoint_interval_ms: INTERVAL_OUT_OF_REACH_MS,
                root: None,
            },
        )
        .await?;
        e.load_probe().await?;
        for key in ["a", "b", "b"] {
            check(e.bump(key, None).await?["result"]["statusCode"] == 200, format!("bump {key}"))?;
        }
        let seq_before = e.last_seq().await?;
        check(e.journal_checkpoints().is_empty(), "no cut may exist before the death")?;
        let root = e.die().await;
        let e = Engine::start(
            "edge1k7",
            EngineOptions {
                standby: false,
                checkpoint_interval_ms: 1500,
                root: Some(root),
            },
        )
        .await?;
        // The app's supervisor accepts the restore offer after a supervised restart (ADR 0122 §5).
        let restored = e.restore(true).await?;
        check(
            e.until(40, |e| fidelities(e).0.is_some()).await,
            format!("no copy on air after the restore: {restored} {:?}", e.recovery()),
        )?;
        let (on_air, _) = fidelities(&e);
        check(
            on_air == Some(CopyFidelity::ReplayedTimed),
            format!("the restarted page reads {on_air:?}, expected replayedTimed"),
        )?;
        let seq_after = e.last_seq().await?;
        check(seq_after == seq_before, format!("lastSeq {seq_before} -> {seq_after} across the restart"))?;
        e.wait_counter("checkpointRecorded", 1, 20).await?;
        let (frontier, state, _) = e.journal_checkpoints().first().cloned().unwrap();
        let (a, b, c, _) = counters_of(&state);
        check((a, b, c) == (1, 2, 0), format!("restarted page state a={a} b={b} c={c}; expected 1/2/0"))?;
        check(frontier == seq_before, format!("first cut frontier {frontier} != pre-death lastSeq {seq_before}"))?;
        one_result_each(&e.journal_results(), seq_before)?;
        let detail = format!(
            "onAir={on_air:?} lastSeq={seq_before} firstCutAfterRestart=(a={a},b={b},c={c},frontier={frontier}) restarts={:?}",
            e.recovery().map(|r| r.restarts)
        );
        e.ctl(&["dispose", cef_designed::LAYER]).await?;
        e.stop().await?;
        Ok(detail)
    })
    .await;
}
