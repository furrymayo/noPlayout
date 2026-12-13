# M4 Basketball show checks

On the reference 8 GB M2 mini, keep noComms running. The kit checks both NDI
sources (`NOPLAYOUT Show Main`, `NOPLAYOUT Show Video Board`) with its own
receivers on this Mac, held for the whole run: a source counts as sending when
those receivers get its frames. NDI Studio Monitor is optional, for your eyes only
(it shows one source per window; File → New Window for the second).

On this 8 GB Mac the Playout preview monitors are off by default (D-056); the
runs use that default.

1. Double-click `RUN-SHOW-KEYS.command` in Finder. Leave the mouse and keyboard
   alone while it runs. In System Settings → Privacy & Security, Terminal needs
   three one-time permissions: Automation → Terminal → System Events,
   Accessibility → Terminal, and Screen Recording → Terminal. Answer the macOS
   permission prompt on the first call; the kit waits up to 30 seconds for it.
   All three grants are checked before the app/show launches; missing grants each
   get their own instruction. Accessibility requests the macOS prompt; use + to
   add Terminal if it is not listed. Screen Recording may need Terminal to request
   access once before it appears in Settings; choose Quit & Reopen if offered,
   then double-click again. A newly shown prompt means not yet allowed, not refused.
2. After it finishes with PASS followed by DONE, double-click
   `RUN-SHOW-API.command`. It runs the same show without sending keys.
3. Keep both new `results/host-<UTC>-show-*` folders and tell Franky what you saw
   on both NDI sources. DONE alone is not PASS; a missing runtime, refused key,
   missing screenshot or failed checkpoint makes that run fail.

Both files use this kit's app/engine and a fresh temporary profile. They do not
attach to or stop another noPlayout engine. The source names above are distinct
from the older timing kit's sources. Run the files one at a time.

Results include checkpoint state and monitor pictures, measured pixel checks,
redacted kept logs, and (keyboard run) cropped window PNGs and process-tree RSS /
CPU. The folder's `host` is a literal privacy label. Review screenshots before
sharing; the text evidence scanner cannot judge a picture's private content.
No credentials or temporary engine profile are copied to results.

Progress prints each of the 30 steps and each checkpoint as it happens. The run
budget is 1200 seconds; timeout, Ctrl-C, closing Terminal (SIGHUP) and SIGTERM keep
available logs and clean up only the owned app/engine. `S7A_KEEP_LOGS=0` disables
kept app/engine logs (default 1).
A pixel FAIL remains FAIL even if the +5-second diagnostic capture recovers;
`recoveredAfter5s` records that observation. C1 may fail intermittently on the
mini while the matchup's OUT picture is stuck; do not ignore it or relax checks.

For Usopp's screenshot review: Screen Recording refusal can produce a
non-empty desktop-only PNG on recent macOS. The kit now requires a successful
Screen Recording permission preflight, an owned app window ID with matching
bounds, and a window-only PNG of the expected size (1× or 2×). Its window JSON
records those checks. This is not a substitute for reviewing the actual UI,
selected/tally wording or private picture content on the mini.

Fixed drawn content also has committed PNG reference crops beside
`fixtures/test-shows/basketball-regions.json`. Every crop must match at least
95% of its pixels within 20 per RGB component. The scorebug includes separate
home-score and clock crops at C3; the ticker also checks its item-text region.
The existing presence, transparency, action-change and color checks remain.
All asserted/reference regions must first settle to at least 99% agreement
between captures at least half a second apart. Stable incomplete graphics that
fall outside the reference tolerance fail; the current tolerance can accept a
fade at about 86% drawn. The mini's first run will inform any later tightening.

If the first mini run fails with `reference mismatch`, run this once from
Terminal (not the keys launcher). First cd into the kit folder (drag it onto
Terminal after typing `cd `, then press Return). Send Franky the new
results folder including `reference-candidates` and its `match.json`:

    /bin/bash RUN-SHOW-API.command --recalibrate-references

This API-only diagnostic runs the same show once and captures crops at the same
samples. Its folder ends in `-show-api-recalibration` and session.json marks it
as recalibration. The candidate folder's match.json records every crop's match
percent and worst pixel delta against the committed reference. Content mismatches
are recorded without stopping; an unusable empty-channel reference still fails.
It does not overwrite committed references, relax other checks, or count as
acceptance. Keep the original failed folder as well. Franky reviews
cross-host differences before any reference change; do not copy candidates over
the committed PNGs yourself.

## Renderer stall diagnostics (D-057): `RUN-SHOW-API-DIAG.command`

Double-click it after the two runs above. It runs the API show three times in a row
(about 35–45 minutes in all, roughly 12 minutes a run) with the renderers' load and
long-task diagnostics switched on (`NOPLAYOUT_RENDERER_DIAG=1`, ADR 0177) and a
one-per-second memory sample (`logs/vm.csv`) in each results folder. Leave noComms
running as usual; nothing else changes about the show, the checks or the pictures.
Each run gets its own `results/host-<UTC>-show-api` folder (its `session.json` says
`"diag": true`); the launcher prints each run's exit code and folder, carries on after a
failed run, and ends non-zero if any run failed. Keep all three folders and tell Franky
which runs reported a renderer restart. The extra `noplayout-renderer: diag ...` lines
live in the kept `logs/app.log`; `scripts/k2g-attribute.py <folder>...` reads them.

Full 30-step operator/API sheet, checkpoint rules and known unverified items:
`docs/test-shows/basketball-show.md`. These two runs are still pending on the mini.
Development monitor-only passes do not replace the NDI check. This kit must include
the integrated M4 UI and persistent-token/port discovery (ADR 0136) before staging.
