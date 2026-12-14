//! Package R, real-CEF Designed protocol cases (PLAN §2.13.6 load-frontier edge tests 2 and 3,
//! ADR 0149 §8, ADR 0153; item 7): real renderer processes running the real host pages and a
//! checkpoint-probe package built on the exact Designed runtime bytes this binary embeds, one
//! 1-channel engine per case in harness mode. Build with `cargo xtask web`, `cargo xtask bundle`
//! and `cargo build -p noplayout-core -p noplayout-output`; run with `--ignored --test-threads=1`
//! (the M5 kit does, in recovery mode). Each case records its verdict in the exercised-case
//! receipt (`cef_designed/mod.rs`) when `NOPLAYOUT_DATA_DIR` is set.
//!
//! Edge test 1 (death, rebuild, cold path and K7 before the first checkpoint) lives in
//! `designed_recovery.rs`; the forged-`frontierSeq` half of edge test 2 is an engine-only path
//! (no real page can forge a report) covered by `hostbus::tests`.

mod cef_designed;
#[path = "cef_designed/forged.rs"]
mod forged;
#[path = "cef_designed/generated.rs"]
mod generated;
#[path = "cef_designed/observations.rs"]
mod observations;
#[path = "cef_designed/overlap.rs"]
mod overlap;
#[path = "cef_designed/private_observations.rs"]
mod private_observations;

use cef_designed::{Engine, EngineOptions, case, check, counters_of, one_result_each};
use noplayout_core::health::CopyFidelity;
use std::time::Duration;

const TARGET: &str = "cef_designed_protocol";

fn options(interval_ms: u64) -> EngineOptions {
    EngineOptions {
        standby: true,
        checkpoint_interval_ms: interval_ms,
        root: None,
    }
}

fn on_air_fidelity(e: &Engine) -> Option<CopyFidelity> {
    e.recovery()?
        .instances
        .into_iter()
        .find_map(|i| i.copy_on_air.map(|c| c.fidelity))
}

fn standby_fidelity(e: &Engine) -> Option<CopyFidelity> {
    e.recovery()?
        .instances
        .into_iter()
        .find_map(|i| i.copy_in_standby.map(|c| c.fidelity))
}

/// Wait for a standby copy of the instance to exist (the new standby was fed), then report it.
async fn wait_standby_copy(e: &Engine) -> Result<CopyFidelity, String> {
    check(
        e.until(40, |e| standby_fidelity(e).is_some()).await,
        format!("no standby copy of the probe: {:?}", e.recovery()),
    )?;
    Ok(standby_fidelity(e).unwrap())
}

/// Receipts never read as a pass by absence: the first test in name order opens this process's
/// receipt with an empty case list.
#[test]
#[ignore = "opens the exercised-case receipt for the kit run"]
fn a00_receipt_opens_empty() {
    cef_designed::open_receipt(TARGET);
}

#[test]
fn build_head_is_the_build_stamp_or_null() {
    let head = cef_designed::build_head();
    match option_env!("NOPLAYOUT_BUILD_HEAD") {
        Some(stamp) if stamp.len() == 40 && stamp.chars().all(|c| c.is_ascii_hexdigit()) => {
            assert_eq!(head, stamp, "the receipt head is the build stamp");
        }
        _ => assert!(head.is_null(), "no stamp, no head: {head}"),
    }
}

#[test]
fn probe_package_is_the_embedded_runtime_plus_the_wrapper_and_one_default_export() {
    let dir =
        std::env::temp_dir().join(format!("cef-designed-pkg-{}", noplayout_core::new_token()));
    match cef_designed::write_probe_package(&dir) {
        Err(e) if e.contains("embedded Designed runtime is") => {
            eprintln!("skipped: {e}");
            return;
        }
        other => other.unwrap(),
    }
    let module = std::fs::read_to_string(dir.join("graphic.mjs")).unwrap();
    let runtime = noplayout_core::editor::runtime::RuntimeArtifact::embedded();
    assert!(module.starts_with(runtime.code()));
    assert_eq!(module.matches("export default").count(), 1);
    assert!(module.contains("createCheckpointProbe(createDesignedRuntime"));
    assert!(!module.contains("\nimport "));
    let document = std::fs::read_to_string(dir.join("document.json")).unwrap();
    let hash = noplayout_core::editor::runtime::hex_sha256(document.as_bytes());
    let production = runtime.graphic_module(&document, &hash);
    assert!(
        module.ends_with(production.strip_prefix(runtime.code()).unwrap()),
        "the probe must use E's exact production-generated element, not a mounting adapter"
    );
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join(cef_designed::PROBE_URL_SUFFIX)).unwrap())
            .unwrap();
    assert_eq!(manifest["v_noplayout"]["recovery"], "checkpoint");
    assert_eq!(manifest["main"], "graphic.mjs");
    assert_eq!(manifest["customActions"][0]["id"], "probe_bump");
    assert_eq!(manifest["customActions"][1]["id"], "probe_arm_reject");
    let _ = std::fs::remove_dir_all(&dir);
}

/// PLAN §2.13.6 edge test 2 (failing restore): the stored cut whose `v_noplayout_restore`
/// answers 500 is discarded for that page (`checkpointDiscarded`), the page is re-fed the older
/// cut plus the tail, its copy reads checkpoint-exact, and after promotion its state is exact.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF renderers; needs the renderer bundle, output and web host (cargo xtask)"]
async fn edge2_failing_restore_falls_back_to_the_older_cut_exactly() {
    case(TARGET, "edge2_failing_restore_falls_back_to_the_older_cut_exactly", async {
        let e = Engine::start("edge2", options(1500)).await?;
        e.wait_standby_ready().await?;
        e.load_probe().await?;
        // Cut 1 carries a=1; cut 2 carries a=1,b=1; cut 3 carries reject=1 (its restore fails).
        check(e.bump("a", None).await?["result"]["statusCode"] == 200, "bump a")?;
        e.wait_counter("checkpointRecorded", 1, 20).await?;
        check(e.bump("b", None).await?["result"]["statusCode"] == 200, "bump b")?;
        e.wait_counter("checkpointRecorded", 2, 20).await?;
        let armed = e.ctl(&["custom", cef_designed::LAYER, "probe_arm_reject", "{}"]).await?;
        check(armed["result"]["statusCode"] == 200, format!("probe_arm_reject: {armed}"))?;
        check(
            e.until(20, |e| e.journal_checkpoints().last().is_some_and(|(_, s, _)| counters_of(s).3 == 1))
                .await,
            format!("no cut with reject=1: {:?}", e.journal_checkpoints()),
        )?;
        let cuts_before = e.journal_checkpoints();
        let good = cuts_before.iter().filter(|(_, s, _)| counters_of(s).3 == 0).count();
        check(good >= 1, "an older cut without the rejection must exist")?;
        check(e.counter("checkpointDiscarded") == 0, "nothing discarded before the fault")?;

        // K1: the old standby is promoted; the NEW standby is fed the newest cut, whose restore
        // the probe rejects; the engine discards it for that page and re-feeds the older cut.
        e.kill_renderer().await?;
        let discarded = e.wait_counter("checkpointDiscarded", 1, 40).await?;
        e.wait_standby_ready().await?;
        let standby = wait_standby_copy(&e).await?;
        check(
            standby == CopyFidelity::CheckpointExact,
            format!("the re-fed standby copy reads {standby:?}, not checkpoint-exact"),
        )?;

        // Promote the re-fed page and prove it exact: a and b once each, the rejection armed,
        // and one live effect after promotion, all in the next cut it takes.
        let cuts_at_second_kill = e.journal_checkpoints().len();
        e.kill_renderer().await?;
        let on_air = on_air_fidelity(&e);
        check(e.bump("c", None).await?["result"]["statusCode"] == 200, "bump c after promotion")?;
        check(
            e.until(30, |e| e.journal_checkpoints().len() > cuts_at_second_kill + 1).await,
            format!("the promoted page took no new cut: {:?}", e.journal_checkpoints().len()),
        )?;
        let last_seq = e.last_seq().await?;
        let (frontier, state, _) = e.journal_checkpoints().last().cloned().unwrap();
        let (a, b, c, reject) = counters_of(&state);
        check(
            (a, b, c, reject) == (1, 1, 1, 1),
            format!("restored page state a={a} b={b} c={c} reject={reject}; expected 1/1/1/1"),
        )?;
        check(frontier == last_seq, format!("last cut frontier {frontier} != lastSeq {last_seq}"))?;
        one_result_each(&e.journal_results(), last_seq)?;
        let detail = format!(
            "checkpointDiscarded={discarded} standbyAfterDiscard={standby:?} onAirAfterSecondKill={on_air:?} lastSeq={last_seq} lastCut=(a={a},b={b},c={c},reject={reject},frontier={frontier}) cutsBeforeFault={}",
            cuts_before.len()
        );
        e.ctl(&["dispose", cef_designed::LAYER]).await?;
        e.stop().await?;
        Ok(detail)
    })
    .await;
}

/// PLAN §2.13.6 edge test 3 on real pages: A (seq n, held 6 s by the page) and B (n+1, held
/// 1.5 s); the periodic request lands while A is pending → `CheckpointDeferred`, no cut; once A
/// resolves the page cuts at `frontierSeq = n+1`; C (n+2) is the tail; the page restored from
/// that cut shows A, B and C exactly once.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF renderers; needs the renderer bundle, output and web host (cargo xtask)"]
async fn edge3_held_pair_defers_the_cut_until_a_resolves_then_frontier_n_plus_1() {
    case(TARGET, "edge3_held_pair_defers_the_cut_until_a_resolves_then_frontier_n_plus_1", async {
        let e = Engine::start("edge3", options(2500)).await?;
        e.wait_standby_ready().await?;
        e.load_probe().await?;
        let n = e.last_seq().await? + 1;
        let cuts0 = e.journal_checkpoints().len();
        let recorded0 = e.counter("checkpointRecorded");
        // The host page's method guard answers 504 after 5 s: holds stay well under it.
        let a = e.bump_background("a", 3500);
        tokio::time::sleep(Duration::from_millis(300)).await;
        let b = e.bump_background("b", 1000);
        // The request (interval 2.5 s from the load) finds A unresolved.
        e.wait_counter("checkpointDeferred", 1, 15).await?;
        check(e.counter("checkpointRecorded") == recorded0, "no cut while A is pending")?;
        check(e.journal_checkpoints().len() == cuts0, "no cut recorded while A is pending")?;
        let b = b.await.map_err(|e| e.to_string())??;
        check(b["result"]["statusCode"] == 200, format!("B: {b}"))?;
        check(e.counter("checkpointRecorded") == recorded0, "still no cut after B resolved (A pending)")?;
        let a = a.await.map_err(|e| e.to_string())??;
        check(a["result"]["statusCode"] == 200, format!("A: {a}"))?;
        e.wait_counter("checkpointRecorded", recorded0 + 1, 15).await?;
        let cuts = e.journal_checkpoints();
        let (frontier, state, _) = cuts[cuts0].clone();
        check(frontier == n + 1, format!("first cut frontier {frontier}, expected n+1 = {}", n + 1))?;
        let (ca, cb, cc, _) = counters_of(&state);
        check((ca, cb, cc) == (1, 1, 0), format!("first cut state a={ca} b={cb} c={cc}"))?;
        // The cut was recorded after A's result committed: journal order.
        let journal = e.journal();
        let a_result = journal.iter().position(|v| v["kind"] == "result" && v["result"]["seq"] == n);
        let first_cut = journal.iter().position(|v| v["kind"] == "checkpoint");
        check(
            matches!((a_result, first_cut), (Some(r), Some(c)) if r < c),
            format!("cut at journal line {first_cut:?} before A's result at {a_result:?}"),
        )?;
        let deferred = e.counter("checkpointDeferred");
        // C is the tail of that cut.
        check(e.bump("c", None).await?["result"]["statusCode"] == 200, "bump c")?;
        let frontiers_at_kill = e
            .ctl(&["inspect"])
            .await?["instances"][0]["checkpointFrontiers"]
            .clone();
        e.kill_renderer().await?;
        e.wait_standby_ready().await?;
        let standby = wait_standby_copy(&e).await?;
        check(
            standby == CopyFidelity::CheckpointExact,
            format!("the standby fed from the cut reads {standby:?}"),
        )?;
        let view = e.ctl(&["inspect"]).await?;
        let replacement = view["pages"].as_array().ok_or("inspect pages missing")?
            .iter().find(|p| p["role"] == "program" && p["inc"] != view["activeInc"])
            .ok_or("replacement program page missing")?;
        check(replacement["syncedSeq"].as_u64().is_some_and(|seq| seq >= n+2),
            format!("replacement did not finish replaying C: {replacement}"))?;
        let fed = replacement["checkpointFeeds"].as_array().ok_or("build-gated checkpoint feed observations missing")?;
        check(fed.len() == 1 && fed[0]["frontierSeq"] == frontier,
            format!("replacement must restore the specific n+1 cut ({frontier}), not a later cut: {fed:?}"))?;
        check(fed[0]["instanceId"] == view["instances"][0]["instanceId"]
            && fed[0]["generation"] == view["instances"][0]["generation"], "fed cut instance identity mismatch")?;
        // The unmodified loop guard sends repeat failures within 10 s cold. Wait 20 s,
        // as in the countdown matrix, so this kill actually promotes the observed page.
        tokio::time::sleep(Duration::from_secs(20)).await;
        e.wait_standby_ready().await?;
        let cuts_at_second_kill = e.journal_checkpoints().len();
        e.kill_renderer().await?;
        let on_air = on_air_fidelity(&e);
        check(on_air == Some(CopyFidelity::CheckpointExact), "the specifically observed replacement must promote checkpointExact")?;
        let promoted_view = e.ctl(&["inspect"]).await?;
        check(promoted_view["activeInc"] == replacement["inc"],
            format!("second kill must promote observed replacement: active={} expected={} initialActive={}", promoted_view["activeInc"], replacement["inc"], view["activeInc"]))?;
        let promoted_page = promoted_view["pages"].as_array().ok_or("promoted pages missing")?
            .iter().find(|p| p["inc"] == replacement["inc"]).ok_or("promoted page missing")?;
        check(promoted_page["checkpointFeeds"] == replacement["checkpointFeeds"],
            "the promoted page's specific fed-cut identity must remain unchanged")?;
        check(
            e.until(30, |e| e.journal_checkpoints().len() > cuts_at_second_kill).await,
            "the restored page took no new cut",
        )?;
        let last_seq = e.last_seq().await?;
        let (f2, s2, _) = e.journal_checkpoints().last().cloned().unwrap();
        let (ra, rb, rc, _) = counters_of(&s2);
        check(
            (ra, rb, rc) == (1, 1, 1),
            format!("restored page applied a={ra} b={rb} c={rc}; expected exactly once each"),
        )?;
        check(f2 == last_seq, format!("last cut frontier {f2} != lastSeq {last_seq}"))?;
        one_result_each(&e.journal_results(), last_seq)?;
        let detail = format!(
            "n={n} firstCutFrontier={frontier} replacementFedFrontier={} replacementSynced={} checkpointDeferred={deferred} storedFrontiersAtKill={frontiers_at_kill} standby={standby:?} onAirAfterSecondKill={on_air:?} lastSeq={last_seq} restored=(a={ra},b={rb},c={rc})", fed[0]["frontierSeq"], replacement["syncedSeq"]
        );
        e.ctl(&["dispose", cef_designed::LAYER]).await?;
        e.stop().await?;
        Ok(detail)
    })
    .await;
}

/// Item 7: the checkpoint path observed on a real page. The cut the real Designed runtime hands
/// the real host page is the documented `DesignedState` (ADR 0144 §9/§11): version 1, the
/// package's document identity, the data, no presentation or editor field of any kind.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF renderers; needs the renderer bundle, output and web host (cargo xtask)"]
async fn item7_checkpoint_state_on_a_real_page_is_the_documented_designed_state() {
    case(TARGET, "item7_checkpoint_state_on_a_real_page_is_the_documented_designed_state", async {
        let e = Engine::start("item7", options(1500)).await?;
        e.wait_standby_ready().await?;
        e.load_probe().await?;
        check(e.bump("a", None).await?["result"]["statusCode"] == 200, "bump a")?;
        e.wait_counter("checkpointRecorded", 1, 20).await?;
        let (frontier, state, cut_ts) = e.journal_checkpoints().first().cloned().unwrap();
        let document: serde_json::Value =
            serde_json::from_slice(&std::fs::read(e.root.join("probe-package/document.json")).unwrap()).unwrap();
        let hash = noplayout_core::editor::runtime::hex_sha256(
            &std::fs::read(e.root.join("probe-package/document.json")).unwrap(),
        );
        check(state["version"] == 1, format!("version: {}", state["version"]))?;
        check(state["documentId"] == document["id"], format!("documentId: {}", state["documentId"]))?;
        check(state["documentHash"] == hash, format!("documentHash: {}", state["documentHash"]))?;
        check(state["phase"] == "loaded", format!("phase: {}", state["phase"]))?;
        check(counters_of(&state).0 == 1, format!("data: {}", state["data"]))?;
        check(state["clocks"].is_object(), "clocks")?;
        check(state["activeTransitions"].is_array(), "activeTransitions")?;
        check(state["baseProperties"].is_object(), "baseProperties")?;
        for key in ["presentation", "hidden", "hiddenElementIds", "editor", "lease", "draft"] {
            check(state.get(key).is_none(), format!("a cut must not carry `{key}`"))?;
        }
        check(frontier == 2, format!("frontier {frontier}"))?;
        check(cut_ts["utcUs"].is_number() && cut_ts["mono"]["us"].is_number(), format!("cutTs {cut_ts}"))?;
        let requested = e.counter("checkpointRequested");
        let recorded = e.counter("checkpointRecorded");
        check(requested >= recorded && recorded >= 1, format!("requested={requested} recorded={recorded}"))?;
        let detail = format!(
            "frontier={frontier} keys={:?} requested={requested} recorded={recorded} deferred={} discarded={}",
            state.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default(),
            e.counter("checkpointDeferred"),
            e.counter("checkpointDiscarded")
        );
        e.ctl(&["dispose", cef_designed::LAYER]).await?;
        e.stop().await?;
        Ok(detail)
    })
    .await;
}
