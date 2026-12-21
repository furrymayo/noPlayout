# M6-Mac soak harness

Between shows only. Close noPlayout first; leave noComms running. Install the NDI
runtime separately; the kit does not include it. Double-click
`RUN-M6-SOAK.command` for the two-hour API-clock run, or from Terminal:

```sh
bash RUN-M6-SOAK.command --clock-drive api --seed 198
bash RUN-M6-SOAK.command --clock-drive show-variable --seed 198
```

Both drives use the same schedule. `schedule.json` is written before engine
startup, with the seed printed and stored. Runs draw 10–180 seconds, stoppages
5–60 seconds; each 20-minute period stops/sets the clock to 20:00, then starts.
The seeded duration choices always leave a valid next interval or end exactly at
the boundary: actual intervals are never clipped below their minimum. A final
tail under 10 s is folded into the preceding period; minimum harness duration is
10 s. Planned lengths and actual endpoints are recorded. The ticker advances every 30 s.
The frame-oracle graphic plays above both on layer 10. There are two 1080p59.94
channels (the existing S1 kit settings); Basketball and the receiver fixture
use channel 1. Channel 2 remains empty, with its active/standby/output running.
The desktop app is included unless explicitly omitted for a wiring run.

## Evidence and verdict

Every attempt requires a new results directory (default `results/host-…-m6-soak`):

- `schedule.json`: full deterministic schedule, independent of clock-drive.
- `samples.jsonl`: one-second Health, process RSS in KiB with PID, launch time,
  role and parent identity, swap-used bytes and memory-pressure level. Process
  descendants include CEF helpers and the app's children; command arguments are
  never collected. Missing reads are null plus an error, never fabricated zero.
- `process-events.jsonl`: additions/removals/restarts, including PID reuse with a
  different launch time. Any process-set change prevents PASS.
- `drive-events.jsonl`: scheduled and actual dispatch times, HTTP status/response.
- `oracle.json`, `frames.csv`, `oracle-coverage.json`: existing receiver's strict
  Mode A judgement and per-frame arrival evidence. The judged frame window is the
  scripted interval, closed at the schedule's end. The receiver is asked for a
  fixed 5 s tail beyond it, so its capture outlasts the schedule's end (about
  5 s; `scheduleEndMinusLastArrivalUs` is then negative); the oracle judges the
  tail frames under the same zero bar. First-air D-038/D-040/D-044
  exceptions are explicitly disabled for this harness; no oracle code changes.
- `receiver-ready.jsonl`: the last 400 lines of the receiver's `--stream` log,
  read just before the schedule's epoch, with line counts, showing the declared
  warm-up was consumed before the epoch.
- `run.json`, `verdict.json` and redacted logs: scope, mode, seed, failures,
  missing evidence and the per-process baseline/final/peak RSS.

The bar is PLAN §5.5 Mode A / §7 M6-Mac, not a new product threshold. RSS growth
must be **under** 5%; swap must not grow; no pressure sample may be >=2. The RSS
baseline is the median of seconds [600,660); final RSS is the last minute's
median, peak also reported. Swap end is compared to the first sample at minute
10. This arithmetic is **proposed in ADR 0198; Caleb confirms at PR**.

Missing evidence, >2-second sample/arrival coverage gaps, an uncovered beginning
or end of the scripted interval (receiver not aligned with the measured schedule,
or a missing tail), process changes, interruption, incomplete receiver results or
short runs yield `needs review`, never PASS. Known failures remain listed even
when the overall result needs review. SIGINT/SIGTERM stop only this run's owned children, save partial
samples/schedule/verdict and remove the isolated profile using the existing kit
lock check. Do not share raw temporary engine profiles: they contain credentials.

No existing kit disk preflight was available: start requires 10 GiB free;
the driver checks a 2 GiB stop floor every 30 seconds. On the Studio, also run
under the organization's disk-guard with SIGINT. These are harness disk-safety
limits, not changes to PLAN's memory or frame thresholds.

## Studio wiring only — not physical qualification

```sh
bash RUN-M6-SOAK.command --minutes 4 --clock-drive api --seed 198 --engine-only --sampling-only
bash RUN-M6-SOAK.command --minutes 4 --clock-drive show-variable --seed 198 --engine-only --sampling-only
```

`--sampling-only` explicitly omits the receiver when the NDI runtime is absent.
`--engine-only` omits the desktop app for a headless wiring run. These switches
must not produce a qualification PASS. A short Studio run proves API/fixture
and telemetry wiring only; the Studio is never a timing gate (PLAN §5.7).

## Still required after M5, on Caleb's M2 reference machine

| Row | State |
|---|---|
| Two-hour 1080p59.94 strict Mode A soak, API clock, desktop app and NDI receiver | Pending, post-M5 M2 |
| Same two-hour row, Show-variable clock (or the single drive Caleb chooses) | Pending, post-M5 M2 |
| Confirm proposed RSS/swap/pressure arithmetic in ADR 0198 | Caleb at PR |

Nothing here qualifies first air, replaces the K1–K7 recovery matrix or waives
any missing physical row. Rollback: interrupt the isolated run; retain evidence;
discard this unmerged harness branch/kit. Operator profiles are never opened.
