# M6-Mac format and load rows

This launcher extends `RUN-M6-SOAK.command`'s lifecycle/sampler and the
`RUN-FORMATS.command` / D-050 receiver machinery. It does not replace either.
It launches one row, with its own result directory and fresh isolated kit profile.
Never attach it to an operator's existing noPlayout instance. Run between shows,
close noPlayout first, leave noComms running. No format or standby is silently removed.

## Post-M5 reference M2 rows (Caleb)

After M5 has merged, rebuild the kit from the intended first-air commit. In an Aqua
session on the reference M2 mini, run each of these **five 30-minute rows**:

| Row argument | Geometry / output rate | Channels | Standbys | Previews |
|---|---|---:|---|---|
| `1080p50` | 1920×1080, 50/1 | 1 | on | on, viewer connected |
| `2160p29.97` | 3840×2160, 30000/1001 | 1 | on | on, viewer connected |
| `2160p25` | 3840×2160, 25/1 | 1 | on | on, viewer connected |
| `2ch` | 1920×1080, 60000/1001 | 2 | on, every channel | on, viewer per channel |
| `4ch` | 1920×1080, 60000/1001 | 4 | on, every channel | on, viewer per channel |

Example, from the kit directory:

```sh
./RUN-M6-FORMATS-LOAD.command 1080p50 --reference-m2
```

Without a row argument, select a row from the menu. `--plan` with a row prints the
plan and launches nothing. `--seed` replays the soak's deterministic clock schedule.
Default clock drive is `show-variable`; `--clock-drive api` drives each scorebug's
own clock. The ticker advances on every channel. Each channel runs the Basketball
scorebug, sponsor and ticker, the frame oracle on a top layer, and a cued Basketball
lower third in preview. The channel count/format and explicit preview opt-in are
applied through the settings API with its revision header and read back, not through
the mini's real profile. The initial isolated bootstrap still uses the existing
kit two-channel discovery; requested one/four-channel settings are applied before
fixture setup and sampling.

`--reference-m2` is an **operator declaration**, not automatic hardware or M5-merge
verification. Do not use it on the Studio. Without it the report is at best partial.
The Studio is never a timing gate (PLAN §5.7). A full physical row includes the
app, all channel processes/CEF helpers, live preview clients and an NDI receiver
per channel. NDI must be installed separately; it is not bundled.

## Preview policy and format identity

D-056/D-058 make previews off by default. This launcher explicitly turns them on,
cues a preview item per channel, connects `/ws/monitor/<channel>/preview`, consumes
JPEGs and returns `next` credits throughout the row. It retains counts/state/timing,
not JPEG dumps. A closed/erroring viewer makes the evidence partial. A static cue
may legitimately send one JPEG then wait for an image change; this is not a new
fps or image-freshness gate. Cleanup shuts down the owned socket to unblock reads.

At this slice's base, PR #25 (pause without a viewer / 10 fps cap) is **unmerged**;
this kit does not claim to measure that fix. The row records the kit VERSION,
preview behaviour and per-channel viewer observations, and all Health fields.
If #25 is later incorporated, update the policy description to match the built
source before drawing reference conclusions; the raw VERSION and observed rates
remain the evidence. Do not assume a hidden default preview is sufficient load.

Like D-050, every row uses its **real** geometry at the engine and receiver. Each
row first makes its own 300-frame codec alpha reference at the same layout/rate/size
(`send-ref` + `receive`, same as RUN-FORMATS), then passes it to every receiver.
Reference timing failures are informational, not waived product failures; unusable
references cannot produce a pass. The existing oracle judges all PLAN §5.5 source
period, step, band, pixel and receiver checks; D-038 first-air exceptions are off.
Mode A is the default zero row. `--mode B` reports its actual PLAN row; fractional
B conversion is always partial for the zero-drop claim (D-015 Q3), never substituted
as an A pass. A received geometry/rate mismatch is a failure, never an HD surrogate.

## Evidence / verdict

`results/host-<UTC>-m6-formats-load/<row>/` contains:

- `plan.json`, deterministic `schedule.json`, `run.json` (kit identity/configuration/scope);
- `samples.jsonl`: once per second, Health including all cost fields, every owned
  process's PID/start identity/role/RSS, swap used bytes and memory pressure;
- `process-events.jsonl`, `drive-events.jsonl` (actual calls/statuses);
- `alpha-reference.json`, `oracle-<channel>.json`, `frames-<channel>.csv` when NDI runs;
- `verdict.json` and readable `REPORT.md`, including per-process RSS windows and peak,
  swap baseline/end/peak/growth, pressure warnings, preview clients and receiver rows;
- redacted product logs. Do not publish raw isolated profiles or credentials.

A verdict is **fail** if a measured bar fails, **partial** when evidence/scope is
incomplete (or fractional B), otherwise **pass**. Known failures are retained even
when the same row is interrupted or incomplete. A pass is not a first-air sign-off.
Each row must finish 30 minutes; shortening it never counts. Memory arithmetic is
shared with S's proposed ADR 0198, awaiting Caleb's confirmation at PR: minute-10
median RSS versus final-minute median, strictly under 5% growth per incarnation;
no swap growth after minute 10 and no pressure warning (level ≥2). No new product
threshold is introduced. Short runs cannot provide minute-10 memory verdicts.
The two-hour soak remains a separate required test with its unchanged strict bar.

D-021/R3/R14/R20 measurements apply especially to UHD and 3–4 channels. Report the
numbers; Caleb alone decides D-015 Q4/R14 dispositions. Historical D-055 hardware
limits are not rewritten by the harness. No deferral/removal/standby opt-out logic
exists here. Full per-second Health cost data remains available rather than a new
invented aggregate budget.

## Studio wiring only / stopping

A short no-NDI Studio rehearsal (never a reference pass):

```sh
./RUN-M6-FORMATS-LOAD.command 1080p50 --minutes 1 --engine-only --sampling-only
./RUN-M6-FORMATS-LOAD.command 2ch --minutes 1 --engine-only --sampling-only
```

These run real settings/API, Basketball/oracle fixture setup, preview clients and
sampling, but omit the desktop app and NDI reference/receivers. Their reports say
exactly what did not run. The Studio must wait for its quiet-window gate before
runs and use the org disk-guard wrapper with `--signal INT`. Keep the wrapper around
the foreground launcher, not a process that backgrounds it. Every `--out` directory
must be new; previous attempts are never overwritten.

Ctrl-C retains partial evidence and shuts down only owned clients/receivers/app/engine.
S's disk preflight and periodic disk floor remain in force. For rollback, interrupt
the isolated run, keep the evidence, and do not merge/use this feature kit. No real
operator settings are read or migrated.
