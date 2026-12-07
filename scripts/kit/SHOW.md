# M4 Basketball show checks

On the reference 8 GB M2 mini, keep noComms running and open NDI Studio Monitor
for `NOPLAYOUT Show Main` and `NOPLAYOUT Show Video Board`.

1. Double-click `RUN-SHOW-KEYS.command` in Finder. Leave the mouse and keyboard
   alone while it runs. In System Settings → Privacy & Security, Terminal needs
   three one-time permissions: Automation → Terminal → System Events,
   Accessibility → Terminal, and Screen Recording → Terminal. Answer the macOS
   permission prompt on the first call; the kit waits up to 30 seconds for it.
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
budget is 1200 seconds; timeout and Ctrl-C keep the log and clean up only the
owned app/engine. `S7A_KEEP_LOGS=0` disables kept app/engine logs (default 1).
A pixel FAIL remains FAIL even if the +5-second diagnostic capture recovers;
`recoveredAfter5s` records that observation. C1 may fail intermittently on the
mini while the matchup's OUT picture is stuck; do not ignore it or relax checks.

For Usopp's screenshot review: Screen Recording refusal can produce a
non-empty desktop-only PNG on recent macOS. The kit now requires a successful
Screen Recording permission preflight, an owned app window ID with matching
bounds, and a window-only PNG of the expected size (1× or 2×). Its window JSON
records those checks. This is not a substitute for reviewing the actual UI,
selected/tally wording or private picture content on the mini.

Full 30-step operator/API sheet, checkpoint rules and known unverified items:
`docs/test-shows/basketball-show.md`. These two runs are still pending on the mini.
Development monitor-only passes do not replace the NDI check. This kit must include
the integrated M4 UI and persistent-token/port discovery (ADR 0136) before staging.
