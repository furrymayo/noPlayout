# Conformance, pixel and recovery tests (M1 tasks 9, 10 and 8)

`cargo xtask conformance [--release] [conformance | pixels | recovery] [--only NAME] [--bless]` builds the
engine, output process and CEF renderer and runs `noplayout-conformance` against them. On Linux,
run it under `xvfb-run -a`. The host runtime must be built (`cargo xtask web`). CI runs it on
every lane; it is required on linux and informational on windows, macos-x64 and macos-arm64
(PLAN §8.1, D-027: a separate informational step whose real result is annotated on the run; the
macOS gate is the M2-mini S7a run in the PR).

## Conformance

Every EBU example (`third_party/ograf/v1/examples`, all nine) and every Basketball graphic
(`fixtures/basketball-ograf-package`, all six) runs unmodified in one engine. So does
`fixtures/step-unbounded` (`stepCount: -1`). Each one goes through load → one `play` per step
→ update (schema defaults) → every custom action (schema defaults) → stop → dispose. The test
asserts:

- every result arrives with `statusCode` 200;
- there are zero console errors;
- `currentStep` semantics (O6/O7): the `n`-th play reports step `n − 1`, an absent `currentStep`
  means "at end", and the engine's mirror (`inspect`) agrees after every play;
- `stepCount: -1` graphics play until they report the end (at most 32 plays);
- after dispose the instance leaves the mirror.

## Negative controls

`fixtures/negative-control` (test-only) misbehaves on purpose, chosen by its load data's
`fault`, so CI proves on every lane that the harness fails a graphic that:

| `fault` | Misbehaviour | The control passes when the failure reads |
|---|---|---|
| `console-error` | `console.error` during load | `console error: negative-control: deliberate console.error` |
| `uncaught` | an uncaught exception from a timer during load | `negative-control: deliberate uncaught exception` |
| `status` | every play answers `statusCode` 500 | `"statusCode":500` |
| `wrong-step` | play #1 reports `currentStep` 1 | `play #1: currentStep 1, expected 0` |

A control the harness passes, or fails without the intended detector, fails the run. Run them
alone
with `cargo xtask conformance --release negative`.

## Renderer recoveries during a case (D-024, ADR 0066)

If the supervisor recovers the renderer while a conformance case, negative control or pixel
capture runs (its `supervisor.records` grew), that run is **inconclusive**. The case re-runs
once on a fresh engine and the re-run's result counts; the line names the first run's
recoveries, e.g. `[first run inconclusive: recovery K2g/warm, K2g/cold; re-ran on a fresh
engine]`. A recovery in the re-run too fails the case ("two runs in a row"). The run ends with
`re-runs after a renderer recovery (D-024): N`, and `report.json` lists each under `reruns`.
Two more negative controls prove the rule on every lane by killing the renderer during
`minimal`: `recovery-once` (first run only; must re-run and pass) and `recovery-twice` (both
runs; must fail). Those deliberate re-runs are not counted in `N`. The `recovery` mode is not
guarded: recoveries are what it tests. Every recovery seen in CI is a finding in STATUS.md until
explained.

## Pixels

Each case gets its own engine with the output process dumping settled slots
(`NOPLAYOUT_DUMP_AFTER`). The last slot's FILL (straight BGRA) and KEY are joined into a
straight-alpha RGBA PNG and compared with a golden at ±2 LSB: alpha, and colour premultiplied
(c·α/255) as a keyer composites it.

| Case | Golden | Extra check |
|---|---|---|
| `fixtures/alpha-ramp` | `goldens/shape/` (every OS, no pixel may differ) | the 16 patches' alpha within ±1 of 17·i, white (done-when (b)) |
| `fixtures/gradient-shape` | `goldens/<os>-<arch>/`, no pixel may differ (geometry antialiasing differs between rasterisers: 2,889 edge pixels Metal vs the software path; ADR 0064) | none |
| the six Basketball graphics (ticker paused) | `goldens/<os>-<arch>/` (text; at most 32 pixels may differ, measured noise 0–2) | none |
| `bball-scorebug-changed-score` | the scorebug's golden | negative control: the scorebug updated to 77–88 must **fail** the scorebug's golden |
| `scorebug-sequence` | none | 40 slots across the entry animation: frames change, corners alpha 0, mostly transparent, opaque areas, antialiased edges (done-when (b)) |

Goldens exist for all four CI lanes (`linux-x86_64`, `macos-aarch64`, `macos-x86_64`,
`windows-x86_64`).

Failed or missing goldens write a candidate to `target/conformance/candidates/`, which CI
uploads as the `conformance-<lane>` artifact. To add or refresh one OS's goldens, take the
candidates from that lane's artifact (or run `--bless` on that OS). Review them by eye, then
commit them.

## Recovery (task 8, functional)

The Basketball scorebug, loaded and playing, through K1 and K3a with a ready standby (warm
promotion), two K1s within 10 s (loop guard: warm then cold), and K1 with
`NOPLAYOUT_STANDBY=0` (cold). The graphic must stay loaded through each; timing is S7a's
(`docs/spikes/S7a-recovery.md`).
