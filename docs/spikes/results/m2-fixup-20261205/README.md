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
| `20261206T003830Z` sender | m1-206 | pin 0 | D-043 sender attempt | **DISCARDED** (Caleb): paired with the wrong receiver command on the M4, no valid receiver result. Kept only as the attempt record |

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
