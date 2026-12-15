use crate::conformance::sample;
use crate::pixels::{H, Image, W, check_ramp, diff};
use serde_json::json;

#[test]
fn sample_prefers_defaults_then_enums_then_types() {
    let s = json!({"type": "object", "properties": {
        "team": {"type": "string", "enum": ["away", "home"], "default": "home"},
        "side": {"type": "string", "enum": ["l", "r"]},
        "points": {"type": "integer", "minimum": -3},
        "n": {"type": "number"},
        "on": {"type": "boolean"},
        "items": {"type": "array"},
        "label": {"type": "string"},
        "nested": {"type": "object", "properties": {"x": {"type": "integer", "default": 7}}}
    }});
    assert_eq!(
        sample(&s),
        json!({"team": "home", "side": "l", "points": -3, "n": 1, "on": false,
               "items": [], "label": "", "nested": {"x": 7}})
    );
}

fn blank() -> Image {
    Image(vec![0; W * H * 4])
}

#[test]
fn diff_compares_premultiplied_colour_and_alpha() {
    let (a, mut b) = (blank(), blank());
    b.0[..4].copy_from_slice(&[255, 0, 0, 10]); // premultiplied red 10, alpha 10
    assert_eq!(diff(&a, &b, 2), (1, 10));
    let mut c = blank();
    c.0[..4].copy_from_slice(&[200, 0, 0, 10]); // premultiplied 8 vs 10: within ±2
    assert_eq!(diff(&b, &c, 2), (0, 2));
    c.0[4..8].copy_from_slice(&[0, 0, 0, 255]);
    let mut d = blank();
    d.0[..4].copy_from_slice(&[200, 0, 0, 10]);
    d.0[4..8].copy_from_slice(&[3, 0, 0, 255]);
    assert_eq!(diff(&c, &d, 2), (1, 3));
}

#[test]
fn ramp_check_accepts_nominal_and_names_a_bad_patch() {
    let mut img = blank();
    for i in 0..16usize {
        let (x, y) = (64 + i * 80 + 32, 96);
        let a = (17 * i) as u8;
        img.0[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&[255, 255, 255, a]);
    }
    assert!(check_ramp(&img).is_empty());
    let (x, y) = (64 + 5 * 80 + 32, 96);
    img.0[(y * W + x) * 4 + 3] = 87; // nominal 85
    let f = check_ramp(&img);
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(f[0].contains("patch 5"));
}

#[test]
fn a_negative_control_passes_only_on_its_own_detector() {
    use crate::{NEGATIVE, negative_verdict};
    let (fault, detector) = NEGATIVE[2];
    let hit = vec![r#"play 10: {"seq":3,"statusCode":500}"#.to_owned()];
    assert!(negative_verdict(fault, detector, &hit).is_empty());
    // Failing for another reason, or not failing at all, is not proof.
    let other = vec!["console error: something else".to_owned()];
    assert_eq!(negative_verdict(fault, detector, &other).len(), 1);
    assert_eq!(negative_verdict(fault, detector, &[]).len(), 1);
}

/// ADR 0064's measurement: how far apart the per-OS goldens are (±2 LSB,
/// premultiplied). `cargo test -p noplayout-conformance -- --ignored --nocapture cross_os`.
#[test]
#[ignore = "prints a measurement for ADR 0064"]
fn cross_os_goldens() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("goldens");
    let oses = [
        "linux-x86_64",
        "macos-aarch64",
        "macos-x86_64",
        "windows-x86_64",
    ];
    let names = [
        "gradient-shape",
        "bball-lower-third",
        "bball-matchup",
        "bball-scorebug",
        "bball-sponsor-bug",
        "bball-stat-card",
        "bball-ticker",
    ];
    let img = |os: &str, n: &str| {
        crate::pixels::read_png(&root.join(os).join(format!("{n}.png"))).unwrap()
    };
    for n in names {
        for (i, a) in oses.iter().enumerate() {
            for b in &oses[i + 1..] {
                let (bad, worst) = diff(&img(a, n), &img(b, n), 2);
                println!("{n} {a} vs {b}: {bad} px beyond ±2, max diff {worst}");
            }
        }
    }
}

// D-024 (ADR 0066): a recovery makes a run inconclusive; the case re-runs once, and a
// recovery in the re-run too fails it.
mod inconclusive_runs {
    use crate::inconclusive::{Run, guarded, labels};
    use serde_json::json;

    fn runs(script: Vec<(Vec<&str>, &'static str)>) -> impl FnMut(bool) -> Run<&'static str> {
        let mut it = script.into_iter();
        let mut n = 0;
        move |again| {
            assert_eq!(again, n > 0, "only the re-run asks for a fresh engine");
            n += 1;
            let (r, result) = it.next().expect("at most two runs");
            Run {
                recoveries: r.into_iter().map(str::to_owned).collect(),
                result,
            }
        }
    }

    #[test]
    fn a_clean_run_counts_and_does_not_rerun() {
        let g = guarded(runs(vec![(vec![], "first")]));
        assert_eq!(g.result, "first");
        assert!(g.failure().is_none());
        assert_eq!(g.note(), "");
        assert!(g.report("c").is_none());
    }

    #[test]
    fn a_recovery_reruns_once_and_the_rerun_counts() {
        let g = guarded(runs(vec![(vec!["K2g/warm"], "first"), (vec![], "second")]));
        assert_eq!(g.result, "second");
        assert!(g.failure().is_none());
        assert!(g.note().contains("K2g/warm"));
        assert_eq!(
            g.report("conformance/minimal"),
            Some(json!({"name": "conformance/minimal",
                        "firstRunRecoveries": ["K2g/warm"], "rerunRecoveries": []}))
        );
    }

    #[test]
    fn two_recoveries_in_a_row_fail() {
        let g = guarded(runs(vec![
            (vec!["K2g/warm", "K2g/cold"], "first"),
            (vec!["K3a/cold"], "second"),
        ]));
        let f = g.failure().expect("two in a row fail");
        assert!(
            f.contains("K2g/warm, K2g/cold") && f.contains("K3a/cold"),
            "{f}"
        );
        assert_eq!(
            g.report("c").unwrap()["rerunRecoveries"],
            json!(["K3a/cold"])
        );
    }

    #[test]
    fn labels_name_kind_and_path() {
        let v =
            json!({"records": [{"kind": "K2g", "path": "warm"}, {"kind": "K3a", "path": "cold"}]});
        assert_eq!(labels(&v), vec!["K2g/warm", "K3a/cold"]);
        assert!(labels(&json!({})).is_empty());
    }
}

#[test]
fn poison_action_accepts_both_valid_sequences_only() {
    use crate::recovery::poison_sequence;
    let k3b =
        |failed: u64| json!({"kind": "K3b", "path": "cold", "failedInc": failed, "newInc": 4});
    assert_eq!(poison_sequence(&json!({"records": [k3b(1)]})), Ok(0));
    for first in ["K2g", "K3a"] {
        let warm = json!({"kind": first, "path": "warm", "failedInc": 1, "newInc": 2});
        assert_eq!(
            poison_sequence(&json!({"records": [warm, k3b(2)]})),
            Ok(1),
            "{first}"
        );
        // The K3b must fail the promoted copy, not the one the warm promotion replaced.
        assert!(poison_sequence(&json!({"records": [warm, k3b(1)]})).is_err());
    }
    let k2 = json!({"kind": "K2", "path": "warm", "failedInc": 1, "newInc": 2});
    assert!(poison_sequence(&json!({"records": [k2, k3b(2)]})).is_err());
    let cold = json!({"kind": "K3a", "path": "cold", "failedInc": 1, "newInc": 2});
    assert!(poison_sequence(&json!({"records": [cold, k3b(2)]})).is_err());
    assert!(poison_sequence(&json!({"records": [k3b(1), k3b(4)]})).is_err());
    assert!(poison_sequence(&json!({"records": []})).is_err());
}

#[test]
fn s7a_rows_take_their_own_run_window_and_others_keep_theirs() {
    // ADR 0180: S7a rows print in one burst, so their sequential window is replaced by the
    // case's own; a name that is not in the report changes nothing.
    let mut report = vec![
        json!({"name": "recovery/poison-action", "failures": [], "windowUtcMs": [100, 200]}),
        json!({"name": "recovery/kill-mid-intro-k1", "failures": ["x"], "windowUtcMs": [200, 900]}),
        json!({"name": "recovery/k3a-mid-intro", "failures": [], "windowUtcMs": [900, 901]}),
    ];
    crate::with_own_windows(
        &mut report,
        &[
            ("recovery/kill-mid-intro-k1", json!([210, 500])),
            ("recovery/k3a-mid-intro", json!([500, 890])),
            ("recovery/not-run", json!([1, 2])),
        ],
    );
    assert_eq!(report[0]["windowUtcMs"], json!([100, 200]));
    assert_eq!(report[1]["windowUtcMs"], json!([210, 500]));
    assert_eq!(report[1]["failures"], json!(["x"]));
    assert_eq!(report[2]["windowUtcMs"], json!([500, 890]));
    assert_eq!(report.len(), 3);
}
