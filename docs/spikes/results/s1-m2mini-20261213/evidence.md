# S1 mini rows (spec §7 row 10): M2 mini, run 2, 2026-12-13 UTC

M2 mini (Mac14,3, 8 GB), Aqua session, noComms running (D-053). Kit folder `/Users/Shared/noplayout-kit-s1`
(`<kit>` below); the mini's host name is redacted to `<host>` in every file. Results were pulled read-only, without
the engine `data/` folders and without the renderer's Chromium profile files (`logs/cef-cache/`), and scanned
(text and decompressed `.gz`): no user paths, host names, LAN addresses or tokens remain (loopback URLs only). The
row captures (`*.jpg`, 480×270 JFIF, no metadata) are copied as written by the kit. Run 1 (kit `m4-57-g9ed4f3c`) and
its baseline table are in `../s1-m2mini-20261211/evidence.md`.

## Run 2: kit `m4-75-g1fbd17b` (PR #21 @ 1fbd17b, after fix round 1)

Caleb double-clicked both launchers on the re-staged kit; both printed DONE and exited on their own, and no kit
process was left on the mini afterwards.

| Launcher | Files | Result |
|---|---|---|
| `RUN-S1-ROWS.command` | `s1rows-m2mini-20261213T164009Z-*` | **PASS**, NDI required (`ndiRequired: true`): rows 1/3/4/5 PASS, every row's NDI check "received on both channels". B2 fix confirmed on hardware. |
| `RUN-S1-D038-CLOCK.command` | `s1clock-m2mini-20261213T164129Z-*` | **D-038 row PASS; clock load PASS**; `results.json` written, `log.txt` ends `results: …` then `DONE`. K1 hang fix (a7c48a2) confirmed on hardware. |

### RUN-S1-ROWS (`s1-rows.json`, judged per row from `checks`)

The driver ran against the kit's own engine with both S1 NDI outputs (`NOPLAYOUT S1 Main`, `NOPLAYOUT S1 Video
Board`) watched by the kit receiver for the whole run (`ndi-watch.json`, `ndi-summary.json`).

| Row | What it proves | Result |
|---|---|---|
| 1 | off-air +2: home score set to 2 with nothing on air | **PASS**. HTTP 200 with 0 instances on air; on TAKE all seven fields arrive at the renderer equal to what was sent (home 2, away 0, 1ST, fouls 0/0, timeouts 4/4); clock 20:00 stopped, 0 error; the home-score pixels match the reference (match 1.00, min 0.95); NDI on both channels. |
| 3 | OUT → TAKE with a running clock: data kept, clock ran off air | **PASS**. Off air 10.2 s; score, period and fouls kept (2–0, 2ND, 3/4); clock after the gap 449,021.07 ms against 449,021.19 ms expected from elapsed time (0.12 ms apart); the clock digits changed between the before-OUT and after-TAKE captures. One boundary sample: the renderer showed 7:30 while the API display read 7:29, sampled 1.2 ms after the clock crossed 7:29 (live 448,998.8 ms). The driver's rule allows one display unit (1 s above 59.9 s) for that sampling race; the frame captured right after shows 7:29 (`row-3-a.jpg`). |
| 4 | K1 renderer kill during the row | **PASS**. One K1 record: warm path, `standby: exact`, switch 0.015 ms, incarnation 1 → 2, 0 pending; data and clock identical after recovery (7:28, error 0); NDI on both channels. The engine log's one ERROR line is this deliberate SIGKILL of the renderer. |
| 5 | engine restart: the show reopens and carries on | **PASS**. Auto-reopened; score 2 → 2; clock still running, 439,016.16 ms against 439,015.15 ms expected (1.0 ms apart; tolerance 1,000 ms); instance 1 restored; data and clock identical after restart (7:18, error 0). The 5 NDI gap samples in `ndi-summary.json` (no frames for 1.5–5.8 s) are this deliberate restart, as the file notes. |

Co-load (D-053): nocommsd up throughout; 1-min load 1.04 → 1.98 over the 41 s run (`co-load.json`).

Engine-log notes, both unchanged from run 1 and not S1 changes: three `HTTP access token missing or wrong
source=127.0.0.1` warnings right after the renderers' page loads, and one `the on-air journal writer did not finish
within 2 s` warning at each engine shutdown (the 2 s join in `noplayout-engine.rs` dates from M4-D1 on main). Row 5
restored the show after that shutdown, so no on-air state was lost here; the warning is passed to review as an
observation, not an S1 fault.

### D-038 S1-clock row: run 2 against run 1 and the pre-S1 baseline

Same row as run 1: the kit's 1080p59.94 mode-A row with the explicit `tc-pacer+pin` profile (rt tc-pacer, pin 1,
pump guard 10.5 ms, begin-frame lead one period + 4.17 ms = 1.25 periods), Basketball S1 scorebug on air on layer 1
under the oracle on layer 10, Game clock under a minute (10 Hz display pushes) and re-set to 0:59.9 every 45 s.

No D-038 row without the scorebug was ever run on an M4 kit, so the M4-kit comparison is run 1 against run 2 (both
with S1 on air), and the reference without S1 stays the latest same-profile row on this mini before S1: run
`20261207T110213Z` (kit `m1-234-g7152468`, `../m2-timing-m2mini-20261207T110213Z.json`), whose `nohintceil` row
is today's default.

| | **run 2 (12-13, m4-75)** | run 1 (12-11, m4-57) | baseline default (12-07, nohintceil) | baseline hintceil (12-07) |
|---|---|---|---|---|
| judged frames | 35,964 | 35,964 | 35,964 | 35,964 |
| verdict (D-038 bar `d038FirstAir`, cap 3) | **pass** | pass | pass | pass |
| repeats / skips | **0 / 0** | 0 / 0 | 2 / 0 | 0 / 0 |
| lag band (judged, limit 4.17 ms) | **1.70 ms** | 1.70 ms | 0.73 ms | 1.72 ms |
| receiver arrival gaps / max gap | **0 / 19.5 ms** | 0 / 25.3 ms | 0 / 22.7 ms | 0 / 18.1 ms |
| lag drift | **−0.35 ppm** | −1.16 ppm | −0.04 ppm | −0.78 ppm |
| scorebug Updates during the row | **6,023 at 10.01/s over 602 s** | 6,029 at 10.01/s over 602 s | none | none |
| renderer vs API clock samples | **122: 113 identical, 9 one tenth apart** | 122: 107 identical, 15 one tenth apart | — | — |
| co-load | nocommsd up, load 1.97 → 2.06 | nocommsd up, load 1.69 → 2.36 | nocommsd up | nocommsd up |
| launcher end | **PASS/DONE, `results.json` written, exited** | hung after the row (K1) | DONE (one run, both rows) | (same run) |

Reading: run 2 repeats run 1's result on the fixed kit: 0 repeats and 0 skips with ten scorebug Updates a second
on air, the same 1.70 ms lag band, and a smaller max arrival gap. Every metric sits inside the D-038 limits and
within the range the two pre-S1 baseline rows span (lag band, gaps), with fewer repeats than the default baseline.
The new `coverage` block in `s1clock.json` confirms the judged frames lie inside the clock-load window (clock load
602 s; judged frames arrive from 1.9 s after the load started to 72 ms before it stopped). Limits of this
evidence: two 10-minute rows; an explicit `tc-pacer+pin` kit profile, so it says nothing about an app left on unset
qos with the pin off.
