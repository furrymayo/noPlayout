# D-049: why `play` timed out under the compositor pin (build Mac, 2026-12-06)

Functional pass/fail of method calls on the build Mac (agent shell), **not timing**: paints here are
late by design (timer coalescing), so nothing below says anything about the pacing band.
Binaries: kit m1-209-g5c5b259 (before the fix) and PR #13 after ADR 0113.

| File | What |
|---|---|
| `cdp-pin1.txt` | Scorebug `play` at pin 1, sampled every ~400 ms over CDP (`cdp-sample.mjs`, read-only: no rAF or animation added during the window). The 7 intro animations start, then `tl` (`document.timeline.currentTime`) stops at ~+500 ms while `perf` (`performance.now()`) runs on; animations stay `running`; afterwards one deliberate `requestAnimationFrame` **never fires** (`rafFired=0`); `play` 504 at 5 s |
| `cdp-pin1-main-thread-animations.txt` | Same at pin 1 with `disable-threaded-animation` added through the diagnostics knob: timeline advances, animations finish, rAF fires, `play` 200 |
| `cdp-pin0.txt` | Same at pin 0: as above, `play` 200 |
| `sweep-m1-209-*.txt` | All six Basketball graphics, load / play / stop in one engine: pin 1 → 6/6 `play` 504; pin 1 + `disable-threaded-animation` → 6/6 200; pin 0 → 6/6 200; no renderer recovery lines |
| `conformance-pin1-before-5c5b259.txt` | `NOPLAYOUT_CEF_PIN_FRAMES=1 cargo xtask conformance --release conformance` on 5c5b259 (before): nine EBU examples ok, **six Basketball FAIL** (`play` 504) |
| `conformance-pin1-after.txt` | The same command after ADR 0113: all 16 ok |
| `ci-step-pin1-after.txt` | The new CI step's exact command (`--only 'bball-*'`, pin 1) after ADR 0113: 6/6 ok; kept engine logs say `compositor pin (NOPLAYOUT_CEF_PIN_FRAMES) on: run-all-compositor-stages-before-draw + disable-threaded-animation` |

The sampler ran with `NOPLAYOUT_CEF_EXTRA_SWITCHES="remote-debugging-port=<port> remote-allow-origins=*"`
(diagnostics only; never set by the engine or the kit's timing rows).
