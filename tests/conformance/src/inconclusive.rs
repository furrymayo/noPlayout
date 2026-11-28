//! D-024 (ADR 0065): a renderer recovery during a conformance, negative-control or pixel case
//! makes that run **inconclusive**, not failed: the case re-runs once on a fresh engine and
//! the report names the recovery. A recovery in the re-run as well fails the case. Every
//! re-run is counted in the output and in `report.json`. The recovery tests (`recovery`
//! mode) inject failures on purpose and are not guarded.

use serde_json::{Value, json};

/// One run of a case: the recoveries the supervisor recorded during it, and what it returned.
pub struct Run<T> {
    pub recoveries: Vec<String>,
    pub result: T,
}

/// A case after the D-024 rule: the result that counts, and the inconclusive first run if
/// there was one.
pub struct Guarded<T> {
    pub result: T,
    /// The first run's recoveries, when it was inconclusive and the case re-ran.
    pub rerun_after: Option<Vec<String>>,
    /// The re-run's recoveries, when it recovered too (the case fails).
    pub twice: Option<Vec<String>>,
}

impl<T> Guarded<T> {
    /// The failure D-024 adds when both runs recovered, if they did.
    pub fn failure(&self) -> Option<String> {
        let (a, b) = (self.rerun_after.as_ref()?, self.twice.as_ref()?);
        Some(format!(
            "a renderer recovery in two runs in a row (first run: {}; re-run on a fresh engine: {})",
            a.join(", "),
            b.join(", ")
        ))
    }

    /// The line suffix that names an inconclusive first run.
    pub fn note(&self) -> String {
        self.rerun_after.as_ref().map_or_else(String::new, |r| {
            format!(
                " [first run inconclusive: recovery {}; re-ran on a fresh engine]",
                r.join(", ")
            )
        })
    }

    /// The `report.json` entry for this case's re-run, if it had one.
    pub fn report(&self, name: &str) -> Option<Value> {
        let first = self.rerun_after.as_ref()?;
        Some(json!({
            "name": name,
            "firstRunRecoveries": first,
            "rerunRecoveries": self.twice.clone().unwrap_or_default(),
        }))
    }
}

/// Run a case; if a recovery happened during it, run it once more with `fresh = true` (the
/// caller starts a fresh engine) and count that run instead.
pub fn guarded<T>(mut run: impl FnMut(bool) -> Run<T>) -> Guarded<T> {
    let first = run(false);
    if first.recoveries.is_empty() {
        return Guarded {
            result: first.result,
            rerun_after: None,
            twice: None,
        };
    }
    let again = run(true);
    Guarded {
        result: again.result,
        rerun_after: Some(first.recoveries),
        twice: (!again.recoveries.is_empty()).then_some(again.recoveries),
    }
}

/// `K2g/warm`-style labels for the supervisor's recovery records (`/api/v1/health`).
pub fn labels(supervisor: &Value) -> Vec<String> {
    supervisor["records"]
        .as_array()
        .map(|r| {
            r.iter()
                .map(|x| {
                    format!(
                        "{}/{}",
                        x["kind"].as_str().unwrap_or("?"),
                        x["path"].as_str().unwrap_or("?")
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}
