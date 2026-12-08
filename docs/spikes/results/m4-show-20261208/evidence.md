# M4 mini acceptance: Basketball show, kit m1-502 (2026-12-08 UTC)

Kit `m1-502-g74dd4a9` (head 74dd4a9, `m4/playout`), M2 mini (8 GB), Aqua session, noComms
running (D-053), 2 × 1080p59.94 NDI, default settings: preview monitors off (D-056, 8 GiB).
NDI was proven by the kit's own receivers (`noplayout-oracle watch`), held for the whole run.
Caleb ran both launchers; results were copied, redacted (ADR 0112) and scanned clean.

| Run | Folder | Result |
|---|---|---|
| `RUN-SHOW-KEYS.command` (real keystrokes, no API substitute) | `m1-502-show-keys-20261208T024141Z/` | **PASS**: 30/30 steps, C1–C8 PASS (C4 pixels n/a by design: the timeout is covered), NDI received on both channels at every checkpoint, 0 K2g |
| `RUN-SHOW-API.command` | `m1-502-show-api-20261208T024437Z/` | **PASS**: 30/30 steps, C1–C8 PASS (C4 pixels n/a as above), NDI received on both channels at every checkpoint, 0 K2g |

Each folder keeps `log.txt`, `result.txt`, `session.json`, per-step engine state
(`step-NN.json`), per-checkpoint state, program frames and pixel/frame-sync records, the
kit's NDI watch status, `logs/driver.log` (with the app UI's own key trace on the keyboard
run) and `logs/app.log.gz`. The keyboard run also keeps the window PNGs (app window only,
checked) and RSS/CPU per checkpoint. The engine data directory is not kept.

In both runs, the only health events are at teardown after C8 (`stopping: API request`, then
output and renderer exits).

## Known issue (D-057): first-load renderer stall

This pair had no stall. The m1-501 API run (`host-20261208T022946000473Z`, not committed, and it
passed) had one K2g on the Video Board. It came 0.5 s after the first cue of "15 Timeout", on an
empty channel with previews off. The renderer stopped painting and answering probes for about
350 ms (last paint 353 ms before the kill, probes unanswered for 252 ms), while the output pacer
stayed on time (`pacer late max 0 ms`, 0 slots skipped). Recovery was a warm promotion. Earlier
runs with previews on stalled the same way on Main at Lineups. Attribution of the work inside
the renderer is the diagnostics-only follow-up (t_68d562d2). The K2g threshold is unchanged.

Still owed (STATUS M4 evidence table): Caleb/Usopp's human review of the keyboard window PNGs
and both NDI pictures.
