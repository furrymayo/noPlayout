# ADR 0198: M6-Mac deterministic soak kit and proposed memory arithmetic

- Status: **proposed (accepted when Caleb approves the PR)**
- Date: 2026-12-16
- Scope: PLAN §7 M6-Mac task (2), §5.5, §2.13.3a; D-021, D-031 (2), D-060.

## Decision

Extend the existing acceptance kit, not product APIs or the receiver oracle.
`RUN-M6-SOAK.command` execs a Python 3.9 stdlib driver; `cargo xtask kit` carries
it, its pure schedule/sampler/verdict module and its run instructions. Reuse
S1's client, show imports, isolated settings/profile, engine identity discovery,
process shutdown, evidence redaction and lock-guarded profile cleanup. No timing,
cadence, deadline, oracle threshold or product default changes.

The default is two hours at 1080p59.94, Mode A, with the existing two-channel S1
settings, desktop app, active and standby renderers and outputs. The Basketball
scorebug and ticker use channel 1; the frame-oracle is above them on layer 10.
Channel 2 is empty but its processes and output counters are measured too.
This does not replace the separate format/load rows or D-021 channel/load tests.

`random.Random(seed)` creates the full schedule **before engine startup**.
The printed/stored seed plus duration determine byte-identical JSON, independent
of clock drive. Runs draw integer lengths 10–180 s, stops 5–60 s, ticker actions
are every 30 s. A scripted period is 20 minutes: stop/set 20:00/start at each
period boundary. Draw only durations that leave either no tail or a valid next
interval: actual runs stay 10–180 s and actual stops 5–60 s, including at period
and run boundaries. Internal periods finish with a valid stoppage, so period
resets cannot silently concatenate two runs. A final tail under 10 s is folded
into the preceding period,
never made into a short run; fractional-minute durations may have a fractional
last interval. Minimum harness duration is 10 s. No random clock in the driver
decides operations during the run.

The two named drives share this schedule:

- `api`: unlink the S1 game/shot-clock fields, unhide the scorebug actions, and
  invoke `setClock`, `startClock`, `stopClock` through the existing Take-ID API.
- `show-variable`: retain S1's links, invoke `/variables/game-clock/set|start|stop`.

Use only the isolated, discovered engine. Verify its PID before each mutation;
never attach to an operator port/profile or kill processes found by a name scan.

## Recording and verdict

Every second retain redacted Health, RSS in KiB by process PID/launch-time/role,
swap used and pressure state. Enumerate `ps` using `comm`, **not argv**; include
all descendants (CEF and app helpers), and identify active/standby/output roots
from Health. A PID/launch-time/process-set change is an event and requires review.
No missing read becomes zero. Telemetry and API drive run independently so a
slow control action cannot silently stop the sampler. Schedule lateness >2 s is
also incomplete evidence, not an unreported schedule deviation.

Run the existing NDI receiver with strict Mode A, a declared 120-frame warm-up,
the scripted interval's judged slots plus a fixed 5 s tail (below) and its
arrival sidecar. Explicitly omit
`NOPLAYOUT_ORACLE_FIRST_AIR` from its environment: this task requires the zero
row, not the D-038/D-040/D-044 partial row. Preserve the receiver's entire verdict
(including source period, lag band, step, unreadable, ramp and plane checks), not
just the five named frame counters. Require frame coverage of the whole scripted
interval, not merely of the sampled window. The receiver is launched before the
measured schedule, and the schedule's epoch (with the sampler and clock drive)
starts only after the receiver's discovery, lead-in and the declared 120-frame
warm-up are consumed on the receiver's `--stream` event log, an existing oracle
flag. The ready gate counts the warm-up the receiver's way: lead-in FILLs before
the first readable one are skipped, and every FILL from it on counts, readable or
not. The receiver judges a fixed frame count and exits once it has it, while the
epoch necessarily starts a little after the warm-up's last frame (the ready poll
and the evidence save). Asking for exactly the scripted interval's slots would
therefore end its capture tens of milliseconds *before* the schedule's end on
every healthy run, spending the margin below on harness latency and racing the
receiver's exit against the drive loop's end tick. The receiver is instead asked
for the interval's slots plus a fixed 5 s tail (`RECEIVER_TAIL_SECONDS`), so its
capture outlasts the schedule's end. The tail frames are judged by the oracle
under the same zero bar: it judges slightly more than two hours, which is
stricter, not a threshold change. The judged window still closes at the
schedule's end: the tail cannot extend the interval or replace a missing
beginning, and the receiver gets a bounded 120 s grace after the end to finish
its tail and write its report. The sampler runs until the receiver has exited.
Coverage requires the first judged arrival at or before the epoch plus ten frame
periods (about 167 ms at 60000/1001: a harness margin absorbing the ready poll,
the pre-epoch evidence save and one frame period, not a PLAN threshold) and the
last judged arrival at or after the schedule's end minus the same margin, with at
least the scripted interval's judged-slot count. `oracle-coverage.json` records
both edge distances; a healthy run shows the last arrival about 5 s after the
schedule's end. An uncovered beginning or end of the scripted interval (a delayed
receiver start or an early capture end) yields `needs review`; extra late frames
cannot replace a missing prefix. Arrival gaps, incomplete data or absent oracle
evidence require review. PLAN §5.5's receiver thresholds, the declared warm-up
and the two-hour duration are unchanged by this rule.
Health `frames.dropped` is `slots_skipped`; require zero **increase** in this and
`pair_partial` over the measured window, excluding fixture/startup before that
window. Record counter resets as incomplete evidence, never subtract them into
a clean result. No allowance is added to the strict oracle.

### Proposed arithmetic — Caleb confirms at PR

PLAN fixes the thresholds, but does not specify these reductions:

- Per process incarnation, baseline = median RSS at seconds `[600,660)`;
  final = median RSS in the last 60 seconds of sampling;
  growth = `(final - baseline) / baseline`. Require **<5%**, not <=5%; also
  report peak RSS. Require at least 59 usable samples per minute window plus
  the whole-series gap/identity checks. A short run has no qualifying baseline.
- Swap growth = final used bytes > the first sample at minute 10 (within 2 s).
- Pressure warning = any sample >=2, including the initial ten minutes.

These choices are proposed, not represented as existing Caleb-approved math.
A restart, >2 s sample gap, missing value, missing process, missing window,
oracle gap, partial/interrupted run or explicitly reduced wiring scope yields
`needs review`, never PASS. Known failures are still listed alongside the
review reasons. Complete evidence with a violated gate yields FAIL.

## Disk, interruption and evidence

No existing kit disk preflight was found. Require 10 GiB before starting and
check a 2 GiB stop floor every 30 s. These are harness safety floors only;
the Studio additionally uses the external disk-guard with SIGINT. Handle INT,
TERM and HUP as a clean stop, retain partial schedule/samples/events/verdict,
stop only owned children and use existing profile-lock cleanup. Raw temporary
profiles and credentials are never publication artifacts. Redact before writing
samples and copied logs to the results directory.

## Validation and limits

Unit tests cover deterministic schedule/bounds, ps/sysctl parsing, missing reads,
RSS math (including exactly 5%), swap, pressure 2, process changes, sample gaps,
strict oracle gaps/defects, counter resets, both drive endpoint mappings and
receiver alignment (delayed start, missing tail, aligned clean control,
late-frame excess, non-monotone arrivals, the ten-frame margin at both edges,
the pre-epoch ready gate and its evidence tail) and a receiver-contract
rehearsal: a stand-in receiver obeying the oracle's contract against the
driver's real ready gate, drive-loop step and coverage rule, on a virtual clock
across harness latencies and once in real time with a 0 ms teardown.
Studio real-engine rehearsals prove wiring only (PLAN §5.7); `--sampling-only`
and `--engine-only` are explicitly non-qualifying. The two-hour M2 run(s), desktop
app, NDI receiver, memory gates and first-air physical qualification remain
post-M5, Caleb-owned acceptance rows. No M2 access is authorized by this change.

Rollback: interrupt the isolated run and retain evidence; discard the unmerged
branch/kit. No operator profile, product state or API schema is migrated.
