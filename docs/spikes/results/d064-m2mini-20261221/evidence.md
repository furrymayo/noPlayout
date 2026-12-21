# D-064 M2 kit check: real pf run on the M2 mini (2026-12-21)

- Run: `<kit>/results/<host>-20261221T135711855317Z-d064-webimage/` (operator: Caleb, remote GUI session, admin password typed once).
- Kit: `m4-191-ged8f0b6 aarch64-apple-darwin`, built from PR #28 head `ed8f0b6`. Later PR #28 commits up to `98bea6a` change only `crates/noplayout-core/src/media/svg.rs` and ADR 0177 §4.5 (SVG content rules), so the kit, timing and pf paths this run measured are unchanged.
- Files: `d064.json` (kit result, byte-identical to the mini's), `engine.log`, `app.log.gz` (kit path redacted to `<kit>`), and the five monitor captures the kit judged (`baseline`, `first-painted`, `post-take`, `recoveryK3`, `recoveryK1`).
- Adjudicated from the measured fields in `d064.json` and the kept logs, not from the launcher's DONE line.

## Verdict: PASS (13/13 rows)

| Row | Kit | Independent read |
|---|---|---|
| setup / pin / cue | PASS | Pin saved 1,164 ms after set (fetching → saved), 482-byte SVG; CUE reply 14 ms (first graphic load). |
| offlineConfirmed (pf mode) | PASS | Real `pfctl` (`simulated: false`). Anchor `com.apple/noplayout.d064` read back active (1 rule, 8 table entries). Try 1, poll 1: 4/4 IPv4 addresses ETIMEDOUT (pf drop); rule counter delta 12 ≥ 8 addresses. The show network stayed an online path; NDI runtime ok. |
| engine refresh blocked | (in offline row) | Explicit refresh failed `category=timeout`; state `unreachableUsingCopy`, same sha, `fetchedAt`/`checkedAt` unchanged. |
| take | PASS | 41 samples, same sha, no fetch, painted, 0 telemetry errors. `post-take.jpg` shows the logo at the recorded rect. |
| recoveryK3 | PASS | `ctl hang 3000` → `K3a` → warm promotion; healthy 595 ms after injection; crop match 100 %; same sha. |
| recoveryK1 | PASS | Kill → K1 warm promotion; healthy 31 ms; crop match 100 %; 58 samples, same sha. |
| pfCleanup | PASS | pf Disabled before → Disabled after; the kit's enable reference released; anchor left with 0 rules. The 600 s root watchdog exited on its own; no root `pfctl`/`sleep` left afterwards. |
| replug | PASS | Block removed automatically; probe reachable again; interfaces online. |
| execution / cleanup / evidenceScan | PASS | Mini idle afterwards. |

Across the whole offline window: 58 media samples carry **one** (sha, fetchedAt, checkedAt, state) tuple. The picture came from the engine's local `/media` copy through TAKE, K3 and K1.

Show side (D-053): nocommsd up at start and end, load average 1.5 → 2.5. NDI receiver checkpoints before TAKE, after TAKE, after K3 and after K1 were all receiving. Four checkpoints, not a zero-gap continuity oracle.

## Limits
1. **IPv6 half of the block not exercised.** The mini has no IPv6 route; IPv6 probes were already EHOSTUNREACH at baseline, so only the IPv4 rules were proven to drop traffic.
2. NDI continuity is checkpoint-level only.
3. One run, one fixture (Basketball sponsor bug with a pinned web SVG logo).
4. Kit text nit: `limitations[0]` still reads "…unproven in dry run" in this non-dry run. Static string, no effect on any verdict; it goes with the next kit change.

## First play vs D-057 (informational, n = 1)

| | D-057 (M4, same mini, 2026-12-07) | This run |
|---|---|---|
| Stall at first CUE (first load) | ~350 ms paint block; K2g ~500 ms after first CUE | None: no K2g/PaintStall/K3 in Health records or the kept log from CUE to TAKE + 5 s |
| TAKE (first play) | — | reply 10.9 ms; first painted monitor frame 573 ms after TAKE |
| Longest paint hold near TAKE | — | one 20-frame hold (332 ms) ~12 frames after TAKE, below the K2g trigger; no recovery fired |

First play still costs the renderer about a third of a second on the M2, the same family as D-057's first-load stall, but it stayed under K2g and the network was not in the path (fetch blocked, copy served locally). Different endpoints from D-057 and one sample: not a speedup claim.

The cued page's `late paint` x5/x6 lines (~10–12 Hz repaint while cued) appear in every retained M4 show run on this mini on main code, so they predate this PR.

## S1 Health-publish bench (review t_c0aaed45 S1)

Same test binary on both hosts (built from `ed8f0b6`), `media_health_publish_cost_5000_items`: 5,000 items, 50 web images, 1,000 publications, single thread.

| Host | Cached publish | Old full-show scan (replayed lower bound) |
|---|---|---|
| M2 mini (load ~3, nocommsd up) | **1.02 µs/call** | 27,123 µs/call |
| Studio (load ~15) | 0.66 µs/call | 55,486 µs/call |

About 1/16,000 of a 59.94 frame. S1 is closed on the reference hardware.
