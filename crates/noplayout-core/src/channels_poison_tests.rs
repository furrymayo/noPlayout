//! Poison-action recovery (§2.13.3, ADR 0067, D-030) end to end: the real supervisor, host bus
//! and journal, fake renderer children running fake program pages that hang on a named
//! `customAction` (`page_markers` in `channels_tests.rs`). No CEF.
//!
//! The fake page logs every hang it enters to `events.jsonl` (`pageEvent: hung`, with its
//! incarnation and whether it met the action live or replayed from a `Snapshot`). That log is
//! the tests' own replay evidence: it says which incarnation actually froze on which seq,
//! independent of what the engine concluded.
//!
//! `k2g_first::k2g_first_cold_replay_still_quarantines_the_poison_action` (in
//! `channels_poison_k2g_first_tests.rs`) is the December K2g-first failure (t_ae6e1cca,
//! t_4c67f271): it is expected to FAIL until the approved product fix lands. The tests here are
//! controls that hold on main today and must keep holding after it.
use super::*;
use crate::hostbus::state::{Command, Target};
use serde_json::Value;

const POISON: &str = "showMessage";
const LAYER: u32 = 10;

/// The channel's supervisor view (`ctl supervisor`), `Null` before the first publish.
fn view(r: &Rig) -> Value {
    r.health
        .snapshot()
        .channels
        .into_iter()
        .find(|c| c.id == "1")
        .and_then(|c| c.supervisor)
        .unwrap_or(Value::Null)
}

/// Poll `ok` every 50 ms for up to `secs` seconds.
async fn until(secs: u64, mut ok: impl FnMut() -> bool) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    while tokio::time::Instant::now() < deadline {
        if ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    ok()
}

/// Every hang a fake page entered: `(inc, seq, replay)`.
fn hangs(r: &Rig) -> Vec<(u64, u64, bool)> {
    r.log()
        .iter()
        .filter(|v| v["pageEvent"] == "hung")
        .filter_map(|v| Some((v["inc"].as_u64()?, v["seq"].as_u64()?, v["replay"] == true)))
        .collect()
}

fn kinds(v: &Value) -> Vec<String> {
    v["records"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            format!(
                "{}/{}",
                r["kind"].as_str().unwrap_or("?"),
                r["path"].as_str().unwrap_or("?")
            )
        })
        .collect()
}

fn quarantined(v: &Value) -> Vec<(String, u64)> {
    v["quarantined"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|q| {
            (
                q["action"].as_str().unwrap_or("?").to_owned(),
                q["seq"].as_u64().unwrap_or(0),
            )
        })
        .collect()
}

/// A rig with fake pages and the given markers, channel 1 added with a ready standby and one
/// graphic loaded on [`LAYER`] (answered). Returns the channel's host-bus handle.
async fn on_air(markers: &[(&str, &str)]) -> (Rig, crate::hostbus::ChannelHandle) {
    let r = Rig::start();
    fs::write(r.root.join("fake-pages"), "").unwrap();
    for (name, body) in markers {
        fs::write(r.root.join(name), body).unwrap();
    }
    r.manager.add(r.spec("1")).await.unwrap();
    assert!(
        until(15, || view(&r)["standbyReady"] == true).await,
        "the standby never became ready: {}",
        view(&r)
    );
    // K3a only judges an active whose page registered more than BEAT_DEADLINE_LOADING (2 s)
    // ago (D-028). The active registered before the standby was ready, so 2.5 s from here puts
    // every silence below on the ordinary K3a/K3b path instead of inside start-up, where a
    // short silence would pass for the wrong reason.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let ch = r.bus.channel("1").unwrap();
    let (_, rx) = ch
        .command(Command::Load {
            layer: LAYER,
            graphic_url: "/g".into(),
            data: None,
            cued: false,
        })
        .await
        .unwrap();
    // A `slow-load` page answers late; every other load is answered at once.
    let res = tokio::time::timeout(Duration::from_secs(5), rx).await;
    assert!(
        matches!(res, Ok(Ok(_))),
        "the load was not answered: {res:?}"
    );
    (r, ch)
}

async fn custom(
    ch: &crate::hostbus::ChannelHandle,
    id: &str,
) -> (
    u64,
    tokio::sync::oneshot::Receiver<crate::hostbus::wire::PageResult>,
) {
    let (d, rx) = ch
        .command(Command::Custom {
            target: Target::Layer(LAYER),
            id: id.into(),
            payload: None,
            skip_animation: false,
        })
        .await
        .unwrap();
    (d.seq, rx)
}

/// K2g on demand: the fake output reports one `PaintStall` for the current active.
async fn paint_stall(r: &Rig) -> u64 {
    let inc = view(r)["activeInc"].as_u64().expect("an active renderer");
    fs::write(r.root.join("paint-stall"), inc.to_string()).unwrap();
    r.manager
        .send_output("1", Down::NdiCheckAgain)
        .await
        .unwrap();
    inc
}

/// Wait until the supervisor publishes its standby as not promotable (the standby page has
/// stopped too), so a K2g now takes the cold path, as in the December runs. Without this the
/// K2g can land while the standby still counts as ready and recovery is a warm promotion.
async fn standby_not_promotable(r: &Rig) {
    assert!(
        until(3, || view(r)["standbyEligibility"] == "not-ready").await,
        "the standby never stopped counting as promotable: {}",
        view(r)["standbyEligibility"]
    );
}

/// Positive control (holds on main): the poison action hangs both pages live; K3a opens the
/// watch, K3b quarantines exactly that action within the bound, a benign command queued behind
/// it is not blamed (the Dec 8 wrong-count signature), and the restored channel does not
/// replay the quarantined action.
#[tokio::test(flavor = "multi_thread")]
async fn live_poison_action_is_quarantined_and_not_replayed() {
    let _fork = crate::FORK_GUARD.read().await;
    let (r, ch) = on_air(&[("poison", POISON)]).await;
    let before = (
        view(&r)["activeInc"].as_u64(),
        view(&r)["standbyInc"].as_u64(),
    );
    let (seq, _rx) = custom(&ch, POISON).await;
    assert!(
        until(3, || hangs(&r)
            .iter()
            .filter(|h| h.1 == seq && !h.2)
            .count()
            >= 2)
        .await,
        "both pages should hang on the live action: {:?}",
        hangs(&r)
    );
    let (count, _rx2) = custom(&ch, "count").await;
    let t = tokio::time::Instant::now();
    assert!(
        until(6, || !quarantined(&view(&r)).is_empty()
            || view(&r)["red"] == true)
        .await,
        "no quarantine: {}",
        view(&r)
    );
    let took = t.elapsed();
    let v = view(&r);
    assert_eq!(quarantined(&v), vec![(POISON.to_owned(), seq)], "{v}");
    assert_ne!(seq, count);
    assert_eq!(v["red"], false, "{v}");
    assert!(kinds(&v).iter().any(|k| k == "K3b/cold"), "{:?}", kinds(&v));
    assert!(took < Duration::from_secs(4), "K3b took {took:?}");
    // The cold restore's fresh pages skip the quarantined entry: no replay hang after it.
    assert!(
        until(6, || view(&r)["standbyReady"] == true).await,
        "the restored channel never got a ready standby: {}",
        view(&r)
    );
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let v = view(&r);
    let replays: Vec<_> = hangs(&r).into_iter().filter(|h| h.2).collect();
    assert!(
        replays.is_empty(),
        "the quarantined action was replayed: {replays:?}"
    );
    assert_eq!(
        kinds(&v).len(),
        1,
        "a failure followed the K3b one: {:?}",
        kinds(&v)
    );
    assert_ne!((v["activeInc"].as_u64(), v["standbyInc"].as_u64()), before);
    r.stop().await;
}

/// Negative control (holds on main; must hold after the fix): a valid long action (1.2 s, a
/// weather/Lottie-style slow apply) preempted by K2g on the cold path, while both pages are
/// still silent on it. The cold restore replays it, the fresh page is silent while it applies,
/// then catches up. Nothing is quarantined and the channel is not red. This is the false
/// positive a cross-restore suspect must not produce.
#[tokio::test(flavor = "multi_thread")]
async fn k2g_first_cold_replay_of_a_valid_long_action_is_not_quarantined() {
    let _fork = crate::FORK_GUARD.read().await;
    let (r, ch) = on_air(&[("slow-action", "longAction 1200")]).await;
    let (_seq, _rx) = custom(&ch, "longAction").await;
    standby_not_promotable(&r).await;
    paint_stall(&r).await;
    assert!(
        until(3, || !kinds(&view(&r)).is_empty()).await,
        "K2g did not fire: {}",
        view(&r)
    );
    assert_eq!(
        kinds(&view(&r)).first().map(String::as_str),
        Some("K2g/cold"),
        "not the K2g-first cold order: {:?}",
        kinds(&view(&r))
    );
    assert!(
        until(15, || view(&r)["standbyReady"] == true).await,
        "the restored channel never got a ready standby: {}",
        view(&r)
    );
    tokio::time::sleep(Duration::from_secs(3)).await;
    let v = view(&r);
    assert!(
        quarantined(&v).is_empty(),
        "a valid action was quarantined: {v}"
    );
    assert_eq!(v["red"], false, "{v}");
    assert_eq!(kinds(&v).len(), 1, "only the K2g restore: {:?}", kinds(&v));
    r.stop().await;
}

/// Negative control (holds on main): a valid long action without K2g. K3a opens the watch, the
/// active answers inside the window, K3b rules `Cleared`: no failure, no quarantine. The
/// standby is slower (1.3 s against 0.9 s), so the standby getting past the action first (a
/// legitimate warm K3a, ADR 0067) cannot happen here even on a loaded host.
#[tokio::test(flavor = "multi_thread")]
async fn a_valid_long_action_clears_the_poison_watch() {
    let _fork = crate::FORK_GUARD.read().await;
    let (r, ch) = on_air(&[]).await;
    let v = view(&r);
    let (active, standby) = (
        v["activeInc"].as_u64().unwrap(),
        v["standbyInc"].as_u64().unwrap(),
    );
    fs::write(
        r.root.join("slow-action"),
        format!("longAction 900 {active}\nlongAction 1300 {standby}\n"),
    )
    .unwrap();
    let (_seq, rx) = custom(&ch, "longAction").await;
    let res = tokio::time::timeout(Duration::from_secs(3), rx).await;
    assert!(
        matches!(res, Ok(Ok(_))),
        "the long action was not answered: {res:?}"
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    let v = view(&r);
    assert!(quarantined(&v).is_empty(), "{v}");
    assert!(
        kinds(&v).is_empty(),
        "a valid long action failed a renderer: {:?}",
        kinds(&v)
    );
    r.stop().await;
}

/// Negative control (holds on main): a slow load, 1.7 s silent while `Loading`. That is inside
/// the 2 s loading deadline but past the 500 ms ordinary deadline plus K3b's 1 s window, so if
/// a load were judged on the ordinary line it would be quarantined; it must be neither a
/// failure nor a quarantine.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_load_is_not_a_failure() {
    let _fork = crate::FORK_GUARD.read().await;
    let (r, _ch) = on_air(&[("slow-load", "1700")]).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let v = view(&r);
    assert!(quarantined(&v).is_empty(), "{v}");
    assert!(
        kinds(&v).is_empty(),
        "a slow load failed a renderer: {:?}",
        kinds(&v)
    );
    r.stop().await;
}

/// Negative control (holds on main; must hold after the fix): the active applies the action
/// (its beat says so) and then freezes on something else, a checkpoint tail or CPU stall, with
/// the result unsent, while the standby is stuck on the same action. ADR 0067 keeps an action
/// the active has applied out of K3b: this is a K3a restore and nothing is quarantined.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_the_active_applied_before_freezing_is_not_quarantined() {
    let _fork = crate::FORK_GUARD.read().await;
    let (r, ch) = on_air(&[]).await;
    let v = view(&r);
    let (active, standby) = (
        v["activeInc"].as_u64().unwrap(),
        v["standbyInc"].as_u64().unwrap(),
    );
    fs::write(r.root.join("stall-after-apply"), format!("tail {active}")).unwrap();
    fs::write(r.root.join("poison"), "tail").unwrap();
    fs::write(r.root.join("poison-inc"), standby.to_string()).unwrap();
    let (seq, _rx) = custom(&ch, "tail").await;
    assert!(
        until(3, || r.log().iter().any(|v| v["pageEvent"]
            == "stalledAfterApply"
            && v["seq"] == seq)
            && hangs(&r).iter().any(|h| h.0 == standby && h.1 == seq))
        .await,
        "the active should apply then stall, the standby hang: {:?}",
        r.log()
            .iter()
            .filter(|v| v.get("pageEvent").is_some())
            .collect::<Vec<_>>()
    );
    assert!(
        until(5, || !kinds(&view(&r)).is_empty()).await,
        "the frozen active was never failed: {}",
        view(&r)
    );
    assert!(
        until(15, || view(&r)["standbyReady"] == true).await,
        "the restored channel never got a ready standby: {}",
        view(&r)
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    let v = view(&r);
    assert!(
        quarantined(&v).is_empty(),
        "an action the active had applied was quarantined: {v}"
    );
    assert_eq!(v["red"], false, "{v}");
    let k = kinds(&v);
    assert!(
        k.len() == 1 && k[0].starts_with("K3a/"),
        "expected one K3a restore: {k:?}"
    );
    r.stop().await;
}
