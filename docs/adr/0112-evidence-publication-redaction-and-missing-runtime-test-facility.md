# 0112. Evidence publication: fail-closed scan and redaction before anything is committed (compressed payloads included); the per-process missing-runtime test facility for native M2 evidence

- **Status:** proposed (accepted when Caleb approves the PR). The two auth-gated parts were approved
  by Caleb on 2026-12-05 (relayed on card t_03812d23: "approved R6", "approved R7", "leave
  history") and are applied on this branch: token redaction in `Debug` output (§3), the app's
  pre-set `NOPLAYOUT_UI_TOKEN` (§4); history is left as is (§2).
- **Date:** 2026-12-05
- **Deciders:** franky (card t_03812d23, M2 post-merge fix-up part B), on the independent review's R6
  and R7
- **Related:** D-003 (public repo during development), D-004 (no NDI material), AGENTS.md "No secrets,
  IP addresses, hostnames, venue names or local paths in tracked files"; ADR 0083 (runtime detection
  and the install location), ADR 0093 (`?token=` on the monitor WebSocket, Check again relayed by the
  app), ADR 0097 (the kit), ADR 0109 (part A: the engine's first-air timing profile), ADR 0111
  (geometry knob); PLAN §2.10.1 "Runtime missing", §7 M2 done-when; UI.md rev 4.1 §1.5 (NDI runtime
  box, Check again); `scripts/evidence-scan.py`, `scripts/tests/test_evidence_scan.py`,
  `scripts/kit/RUN-M2-NATIVE.command`, `docs/spikes/results/README.md`

## Context

The review's gitleaks pass found six historical per-process child launch tokens in two committed
trace logs (`docs/spikes/results/trace-m2mini-20261203T172836Z-row{1,2}.log`, from the engine's
`hello` line that `Debug`-prints the whole `Hello`). The scanner built for this ADR found fifteen
more in the five committed `*-engine.log.gz` payloads, which a text scan does not open, and real
machine names in 30 more files: NDI advertises every source as `<host> (<name>)`, so receiver
reports, attribution files and the S1b doc carried them, and the kit names its results folder after
the host, so every path in a log did too. The repo is public (D-003). The values are per-process IPC
tokens of processes long gone and the names are not credentials, but AGENTS.md forbids all of them
in tracked files and the kit will keep producing engine logs by design (S7a/S7b/S1b keep them for
attribution).

Separately, R7: STATUS says the Tauri window was never opened on M2's revision, and the M2 done-when
needs the missing-runtime path (red light, searched list, install link, Check again, nothing
crashes, Program monitor still working) and receiver counts changing, seen natively. Testing the
missing runtime by uninstalling or moving `/usr/local/lib/libndi.dylib` on the reference mini is
destructive and shared with every other kit row; the review asked for a non-destructive per-process
facility.

## Decision

### 1. Scan before publish, fail-closed

`scripts/evidence-scan.py` (Python 3 standard library) is the gate. Without arguments it scans every
git-tracked file under `docs/` and `scripts/`; with paths it scans those (recursively; `--tracked`
adds the default set). `.gz` files are scanned decompressed; an unreadable or corrupt archive is an
**error (exit 2), never a skip**. It prints `path:line: <kind>` and **never a matched value**. Exit 1
on any finding, 0 clean. Kinds:

| kind | shape | marker |
|---|---|---|
| `token` | `NOPLAYOUT_IPC_TOKEN=<v>`, `token: "<v>"` (Rust `Debug`), `token=<v>`, `"token":"<v>"`, `page_token…`; a value is 16+ `[A-Za-z0-9_-]` (a real token is 32 hex); markers and short test literals are not values | `<redacted-token>` |
| `host` | macOS default names `<Name>s-Mac-mini`, `-Mac-Mini`, `-MacBook-Pro`, `-MacBook-Air`, `-iMac`, `-Mac-Studio`, `-Mac-Pro` (with the `-2` collision suffix when present), `<host>.local` | `<host>` |
| `user` | `/Users/<name>/` other than `/Users/Shared/` | `/Users/<user>/` |
| `addr` | RFC 1918 and link-local IPv4, MAC addresses | `<addr>` |
| `denylist` | literals from the **untracked** file named by `NOPLAYOUT_SCAN_EXTRA` (one per line; venue names, people, anything local; never committed) | `<redacted>` |

`--redact` rewrites in place with those markers, keeps every other byte, rewrites `.gz`
deterministically (no name, mtime 0: a redacted archive is reproducible), then re-scans and exits
non-zero if anything remains. Scope rules: the scanner itself and `scripts/tests/` (seeded fakes)
are skipped; source trees (`crates/`, `web/`, `tests/`) are not in the default set because their
tests hold obvious literals; evidence directories are. Tests (`scripts/tests/test_evidence_scan.py`,
unittest) seed fake tokens, names and addresses in text, JSON, markdown and inside `.gz`, keep clean
controls, allow `/Users/Shared`, check the output never contains a seeded value, that a corrupt gz is
non-zero, and that a redact round trip leaves zero findings and the non-sensitive bytes identical.

The **CI linux lane** runs the tests and the scan (`.github/workflows/ci.yml`, "Evidence scan");
`BENCH.md` and `docs/spikes/results/README.md` tell whoever copies a kit result to run `--redact`
on it first. Results file names use labels (`m2mini`, `m4mini`), never machine names; the kit's own
JSON writes labels (`HOST_LABEL`) and `RUN-M2-NATIVE.command` names its folder `<host>-<UTC>-native`
literally.

### 2. The tracked evidence was redacted, history was not rewritten

Commit `fix(R6)` on this branch applies `--redact` to the tracked tree: 21 `token` and 66 `host`
findings in 35 files (counts only; the values are not in this ADR, the commit message or the card).
The pre-redaction bytes remain in git history (`197da93` and later). Rewriting history, rotating
anything or changing the repository's visibility is **not authorized here**. **Disposition (Caleb,
2026-12-05): leave history.** The values are per-process IPC tokens of processes long finished (not
account credentials); the tree is redacted and there is no rewrite or force-push.

### 3. Token logging: gated, approved, applied

The source of the token lines is `children.rs`'s `tracing::info!(kind, pid, ?hello, "hello")` and
the `?other` fallbacks (children.rs, monitor.rs). The minimal fix is a manual `Debug` for
`OutputHello`, `RendererHello`, `MonitorUp` and `RendererConfig` printing `token: "<redacted>"`
(wire format, comparison and generation untouched), with a test (`debug_output_never_shows_a_token`: a seeded fake
token never appears in the `Debug` of the four types or their `Up`/`Hello`/`Down` wrappers, the
other fields still do, and the wire encoding round-trips unchanged). Prepared with a
What/Why/diff/blast-radius/rollback note on the card under the review's R6 gate, **approved by
Caleb 2026-12-05 and applied as written**. The scanner stays the fail-closed gate for anything else
a kit result may carry.

### 4. Native M2 evidence: a per-process missing-runtime facility

`NOPLAYOUT_NDI_LIBRARY=<path>` in a process's environment makes its NDI detection use that path as
grafton's explicit `library_path` (`noplayout_ndi::Grafton::from_env()`): an explicit path never
falls back to the default search or the install locations (ADR 0083's rule, already relied on by
the retry test), so pointing it at a path that does not exist makes **this process alone** see
"runtime missing" with the same `searched` list / detail / install link / Check-again path as a real
absence. The host's runtime is never uninstalled, moved or renamed. "Check again" re-runs detection
with the same override: still missing, no crash. The output process reads it at start (the engine
and the app pass their environment to their children, so setting it on the app's launch is enough);
the oracle and `send-ref` do not read it (they need the real runtime to judge).

`cargo xtask kit` now ships the release `noplayout-app` (with the web UI embedded) beside the kit's
engine, so a native run uses the fix-up revision. `RUN-M2-NATIVE.command` records kit VERSION,
`launchctl managername`, macOS version and runtime presence; launches the app normally; loads the
test pattern on Program (through the engine's control route: the app honours a pre-set `NOPLAYOUT_UI_TOKEN` in its own
environment for the engine it starts, otherwise it generates a fresh one as before; a change to how
an auth token is chosen, **approved by Caleb 2026-12-05**; a normal Finder/Dock launch has no such
variable and is unchanged); captures health (receiver count 0) and
a screenshot; runs `noplayout-oracle receive` against the Program sender for ~10 s (count ≥ 1,
screenshot), stops it (count 0, screenshot); quits; relaunches with `NOPLAYOUT_NDI_LIBRARY` at a
missing path (health: runtime missing with searched list and install link, screenshot), calls
Check again (still missing, app and Program monitor alive, process alive, screenshot); quits. Every
wait is a bounded loop; `screencapture -x` failing (Screen Recording permission) is a clear failed
step, never a hang. Results go to `results/<host>-<UTC>-native/` with `native.json` (each step
pass/fail/skipped + health excerpt) and PNGs; the scanner runs over the folder at the end. Without
a runtime on the machine the receiver-count steps are `skipped: no runtime`, never a pass. Nothing
in the UI's wording or layout changes (UI.md rev 4.1); what the evidence needs and the UI lacks is
reported, not papered over.

## Consequences

- Publishing a kit result is one extra command, and CI refuses a result that skipped it. The
  markers tell a reader what was there without saying what it was.
- The scanner is shape-based: it catches the shapes we know we produce (tokens, Apple default host
  names, user paths, private addresses) plus whatever the local denylist names. It does not claim
  to find every possible encoding; a new shape gets a regex and a seeded test here.
- The redaction changed 35 tracked files; every number in them is unchanged (only names and tokens
  were replaced), so no result, verdict or attribution moved.
- Caleb decided (2026-12-05): (a) apply the token-logging patch (applied; it only changes what
  `Debug` prints), (b) leave the historical copies in git history.
- The missing-runtime facility is a test knob and documented as such on `Grafton::from_env`; an
  operator never needs it.
- Caleb also decided (c), 2026-12-05: the app may take a pre-set `NOPLAYOUT_UI_TOKEN` for the
  engine it starts (the mechanism the engine already uses for its own `ctl` and the kit scripts;
  without the variable the app behaves as before). Applied with a unit test; the native kit's
  control steps depend on it.
