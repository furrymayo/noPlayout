# 0097. The M2 timing kit: `m2-timing.command`, `RUN-*.command` wrappers, the Aqua rule for evidence, S1b row order, and what `cargo xtask kit` ships for it

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 worker C (t_2d28b380)
- **Related:** PLAN.md §5.6 (S1b), §6.2 and "When each column binds", §7 M2 tasks 7–9, §8.1
  (NDI tests run locally, not in CI); D-019, D-020, D-021, D-027; ADR 0094, ADR 0096, ADR 0098;
  `scripts/m1-timing.command`

## Context

M1's kit is one script run from Terminal. M2 adds three spikes and a fault check that need
the NDI runtime, a `fault-inject` output process and the receiver tests, and D-027 made "a
double-click in Aqua" the way reference runs happen. The S1a results showed how easily a
non-Aqua run gets read as evidence, and how a row order and frame count have to be fixed to
compare runs.

## Decision

1. **One script, several entry points.** `scripts/m2-timing.command` holds S1b, the
   receiver-side fault check, S3 and S7b with the M1 kit's knob style (`SKIP_*`, `FRAMES`,
   `REFERENCE=1`, `results/<host>-<UTC>/results.json` + `log.txt`, `DONE` last). The
   `RUN-*.command` wrappers in `scripts/kit/` (ALL, S1B, S1B-QUICK, S7B, S3-AND-FAULTS) are
   each one double-click: they `cd` to the kit and `exec` the script with the `SKIP_*` preset
   and `REFERENCE=1` (except QUICK). Nothing else lives in a wrapper. Two later wrappers bend
   that rule on purpose and say so in their header: `RUN-S7A-LOADED.command` (2026-12-02) runs
   the kill-mid-intro S7a kinds under `yes` CPU hogs it starts and stops itself (`REFERENCE=0`,
   evidence only); `RUN-BENCH.command` (2026-12-02) is not a measurement at all but the menu
   that puts the channel's NDI sources on the network for the D-010 switcher check and the
   interop matrix (steps in the kit's `BENCH.md`), restarting the engine per layout/fill type.
   A third, `RUN-TRACE.command` (2026-12-03), is diagnosis only: one or two S1a-style A rows
   under the S1b variant with Chromium's startup trace of the renderer's browser process
   (`NOPLAYOUT_CEF_EXTRA_SWITCHES`, ADR 0102), so the Chromium tasks at the late begin-frames
   can be named off-box (`scripts/trace-tasks.py`); its reports are not kit results and no
   measurement row ever carries the trace switches.
2. **Aqua rule.** The script records `launchctl managername`. `REFERENCE=1` outside an Aqua
   session is refused as evidence: the machine block's `label` says so, the console warns, and
   S7b runs without `--reference` (provisional). Numbers from an SSH or gateway session are
   function checks only, never written as a pass.
3. **S1b rows.** A and B at 59.94 and 50 (10 minutes each; `FRAMES` overrides), then the
   eight formats of §2.10.1 in `S1B_MODE` (default A): 1080p and 2160p × 59.94, 50, 29.97, 25.
   Each row is one engine, one CEF renderer, the output on Fill+Alpha and a separate
   `noplayout-oracle receive` process judging `N` frames after the 120-frame warm-up; the
   output's last 1 Hz counters are printed beside the report for the §5.5 agreement check.
   Formats are rates until M4's settings store gives channels a geometry: the four 2160p rows
   run at 1080p geometry and carry `geometryNote: TODO(M4)` in the results, never a 2160p pass.
4. **Kit contents for M2.** `cargo xtask kit` also builds the `fault-inject` output into
   `target/fault-inject/` (its own target directory, so `bin/noplayout-output` never carries
   the feature) and ships it as `bin/fault-inject/noplayout-output`; builds the two receiver
   test executables with `cargo test --release --no-run --message-format=json` and ships them
   as `bin/tests/ndi_oracle` and `bin/tests/noplayout-output-tests`; copies
   `scripts/dev-ndi-oracle-run.sh`, `m2-timing.command` and the wrappers. The kit directory
   keeps its M1 name (`noplayout-m1-kit-<target>`): Caleb's scripts and the result files refer
   to it.
5. **Results schema.** `{"kit":"noplayout-m2-timing", stamp, machine{…, session, label},
   ndiRuntime, timer, s1b[{label, mode, rate, frames, variant, rtPolicy, cefPin, geometryNote,
   report}], s1bFormatsMode, faults{inProcessExit, endToEndExit, variant, rtPolicy, cefPin,
   endToEnd[{case, report}]}, s3{bench, channels[], secondStream}, s7b{…}, s7bVariant{variant,
   rtPolicy, cefPin}, pending{windows, linux}}`. The variant fields are ADR 0087 §3's
   (`S1B_VARIANTS`, the same tokens as `S1A_VARIANTS`; S7b and the fault check always run the
   default). Windows and Linux rows are `pending (D-019)`; their scripts are `TODO(M6)`.

## Consequences

- A reference run is reproducible from one double-click; a quick look (`RUN-S1B-QUICK`) is
  labelled provisional by construction.
- The kit grows by the fault-inject output and two test executables (about 40 MB).
- Until M4 the "eight formats" are eight rates at 1080p; the 2160p rows are information about
  the rate, not the format, and the results say so in every row.
