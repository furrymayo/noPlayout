# M2 fix-up mini runs, 2026-12-05/06 (PR #13, card t_03812d23)

Copied from the M2 mini's kit `results/` (read-only pull). Host names are replaced by `m2mini` /
`m4mini` in file names and `<host>` inside; the kit path is `<kit>`; large logs and CSVs are gzipped.
`scripts/evidence-scan.py` is clean over this folder. Judge from the JSON files, not log summaries.

| Run (UTC) | Kit / commit | Profile | What | Result |
|---|---|---|---|---|
| `20261205T193642Z` | m1-200 / 0d69a1a | tc-pacer, pin 1 | S7a (D-027 recovery at paint) | FAIL 17/21: `play` 504 under the pin (DIAGNOSIS 2026-12-05) |
| `20261205T195914Z` | m1-200 / 0d69a1a | tc-pacer, pin 1 | S7b | FAIL: K5/K6 504 at `play`; K1–K4 had no runs |
| `20261205T210428Z` | m1-200 / 0d69a1a | tc-pacer, pin 1 | Eight-format matrix (`-formats-*`) | 1080p59.94/29.97/25 pass, 1080p50 fail, all 2160p received 0×0; `results.raw-invalid-json.txt` is the bash 3.2 bug fixed in b3cdb75 |
| `20261205T224504Z` | m1-206 / 3e9e05e | tc-pacer, pin 0 (D-048) | S7a | **pass**: 21 cases + static control, 0 failures |
| `20261205T233833Z` | m1-206 / 3e9e05e | tc-pacer, pin 0 | S7b | **harness defect, not evidence either way**: every restore-judged run "not restored" because t1 paired KEY with FILL patch A, which the probe covers (ADR 0110 Consequences R3 amendment). K5 slow/stuck and K6 ok. Rerun on the fixed kit |
| `d043-*-20261206T013109Z` receiver + `20261206T013127Z` sender | m1-206 / 3e9e05e | tc-pacer, pin 0 | Two-mini D-043 first-air row | **FAIL** `lagBand` 17.37 ms (limit 4.17) and 1 unpaired skip; arrival gaps 0, max 23.0 ms. Attribution: `../d043-attribution-20261206T013109Z.txt` |
| `20261206T003631Z`, `003709Z` sender | m1-206 | pin 0 | D-043 sender attempts | stopped in the reference phase (log only) |
| `20261206T022818Z` (`m2mini-20261206T022818Z-s7b-*`) | m1-209 / 5c5b259 | tc-pacer, pin 0 | S7b (R3 pairing fix 4fc05e2) | **FAIL, one run**: the pairing fix works (K1, K2, K2g, K3a, K4 and cold each restored 20/20, warm path, cold for cold; K2g-static none; K5 slow / K5 stuck / K6 no failures), but **K1 run 8** had a 148 ms FILL / 129 ms KEY arrival gap at the receiver about 0.4 s after a clean 11 ms warm promotion, so its outage ran to 1049 ms (K1 line 500 ms) and the both-plane >100 ms gap rule failed: `withinFailLine` 19/20, verdict FAIL, `s7b: exit 1`. The engine log has the output process stalling at that moment (`blocked send` FILL 79 ms / KEY 32 ms, then `late lane wake` 55 ms) while the standby renderer was starting; the same output stalls (31–302 ms) appear only during the K1 series, the first ~2 min of the session, and in no other kind's engine. Output-process stall, not the recovery path; the pin-1 S7b on the D-049 kit re-runs it |
| `native-20261206T030220Z/` | m1-209 / 5c5b259 | engine default (pin 0) | R7 `RUN-M2-NATIVE.command`, Aqua | **pass, 20/20 steps**: test pattern on Program, receiver count 0 → 1 → 0, runtime missing (per-process facility) with searched list, install link and Check again, no crash, monitor still working, clean quit. Screenshots cropped to the app window (desktop, menu bar, Terminal and Finder removed; the macOS screen-recording prompt that covers part of the preview in 02–06 is the OS asking for Terminal's capture grant) |
| `20261206T003830Z` sender | m1-206 | pin 0 | D-043 sender attempt | **DISCARDED** (Caleb): paired with the wrong receiver command on the M4, no valid receiver result. Kept only as the attempt record |
| `20261206T125153Z` (`m2mini-20261206T125153Z-s7a-*`) | m1-212 / 5a39b17 | engine default: tc-pacer, pin 1 with ADR 0113 (D-049) | S7a (D-027 recovery at paint) | **pass**, exit 0: K1, K3a, K4, kill-mid-intro pass their lines and K2, K2g, K2g-static, cold are recorded (20 runs each, 0 errors); all 21 recovery cases 0 failures; 600 s static control with no window lacking a dumped slot and no recovery |
| `20261206T134731Z` (`m2mini-20261206T134731Z-s7b-*`) | m1-212 / 5a39b17 | engine default: tc-pacer, pin 1 | S7b (recovery at the receiver, both-plane verdict) | **pass**, exit 0: K1, K2, K2g, K3a, K4 and cold each restored 20/20 on the expected path, no FILL or KEY arrival gap over 100 ms (max 53 / 49 ms), outage max K1 42 / K2 65 / K2g 397 / K3a 591 / K4 818 / cold 364 ms; K2g-static none; K5 slow, K5 stuck and K6 no failures |
| `d043-*-20261206T144517Z` receiver + `20261206T144549Z` sender | m1-212 / 5a39b17 | tc-pacer, pin 1 (exported explicitly, same values as the default) | Two-mini D-043 first-air row + real-graphic check | **pass under the D-038 bar (§6.1 partial)**: 35,964 frames, 1 matched event (2-slot hold at 1614 + catch-up, 2 repeats, cap 3, one late paint), 0 unpaired skips, 0 tc / judged step errors, band between events 1.72 ms (limit 4.17), 0 arrival gaps (max 23.9 ms), 0 disconnects, alpha 0 errors; `scripts/rejudge-d039.py` on `frames.csv` agrees; real graphic PASS (scorebug `play` 200 in 1 s, no recovery). Attribution: `../d043-attribution-20261206T144517Z.txt` |

The only valid pin-0 D-043 row is the 01:31 sender + 01:31 receiver pair. The sender's run stopped
after its 660 s stats line with no DONE (closed after the receiver finished); the receiver judged the
full 35,964-frame row.

D-043 pin-0 row, read from `frames.csv`: lag sits at its start level for frames 0–67, steps up one
slot (+17.0 ms) at the hold on frame 68 and stays there; frame 3422 arrives once at the old level
(the unpaired skip) and frame 3423 holds again; the rest of the row sits one slot up (16.6–17.3 ms,
median drifting 17.1 → 16.6 ms). Between those steps the spread is about 1.7 ms. Both holds are late
paints (renderer on time, the paint reached the ring after the cut-off). This is the latency ratchet
D-039 option b and D-048 named: without the pin a late paint is shown one slot late instead of being
held and caught up.
