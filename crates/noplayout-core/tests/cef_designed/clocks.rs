//! Load-frontier edge 1: F4 internal countdown semantics on real CEF pages.
//! This derivative is not evidence of F4 authoring/export through the editor or NDI pixels.
use super::cef_designed::{
    self, Engine, EngineOptions, INTERVAL_OUT_OF_REACH_MS, LAYER, case, check,
};
use noplayout_core::{
    health::{CopyFidelity, FailoverKind},
    recovery::StandbyEligibility,
};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::Instant;

const TARGET: &str = "designed_recovery";
const INITIAL_MS: u64 = 600_000;
const FONT: &[u8] = include_bytes!(
    "../../../../fixtures/basketball-ograf-package/_dev/shared/fonts/barlow-latin-700-normal.woff2"
);
const NOTICE: &[u8] = include_bytes!(
    "../../../../fixtures/basketball-ograf-package/_dev/shared/fonts/OFL-Barlow.txt"
);

fn document() -> Value {
    let example: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/designed/contract-example/document.json"
    ))
    .unwrap();
    let mut doc: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/designed/checkpoint-probe/document.json"
    ))
    .unwrap();
    let mut clock = example["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "clock")
        .unwrap()
        .clone();
    clock.as_object_mut().unwrap().remove("parentId");
    clock["properties"]["source"] = json!("internal");
    clock["properties"]["initialMs"] = json!(INITIAL_MS);
    clock["properties"]
        .as_object_mut()
        .unwrap()
        .remove("valueField");
    doc["elements"].as_array_mut().unwrap().push(clock);
    doc["fonts"] = example["fonts"].clone();
    doc["fields"].as_array_mut().unwrap().push(json!({"kind":"boolean", "id":"enabled", "label":"Running", "required":false, "default":false}));
    doc["actions"] = json!([{"kind":"setField", "id":"startClock", "name":"Start clock (test only)", "fieldId":"enabled", "value":true}]);
    doc
}

#[test]
fn countdown_derivative_validates_and_uses_reviewed_font_bytes() {
    let doc = document();
    noplayout_core::designed::parse_document(&serde_json::to_vec(&doc).unwrap()).unwrap();
    assert_eq!(
        doc["fonts"][0]["hash"],
        noplayout_core::editor::runtime::hex_sha256(FONT)
    );
    assert_eq!(
        doc["fonts"][0]["licenceHash"],
        noplayout_core::editor::runtime::hex_sha256(NOTICE)
    );
    assert_eq!(
        doc["elements"].as_array().unwrap().last().unwrap()["properties"]["source"],
        "internal"
    );
}

async fn setup(standby: bool, default_interval: bool) -> Result<(Engine, Instant, Value), String> {
    let e = Engine::start(
        "countdown",
        EngineOptions {
            standby,
            checkpoint_interval_ms: if default_interval {
                0
            } else {
                INTERVAL_OUT_OF_REACH_MS
            },
            root: None,
        },
    )
    .await?;
    if standby {
        e.wait_standby_ready().await?;
    }
    let dir = e.root.join("countdown-package");
    let doc = document();
    cef_designed::write_probe_document_package(&dir, &serde_json::to_vec(&doc).unwrap())?;
    std::fs::create_dir_all(dir.join("fonts")).map_err(|e| e.to_string())?;
    let hash = doc["fonts"][0]["hash"].as_str().unwrap();
    std::fs::write(dir.join(format!("fonts/{hash}.woff2")), FONT).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("fonts/OFL-Barlow.txt"), NOTICE).map_err(|e| e.to_string())?;
    let url = e.import(&dir).await?;
    let loaded = Instant::now();
    let outcome = e.ctl(&["load", LAYER, &url]).await?;
    check(
        outcome["result"]["statusCode"] == 200,
        format!("countdown load: {outcome}"),
    )?;
    tokio::time::sleep_until(loaded + Duration::from_secs(1)).await;
    let outcome = e.ctl(&["custom", LAYER, "startClock", "{}"]).await?;
    check(
        outcome["result"]["statusCode"] == 200,
        format!("startClock: {outcome}"),
    )?;
    // Sample at load +2 s, after the startClock boundary at +1 s, not in its dispatch
    // microtask (the host clock can still be just before the action's timestamp there).
    // The +4 s kill and exact comparison below are unchanged; this is not a tolerance.
    tokio::time::sleep_until(loaded + Duration::from_secs(2)).await;
    let start = e
        .journal()
        .iter()
        .find(|v| v["kind"] == "action" && v["entry"]["params"]["id"] == "startClock")
        .map(|v| v["entry"]["ts"].clone())
        .ok_or("startClock missing from journal")?;
    // Read actual text written by DesignedSurface at its actual server timestamp; not a
    // second call to the evaluator and not a timestamp fabricated from elapsed test time.
    observe(&e, &start).await?;
    Ok((e, loaded, start))
}

async fn observe(e: &Engine, start: &Value) -> Result<(i64, String), String> {
    let outcome = e
        .ctl(&["custom", LAYER, "probe_observe_clock", "{}"])
        .await?;
    check(
        outcome["result"]["statusCode"] == 200,
        format!("clock observation: {outcome}"),
    )?;
    let observed = &outcome["result"]["payload"];
    let text = observed["text"].as_str().ok_or("no painted clock text")?;
    let ts = &observed["paintTs"];
    let elapsed_us = if ts["mono"]["run"] == start["mono"]["run"] {
        ts["mono"]["us"].as_i64().ok_or("paint monotonic time")?
            - start["mono"]["us"].as_i64().ok_or("start monotonic time")?
    } else {
        ts["utcUs"].as_i64().ok_or("paint UTC time")?
            - start["utcUs"].as_i64().ok_or("start UTC time")?
    };
    check(elapsed_us >= 0, "paint precedes startClock")?;
    let remaining_us = (INITIAL_MS as i64 * 1000 - elapsed_us).max(0);
    // Countdown m:ss rounds upward. Exact equality: no added timing/pixel tolerance.
    let seconds = (remaining_us + 999_999) / 1_000_000;
    let expected = format!("{}:{:02}", seconds / 60, seconds % 60);
    check(
        text == expected,
        format!("painted={text} reference={expected} elapsedUs={elapsed_us}"),
    )?;
    check(
        observed["fontStatus"] == "loaded",
        format!("font not loaded: {observed}"),
    )?;
    let recovery = e.recovery().ok_or("no recovery health")?;
    check(
        recovery
            .instances
            .iter()
            .all(|i| i.copy_on_air.as_ref().is_none_or(|c| c.timers.is_empty())),
        "on-air clock must have no elapsed-time flag",
    )?;
    Ok((ts["utcUs"].as_i64().ok_or("paint UTC time")?, text.into()))
}

async fn ready_exact(e: &Engine) -> Result<CopyFidelity, String> {
    e.wait_standby_ready().await?;
    check(
        e.until(40, |e| super::fidelities(e).1.is_some()).await,
        "rebuilt standby copy missing",
    )?;
    let recovery = e.recovery().ok_or("no recovery health")?;
    check(
        recovery.standby.eligibility == StandbyEligibility::Exact,
        format!("standby is not Exact: {:?}", recovery.standby),
    )?;
    check(
        recovery.standby.inexact.is_empty(),
        "standby must not flag the clock",
    )?;
    Ok(super::fidelities(e).1.unwrap())
}

async fn committed_results(e: &Engine) -> Result<(), String> {
    let last = e.last_seq().await?;
    // The append worker flushes asynchronously after the API result. Wait for the real disk
    // record, retaining the exactly-one-per-seq assertion (never manufacture a result).
    check(
        e.until(10, |e| {
            cef_designed::one_result_each(&e.journal_results(), last).is_ok()
        })
        .await,
        format!("journal results not committed: {:?}", e.journal_results()),
    )?;
    cef_designed::one_result_each(&e.journal_results(), last)
}

async fn matrix(standby: bool, default_interval: bool) -> Result<String, String> {
    let (e, loaded, start) = setup(standby, default_interval).await?;
    if standby {
        ready_exact(&e).await?;
    }
    tokio::time::sleep_until(loaded + Duration::from_secs(4)).await;
    check(
        e.journal_checkpoints().is_empty(),
        "no checkpoint may exist at the first kill",
    )?;
    let first_kill = Instant::now();
    e.kill_renderer().await?;
    let first = observe(&e, &start).await?;
    let kind = e.recovery().and_then(|r| r.last_failover.map(|f| f.kind));
    check(
        kind == Some(if standby {
            FailoverKind::Warm
        } else {
            FailoverKind::Cold
        }),
        format!("wrong recovery path: {kind:?}"),
    )?;
    if standby {
        let fidelity = ready_exact(&e).await?;
        check(
            fidelity == CopyFidelity::ReplayedTimed,
            format!("first rebuilt standby: {fidelity:?}"),
        )?;
    } else {
        check(
            super::fidelities(&e).0 == Some(CopyFidelity::ReplayedTimed),
            "first cold copy must be replayedTimed",
        )?;
    }
    tokio::time::sleep_until(first_kill + Duration::from_secs(20)).await;
    let before_second = observe(&e, &start).await?;
    check(
        before_second.0 > first.0 && before_second.1 != first.1,
        "the real countdown must continue between kills",
    )?;
    if default_interval {
        check(
            !e.journal_checkpoints().is_empty(),
            "default interval must take a cut before the second kill",
        )?;
    } else {
        check(
            e.journal_checkpoints().is_empty() && e.counter("checkpointRecorded") == 0,
            "no-checkpoint lane must remain cut-free",
        )?;
    }
    if standby {
        ready_exact(&e).await?;
    }
    e.kill_renderer().await?;
    let second = observe(&e, &start).await?;
    let promoted = super::fidelities(&e).0;
    if standby {
        check(
            promoted == Some(CopyFidelity::ReplayedTimed),
            format!("second warm copy must be replayedTimed: {promoted:?}"),
        )?;
    }
    if !standby {
        let expected = if default_interval {
            CopyFidelity::CheckpointExact
        } else {
            CopyFidelity::ReplayedTimed
        };
        check(
            promoted == Some(expected),
            format!("second cold copy {promoted:?}, expected {expected:?}"),
        )?;
    }
    // A warm standby that was rebuilt before the first cut remains replayedTimed. After the
    // second promotion its replacement uses the now-existing cut. An extra promotion proves
    // both copy classes without changing standby policy to pretend it upgraded in place.
    let mut checkpoint_promotion = None;
    if standby && default_interval {
        let fidelity = ready_exact(&e).await?;
        check(
            fidelity == CopyFidelity::CheckpointExact,
            format!("default-interval replacement: {fidelity:?}"),
        )?;
        e.kill_renderer().await?;
        checkpoint_promotion = super::fidelities(&e).0;
        check(
            checkpoint_promotion == Some(CopyFidelity::CheckpointExact),
            "checkpointed warm promotion missing",
        )?;
        observe(&e, &start).await?;
    }
    if !default_interval {
        check(
            e.journal_checkpoints().is_empty(),
            "no cut may appear after the second kill",
        )?;
    }
    committed_results(&e).await?;
    let detail = format!(
        "path={kind:?} defaultInterval={default_interval} first={} beforeSecond={} afterSecond={} promoted={promoted:?} checkpointPromotion={checkpoint_promotion:?} flags=none displayedUnit=exact checkpoints={}",
        first.1,
        before_second.1,
        second.1,
        e.journal_checkpoints().len()
    );
    e.ctl(&["dispose", LAYER]).await?;
    e.stop().await?;
    Ok(detail)
}

macro_rules! clock_case {
    ($name:ident, $standby:expr, $default:expr) => {
        #[tokio::test(flavor = "multi_thread")]
        #[ignore = "real CEF countdown; renderer bundle and M5 test-hook build required"]
        async fn $name() {
            case(TARGET, stringify!($name), matrix($standby, $default)).await;
        }
    };
}
clock_case!(edge1_countdown_warm_no_checkpoint_second_kill, true, false);
clock_case!(edge1_countdown_cold_no_checkpoint_second_kill, false, false);
clock_case!(
    edge1_countdown_warm_default_interval_promotes_both_copy_classes,
    true,
    true
);
clock_case!(
    edge1_countdown_cold_default_interval_second_kill,
    false,
    true
);

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF countdown; renderer bundle and M5 test-hook build required"]
async fn edge1_countdown_k7_before_first_checkpoint_uses_original_start_time() {
    case(
        TARGET,
        "edge1_countdown_k7_before_first_checkpoint_uses_original_start_time",
        async {
            let (e, loaded, start) = setup(false, false).await?;
            tokio::time::sleep_until(loaded + Duration::from_secs(4)).await;
            check(
                e.journal_checkpoints().is_empty(),
                "K7 must precede any checkpoint",
            )?;
            let before = observe(&e, &start).await?;
            let root = e.die().await;
            let e = Engine::start(
                "countdown-k7",
                EngineOptions {
                    standby: false,
                    checkpoint_interval_ms: INTERVAL_OUT_OF_REACH_MS,
                    root: Some(root),
                },
            )
            .await?;
            e.restore(true).await?;
            check(
                e.until(40, |e| super::fidelities(e).0.is_some()).await,
                "K7 restored copy missing",
            )?;
            check(
                super::fidelities(&e).0 == Some(CopyFidelity::ReplayedTimed),
                "K7 copy must be replayedTimed",
            )?;
            let after = observe(&e, &start).await?;
            check(
                after.0 > before.0 && after.1 != before.1,
                "K7 clock must include engine downtime",
            )?;
            check(
                e.journal_checkpoints().is_empty(),
                "K7 lane must remain cut-free",
            )?;
            committed_results(&e).await?;
            let detail = format!(
                "before={} after={} crossRun=true displayedUnit=exact flags=none checkpoints=0",
                before.1, after.1
            );
            e.ctl(&["dispose", LAYER]).await?;
            e.stop().await?;
            Ok(detail)
        },
    )
    .await;
}
