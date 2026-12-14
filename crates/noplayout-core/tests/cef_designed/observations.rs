//! Real-page timing observations. The observer never enters a production host/runtime bundle.
use super::cef_designed::{
    self, Engine, EngineOptions, INTERVAL_OUT_OF_REACH_MS, LAYER, case, check,
};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub fn observed_host(root: &Path) -> Result<PathBuf, String> {
    let host = root.join("observed-host");
    std::fs::create_dir_all(&host).map_err(|e| e.to_string())?;
    for name in ["renderer.html", "editor.html", "ograf-host.js", "editor.js"] {
        let bytes = std::fs::read(cef_designed::repo().join("web/dist/host").join(name))
            .map_err(|e| e.to_string())?;
        let bytes = if name.ends_with(".html") {
            let html = String::from_utf8(bytes).map_err(|e| e.to_string())?;
            check(
                html.matches("<head>").count() == 1,
                "host head injection boundary differs",
            )?;
            html.replacen(
                "<head>",
                &format!(
                    "<head><script>{}</script>",
                    include_str!(
                        "../../../../fixtures/designed/checkpoint-probe/protocol-observer.js"
                    )
                ),
                1,
            )
            .into_bytes()
        } else {
            bytes
        };
        std::fs::write(host.join(name), bytes).map_err(|e| e.to_string())?;
    }
    Ok(host)
}

#[test]
fn observation_host_preserves_production_javascript_and_has_no_launch_credential_capture() {
    let root =
        std::env::temp_dir().join(format!("m5-observed-host-{}", noplayout_core::new_token()));
    let host = observed_host(&root).unwrap();
    for name in ["ograf-host.js", "editor.js"] {
        assert_eq!(
            std::fs::read(host.join(name)).unwrap(),
            std::fs::read(cef_designed::repo().join("web/dist/host").join(name)).unwrap()
        );
    }
    let script =
        include_str!("../../../../fixtures/designed/checkpoint-probe/protocol-observer.js");
    assert!(!script.contains(".token") && !script.contains(".url"));
    assert!(!script.contains("</script>"));
    std::fs::remove_dir_all(root).unwrap();
}

pub async fn observe(e: &Engine) -> Result<Value, String> {
    let value = e
        .ctl(&["custom", LAYER, "probe_observe_protocol", "{}"])
        .await?;
    check(
        value["result"]["statusCode"] == 200,
        format!("protocol observation: {value}"),
    )?;
    Ok(value["result"]["payload"].clone())
}

async fn observe_active(e: &Engine) -> Result<Value, String> {
    let view = e.ctl(&["inspect"]).await?;
    let active = view["pages"]
        .as_array()
        .ok_or("page inspection missing")?
        .iter()
        .find(|p| p["role"] == "program" && p["inc"] == view["activeInc"])
        .ok_or("active program page inspection missing")?;
    let mut value = observe(e).await?;
    check(
        active["lastBeat"].is_number()
            && value["up"].as_array().is_some_and(|up| {
                up.iter().any(|v| {
                    v["type"] == "Beat"
                        && v["n"] == active["lastBeat"]
                        && v["lagMs"].as_f64() == active["lagMs"].as_f64()
                        && v["lastAppliedSeq"] == active["lastAppliedSeq"]
                })
            }),
        "program inspection differs from the actual native Beat",
    )?;
    value["diagnostics"] = serde_json::json!({"inc":active["inc"],"lastBeat":active["lastBeat"],"lagMs":active["lagMs"],"lastAppliedSeq":active["lastAppliedSeq"]});
    Ok(value)
}

fn not_before(a: &Value, b: &Value) -> bool {
    a["mono"]["run"].is_string()
        && a["mono"]["run"] == b["mono"]["run"]
        && a["mono"]["us"]
            .as_u64()
            .zip(b["mono"]["us"].as_u64())
            .is_some_and(|(a, b)| a >= b)
        && a["utcUs"]
            .as_u64()
            .zip(b["utcUs"].as_u64())
            .is_some_and(|(a, b)| a >= b)
}

pub fn verify(value: &Value, original_load: Option<&Value>, replay: bool) -> Result<(), String> {
    let inputs = value["inputs"]
        .as_array()
        .ok_or("received inputs missing")?;
    let load = inputs
        .iter()
        .find(|i| i["method"] == "load")
        .ok_or("received load missing")?;
    let down = value["down"]
        .as_array()
        .ok_or("native socket observations missing")?;
    let snapshot = down
        .iter()
        .find(|m| m["type"] == "Snapshot")
        .ok_or("native Snapshot missing")?;
    let native_load = if replay {
        &snapshot["layers"][0]["loadTs"]
    } else {
        &down
            .iter()
            .find(|m| m["type"] == "Action" && m["method"] == "load")
            .ok_or("native load Action missing")?["ts"]
    };
    check(
        load["ts"] == *native_load && native_load.is_object(),
        "runtime input differs from native load timestamp",
    )?;
    if let Some(ts) = original_load {
        check(load["ts"] == *ts, "runtime did not receive original loadTs")?;
    }
    check(load["replay"] == replay, "load replay flag differs")?;
    for pair in inputs.windows(2) {
        check(
            not_before(&pair[1]["ts"], &pair[0]["ts"]),
            "received action timestamps went backwards",
        )?;
    }
    check(
        not_before(&value["now2"], &value["now1"]),
        "serverNow went backwards",
    )?;
    check(
        not_before(&value["now1"], &snapshot["serverNow"]),
        "serverNow did not advance from Snapshot",
    )?;
    let sync = down
        .iter()
        .rev()
        .find(|m| m["type"] == "TimeSync")
        .ok_or("no actual periodic TimeSync received")?;
    check(
        not_before(&value["now1"], &sync["serverNow"]),
        "serverNow did not advance from TimeSync",
    )?;
    if replay {
        let layers = snapshot["layers"]
            .as_array()
            .ok_or("Snapshot layers missing")?;
        check(
            layers.len() == 1 && Some(&layers[0]["loadTs"]) == original_load,
            "replacement Snapshot loadTs differs",
        )?;
        for action in layers[0]["journal"]
            .as_array()
            .ok_or("Snapshot journal missing")?
        {
            check(
                inputs
                    .iter()
                    .any(|i| i["ts"] == action["ts"] && i["replay"] == true),
                "replacement lost an original journal timestamp",
            )?;
        }
    }
    check(
        value["up"].as_array().is_some_and(|up| {
            up.iter().any(|m| {
                m["type"] == "Beat"
                    && m["lagMs"]
                        .as_f64()
                        .is_some_and(|v| v.is_finite() && v >= 0.0)
            })
        }),
        "real page Beat lag missing",
    )?;
    Ok(())
}

#[test]
fn verification_rejects_missing_sync_rewritten_load_and_backwards_time() {
    // Synthetic validator vectors only; never real-page evidence or receipt entries.
    use serde_json::json;
    let ts = |us| json!({"utcUs":us,"mono":{"run":"unit-vector","us":us}});
    let sample = json!({
        "inputs":[{"method":"load","ts":ts(1),"replay":false},
                  {"method":"customAction","ts":ts(2),"replay":false}],
        "down":[{"type":"Snapshot","serverNow":ts(0),"layers":[]},
                {"type":"Action","method":"load","ts":ts(1)},
                {"type":"TimeSync","serverNow":ts(2)}],
        "up":[{"type":"Beat","lagMs":0}],"now1":ts(3),"now2":ts(4)
    });
    verify(&sample, Some(&ts(1)), false).unwrap();
    let mut missing = sample.clone();
    missing["down"].as_array_mut().unwrap().pop();
    assert!(verify(&missing, Some(&ts(1)), false).is_err());
    let mut rewritten = sample.clone();
    rewritten["inputs"][0]["ts"] = ts(2);
    assert!(verify(&rewritten, None, false).is_err());
    let mut backwards = sample.clone();
    backwards["now2"] = ts(0);
    assert!(verify(&backwards, None, false).is_err());
    let mut replay = sample;
    replay["inputs"][0]["replay"] = json!(true);
    replay["inputs"][1]["replay"] = json!(true);
    replay["down"][0]["layers"] = json!([{"loadTs":ts(1),"journal":[{"ts":ts(2)}]}]);
    verify(&replay, Some(&ts(1)), true).unwrap();
    replay["down"][0]["layers"][0]["journal"][0]["ts"] = ts(99);
    assert!(verify(&replay, Some(&ts(1)), true).is_err());
}

fn all_visible(value: &Value) -> bool {
    value["visibility"].as_array().is_some_and(|nodes| {
        !nodes.is_empty() && nodes.iter().all(|n| n["visibility"] == "visible")
    })
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF program/replacement/private-editor protocol and presentation matrix"]
async fn item7_three_roles_receive_original_time_sync_lag_and_isolated_presentation() {
    case(super::TARGET, "item7_three_roles_receive_original_time_sync_lag_and_isolated_presentation", async {
        let root = std::env::temp_dir().join(format!("m5-observation-{}", noplayout_core::new_token()));
        let host = observed_host(&root)?;
        let e = Engine::start_with_host("protocol", EngineOptions { standby:true, checkpoint_interval_ms:INTERVAL_OUT_OF_REACH_MS, root:None }, Some(host.clone())).await?;
        e.wait_standby_ready().await?;
        e.load_probe().await?;
        let load_ts = e.journal().iter().find(|v| v["kind"] == "load").ok_or("load journal missing")?["ts"].clone();
        let blocked = e.ctl_background(&["custom", LAYER, "probe_block", "{}"]);
        tokio::time::sleep(Duration::from_millis(20)).await;
        check(e.bump("a", None).await?["result"]["statusCode"] == 200, "live action after throttle")?;
        check(blocked.await.map_err(|e| e.to_string())??["result"]["statusCode"] == 200, "page throttle failed")?;
        check(e.until(10, |e| e.supervisor().is_some_and(|v| v["pages"].as_array().is_some_and(|p| p.iter().any(|p| p["lagMs"].as_f64().is_some_and(|lag| lag>0.0))))).await, "throttled real page lag never reached Health")?;
        tokio::time::sleep(Duration::from_secs(6)).await;
        let program = observe_active(&e).await?;
        verify(&program, Some(&load_ts), false)?;
        check(program["role"] == "program" && all_visible(&program), "program role/presentation differs")?;
        e.kill_renderer().await?;
        e.wait_standby_ready().await?;
        let view = e.ctl(&["inspect"]).await?;
        let replacement_inc = view["pages"].as_array().ok_or("pages missing")?.iter().find(|p| p["role"] == "program" && p["inc"] != view["activeInc"]).ok_or("replacement page missing")?["inc"].clone();
        // Preserve the existing recovery guard; only promote the specifically observed copy.
        tokio::time::sleep(Duration::from_secs(20)).await;
        e.kill_renderer().await?;
        check(e.ctl(&["inspect"]).await?["activeInc"] == replacement_inc, "observed replacement was not promoted")?;
        let replacement = observe_active(&e).await?;
        verify(&replacement, Some(&load_ts), true)?;
        check(all_visible(&replacement), "replacement presentation differs")?;
        let before = e.ctl(&["custom", LAYER, "v_noplayout_checkpoint", "{}"]).await?;
        check(before["result"]["statusCode"] == 200, "program state observation failed")?;
        let editor = super::private_observations::exercise(&root, &host).await?;
        check(editor["role"] == "editor", "not the real private editor")?;
        verify(&editor, None, false)?;
        check(editor["visibility"].as_array().is_some_and(|nodes| nodes.iter().any(|n| n["id"] == "bar-a" && n["visibility"] == "hidden")), "private presentation did not hide bar-a")?;
        let after = e.ctl(&["custom", LAYER, "v_noplayout_checkpoint", "{}"]).await?;
        check(after["result"]["statusCode"] == 200 && before["result"]["payload"] == after["result"]["payload"], "private presentation changed program checkpoint state")?;
        check(all_visible(&observe(&e).await?), "private presentation escaped to program")?;
        let detail = format!("matrix=COMPLETE program=original-loadTs/received-ts/periodic-TimeSync/serverNow/Health-lag/visible replacementInc={replacement_inc} replacement=original-loadTs/journal-ts/periodic-TimeSync/serverNow/Beat-lag/visible privateEditor=received-native-load-ts/periodic-TimeSync/serverNow/matched-Beat-diagnostics/hidden-presentation losslessBytesChanged=true checkpointStateUnchanged=true programStillVisible=true privateDiagnostics={}", editor["diagnostics"]);
        e.ctl(&["dispose", LAYER]).await?;
        e.stop().await?;
        std::fs::remove_dir_all(root).map_err(|e| e.to_string())?;
        if let Some(dir) = std::env::var_os(noplayout_core::paths::ENV_DATA_DIR) {
            let path = PathBuf::from(dir).join("m5-item7-observations.json");
            let evidence = serde_json::json!({"head":cef_designed::build_head(),"program":program,"replacement":replacement,"editor":editor});
            std::fs::write(path, serde_json::to_vec_pretty(&evidence).unwrap()).map_err(|e| e.to_string())?;
        }
        Ok(detail)
    }).await;
}
