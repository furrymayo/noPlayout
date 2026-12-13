# S1 mini rows (spec §7 row 10): M2 mini, 2026-12-11 UTC

M2 mini (Mac14,3, 8 GB), Aqua session, noComms running (D-053). Kit folder `/Users/Shared/noplayout-kit-s1`
(`<kit>` below); the mini's host name is redacted to `<host>` in every file. Results were pulled read-only, without
the engine `data/` folders, and scanned: no user paths, host names or tokens remain (loopback URLs only).

## Run 1: kit `m4-57-g9ed4f3c` (PR #21 @ 9ed4f3c)

| Launcher | Files | Result |
|---|---|---|
| `RUN-S1-ROWS.command` | `s1rows-m2mini-20261211T173622Z-*` | **not run** (ended in 7 s): rows 1/3/4/5 `FAIL "not run"`, `the kit's NDI receiver (bin/noplayout-oracle) is missing`. The binary was present; the driver resolved it from its own environment, which the launcher never set. Cold review B2, fixed in b575b21. |
| `RUN-S1-D038-CLOCK.command` | `s1clock-m2mini-20261211T173725Z-*` | **D-038 row PASS; clock load PASS** (details below). The launcher then hung before writing `results.json` and printing PASS/DONE (see "Known kit fault" below). |

### D-038 S1-clock row vs the pre-S1 baseline

The S1 row is the kit's 1080p59.94 mode-A row with the `tc-pacer+pin` profile (explicit, rt tc-pacer, pin 1, pump
guard 10.5 ms, begin-frame lead one period + 4.17 ms), with the Basketball S1 scorebug on air on layer 1 under the
oracle on layer 10, Game clock running under a minute (10 Hz display pushes) and re-set to 0:59.9 every 45 s.

The baseline is the latest D-038 row of the same profile on this mini before S1: run `20261207T110213Z`
(kit `m1-234-g7152468`, committed as `m2-timing-m2mini-20261207T110213Z.json`), which has no scorebug and no
variable pushes. No D-038 row was run on an M4 kit, so this is the closest same-profile baseline. Its `nohintceil`
row is today's default (the pump-hint round-up stays off).

| | S1 clock row (12-11) | baseline, default (12-07, nohintceil) | baseline, hintceil (12-07) |
|---|---|---|---|
| judged frames | 35,964 | 35,964 | 35,964 |
| verdict (D-038 bar `d038FirstAir`, cap 3) | **pass** | pass | pass |
| repeats / skips | **0 / 0** | 2 / 0 | 0 / 0 |
| lag band (judged, limit 4.17 ms) | 1.70 ms | 0.73 ms | 1.72 ms |
| receiver arrival gaps / max gap | 0 / 25.3 ms | 0 / 22.7 ms | 0 / 18.1 ms |
| lag drift | −1.16 ppm | −0.04 ppm | −0.78 ppm |
| scorebug Updates during the row | 6,029 at 10.01/s over 602 s | none | none |
| co-load | nocommsd up, load 1.69 → 2.36 | nocommsd up | nocommsd up |

Reading: with the linked clock pushing ten Updates a second into the on-air scorebug, the row stays inside every
D-038 limit and is no worse than the baseline (fewer repeats than the default baseline, lag band inside the range
the two baseline rows span, max arrival gap within 3 ms of them). Renderer and API clock displays agreed at all 122
five-second samples in `s1clock.json` (107 identical, 15 one tenth apart). Limits of this evidence: one 10-minute row; an explicit
`tc-pacer+pin` kit profile, so it says nothing about an app left on unset qos with the pin off.

### Known kit fault in run 1 (fixed on the PR branch)

`m2-timing.command` with `S1_CLOCK=1` kept its log FIFO inside the results folder; the end-of-run
`grep -r 'NDI runtime'` over that folder opened the FIFO and deadlocked against the script's own output. The row's
`report.json`, `frames.csv` and `s1clock.json` were complete (both written before the hang); `results.json` was
never written and the Terminal window never printed DONE. Fixed by moving the FIFO out of the results folder and
`grep -D skip` (kit fix K1 in round 1).

## Run 2: after fix round 1

Run 2 (kit `m4-75-g1fbd17b`, PR #21 @ 1fbd17b, 2026-12-13) is in `../s1-m2mini-20261213/` with its own
`evidence.md`: `RUN-S1-ROWS` **PASS** with NDI required (rows 1/3/4/5 PASS, B2 fix confirmed), and
`RUN-S1-D038-CLOCK` row **PASS** again (0 repeats / 0 skips, lag band 1.70 ms, 0 arrival gaps, max gap 19.5 ms,
6,023 Updates at 10.01/s); the launcher wrote `results.json`, printed DONE and exited on its own (K1 fix confirmed).
The run-1 / run-2 / pre-S1 baseline table for the clock row is in that file.
