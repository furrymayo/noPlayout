//! The independent reviewers' synthetic S7b controls, kept as regression tests through the real
//! [`judge_run`] / [`series_verdict`] (ADR 0110 round-2 and round-3 amendments). Not hardware
//! timing evidence: every stream below is synthetic. Round 2 (t_8827e0ef `review_probe.rs`): a
//! continuous KEY 700 ms behind its FILL must not backdate t1. Round 3 (t_6d1aa9d9
//! `extra_probe.rs`): a stale KEY for 3 s, a frozen matched picture and backwards matched paints
//! must not count as a 2 s stay; leading / small-delay KEY and short tails stay controls.
//! Adapted only for `cargo fmt` and clippy; scenes and assertions are the reviewers'.

use crate::s7b::{RunRecord, RxFrame, judge_run, series_verdict};
use noplayout_oracle::decode::Probe;

const P: u64 = 16_683_333;
const T0: u64 = 1_000_000_000;
const STAY: u64 = 2_000_000_000;
const WANT: Probe = Probe {
    counter: 3,
    hash: 7,
    step: Some(0),
};

/// Continuous planes; the probe shows `WANT` from 200 ms after the injection; KEY `delay` ns
/// behind (negative: ahead of) its FILL with the same timecode and paint.
fn scene(delay: i64) -> (Vec<RxFrame>, Vec<RxFrame>) {
    let fill: Vec<_> = (0..480)
        .map(|k| RxFrame {
            plane: "fill".into(),
            arrival_ns: k * P,
            tc: k as i64,
            a: Some(3 | 7 << 16),
            b: Some(k as u32),
            probe: (k * P >= T0 + 200_000_000).then_some(WANT),
            alpha_n: None,
        })
        .collect();
    let key = fill
        .iter()
        .map(|f| RxFrame {
            plane: "key".into(),
            arrival_ns: f.arrival_ns.saturating_add_signed(delay),
            tc: f.tc,
            a: None,
            b: None,
            probe: None,
            alpha_n: f.b,
        })
        .collect();
    (fill, key)
}

fn result(fill: &[RxFrame], key: &[RxFrame]) -> (Option<u64>, String) {
    let j = judge_run(fill, key, T0, P as f64, STAY, &WANT);
    let rec = RunRecord {
        error: j.outage.t1_ns.is_none(),
        outage_ms: j.outage.t1_ns.map(|t| (t - T0) as f64 / 1e6),
        fill_gaps_over_100ms: j.outage.gaps_over_100ms,
        key_gaps_over_100ms: j.key_gaps_over_100ms,
    };
    let verdict = series_verdict(Some(500.0), true, true, 1, &[rec]).0;
    println!(
        "t1_ms={:?} fill_gap={} key_gap={} verdict={}",
        j.outage.t1_ns.map(|t| (t - T0) as f64 / 1e6),
        j.outage.max_gap_ms,
        j.key_max_gap_ms,
        verdict
    );
    (j.outage.t1_ns, verdict)
}

// ---- round 2 (t_8827e0ef) ----

#[test]
fn delayed_matching_key_cannot_backdate_restore_before_pair_available() {
    // Both planes flow continuously. KEY is 700 ms behind, with matching TC/content.
    let (fill, key) = scene(700_000_000);
    let j = judge_run(&fill, &key, T0, P as f64, STAY, &WANT);
    let t1 = j.outage.t1_ns.expect("eventually restores");
    let first = fill
        .iter()
        .find(|f| f.arrival_ns >= T0 + 200_000_000)
        .unwrap()
        .tc;
    let first_pair_key = key.iter().find(|k| k.tc == first).unwrap().arrival_ns;
    let (_, verdict) = result(&fill, &key);
    assert!(
        t1 >= first_pair_key,
        "t1 predates arrival of its required matching KEY"
    );
    assert_eq!(verdict, "FAIL");
}

#[test]
fn healthy_pair_is_positive_control() {
    let (fill, key) = scene(300_000);
    assert_eq!(result(&fill, &key).1, "pass");
}

// ---- round 3 (t_6d1aa9d9) ----

#[test]
fn leading_and_small_delayed_controls() {
    for delay in [-50_000_000, 150_000_000] {
        let (f, k) = scene(delay);
        assert_eq!(result(&f, &k).1, "pass");
    }
}

#[test]
fn either_short_tail_cannot_restore() {
    for plane in ["fill", "key"] {
        let (mut f, mut k) = scene(300_000);
        if plane == "fill" {
            f.retain(|v| v.arrival_ns < T0 + 1_200_000_000)
        } else {
            k.retain(|v| v.arrival_ns < T0 + 1_200_000_000)
        };
        assert_eq!(result(&f, &k).0, None);
    }
}

#[test]
fn frozen_matching_picture_during_stay_is_not_continuous_recovery() {
    let (mut f, mut k) = scene(300_000);
    // Correct first pair at +201 ms, then both planes repeat that paint forever while
    // timecodes advance.
    let first = f.iter().find(|v| v.probe == Some(WANT)).unwrap().b.unwrap();
    for v in &mut f {
        if v.probe == Some(WANT) {
            v.b = Some(first);
        }
    }
    for v in &mut k {
        if v.tc >= first as i64 {
            v.alpha_n = Some(first);
        }
    }
    let (t1, v) = result(&f, &k);
    assert!(
        t1.is_none(),
        "a fresh first pair followed by frozen FILL/KEY for the entire stay must not restore; got {v}"
    );
}

#[test]
fn future_keys_cannot_prove_a_stale_key_stay_window() {
    let (f, mut k) = scene(300_000);
    let first = f.iter().find(|v| v.probe == Some(WANT)).unwrap().tc;
    let frozen = k.iter().find(|v| v.tc == first).unwrap().clone();
    for v in &mut k {
        if v.tc > first {
            v.arrival_ns += 3_000_000_000;
        }
    }
    // Keep KEY arrivals healthy, but the current KEY is stale for three seconds after t1.
    for i in 1..=180 {
        let mut stale = frozen.clone();
        stale.arrival_ns += i * P;
        k.push(stale);
    }
    k.sort_by_key(|v| v.arrival_ns);
    let (t1, v) = result(&f, &k);
    assert!(
        t1.is_none_or(|t| t >= frozen.arrival_ns + 3_000_000_000),
        "future matching KEYs cannot certify 2s during which only stale KEY was present; got {v}"
    );
}

#[test]
fn backward_matching_paints_during_stay_are_not_continuous_recovery() {
    let (mut f, mut k) = scene(300_000);
    for (i, v) in f.iter_mut().enumerate() {
        if v.arrival_ns >= T0 + 400_000_000 {
            v.b = Some(if i % 2 == 0 { 90 } else { 80 });
        }
    }
    for (v, fill) in k.iter_mut().zip(&f) {
        v.alpha_n = fill.b;
    }
    assert_eq!(
        result(&f, &k).0,
        None,
        "backwards paired paint counters cannot constitute 2s continuity"
    );
}
