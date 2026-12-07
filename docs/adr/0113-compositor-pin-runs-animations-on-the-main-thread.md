# 0113. The compositor pin runs animations on Blink's main thread (`--disable-threaded-animation`)

- **Status:** accepted (Caleb "accept", 2026-12-06, D-052). Was: proposed (accepted when Caleb approves the PR; the pin-1 first-air default it enables is effective after the fresh D-027 S7a/S7b and the two-mini D-043 row at pin 1, with the real-graphic check, pass on this head). Refines ADR 0085 (what "pin on" appends); ADR 0109's amendment for D-049 returns the first-air pin default to on. ADR 0106 (pump guard) and ADR 0107 (lead 1.25) unchanged.
- **Date:** 2026-12-06
- **Deciders:** Franky (card t_03812d23), on Caleb's D-049 ("B is fine. Let's get it fixed.")
- **Related:** ADR 0085 (the pin), ADR 0109 (first-air profile, amended by D-048 and D-049), ADR 0102
  (switch handling), D-039, D-043, D-048, D-049; `crates/noplayout-renderer/src/cef_host.rs`
  (`PIN_SWITCHES`, `pin_switches`), `.github/workflows/ci.yml` (pinned conformance step);
  `docs/spikes/results/m2-fixup-20261205/d049/` (the measurements below)

## Context

The compositor pin (`NOPLAYOUT_CEF_PIN_FRAMES=1`, ADR 0085) appends Chromium's
`--run-all-compositor-stages-before-draw`, so each external begin-frame's draw waits for that frame's
own main-thread commit. It is what made the two-mini D-043 row pass (2.3 ms lag band); without it a
late paint ratchets latency one slot for good (D-043 at pin 0, 2026-12-06: 17.4 ms band, D-049).

Under the pin every graphic whose `play` awaits Web Animations `Animation.finished` answered 504 at the
host's 5 s method timeout (kit m1-200 S7a/S7b, 2026-12-05). Option A (D-048) turned the pin off; Caleb
then chose B (D-049): fix the hang and restore the pin. "`finished` never resolves" had been inferred
from the code path, not instrumented.

## Measurements (build Mac, kit m1-209 binaries, functional only, not timing)

A passive CDP sampler (`remote-debugging-port` through the diagnostics-only
`NOPLAYOUT_CEF_EXTRA_SWITCHES`) read the page every ~400 ms during the scorebug's `play`, adding no
`requestAnimationFrame` callback or animation of its own:

| Profile | During `play` | `play` |
|---|---|---|
| pin 1 | the intro's 7 animations start (`running`, currentTime 89 → 496 ms), then `document.timeline.currentTime` **stops** at +496 ms while `performance.now()` advances; the animations stay `running` at 496 ms; a `requestAnimationFrame` registered afterwards **never fires**; paints keep reaching the output | 504 after 5 s |
| pin 1 + `disable-threaded-animation` | timeline advances, animations finish, rAF fires | 200 in ~1–2 s |
| pin 0 | same as the row above | 200 in ~1 s |

So under the pin Blink receives no further main frame once a compositor-thread (threaded) animation is
running; `finished`, which resolves on a main-thread timeline update, can never resolve. Across all six
Basketball graphics (load / play / stop): pin 1 → 6 of 6 `play` 504; pin 1 +
`disable-threaded-animation` → 6 of 6 200; pin 0 → 6 of 6 200; no renderer recovery in any run.
The conformance suite with `NOPLAYOUT_CEF_PIN_FRAMES=1` on the PR head before this change fails all six
Basketball cases (`play` 504) and passes the nine EBU examples; with this change all pass.

Chromium's own begin-frame-controlled mode (`--deterministic-mode`, headless) sets
`run-all-compositor-stages-before-draw` together with `disable-threaded-animation`
(GoogleChrome/chrome-launcher `docs/chrome-flags-for-tools.md`); we had set only the first. Why the
impl-thread animation stops main frames under the pin is not traced into Chromium's scheduler; the fix
rests on the measurements above.

## Decision

1. **Pin on appends two switches**, in this order: `run-all-compositor-stages-before-draw` and
   `disable-threaded-animation` (`cef_host::PIN_SWITCHES`, applied through `pin_switches(pin)` in
   `on_before_command_line_processing` for every process type, as the pin was). Web Animations and CSS
   animations then tick on Blink's main thread, inside the main frame the pin already waits for.
2. **Pin off appends nothing**, so the pin-0 path is exactly what S7a/S7b passed at pin 0 on kit m1-206.
3. The renderer's start line says what ran: `compositor pin (NOPLAYOUT_CEF_PIN_FRAMES) on:
   run-all-compositor-stages-before-draw + disable-threaded-animation`.
4. **Regression guard in CI.** A step after the unpinned conformance run repeats the six Basketball
   cases with `NOPLAYOUT_CEF_PIN_FRAMES=1` (`--only 'bball-*'`), gating on the lanes where conformance
   gates (linux) and informational elsewhere, with its own `conformance-pin-<lane>` artifact. The
   kit's first-air real-graphic check (ADR 0109 amendment §3) stays as the on-hardware guard.

## Consequences

- With the pin on, animated frames need a main-thread animation tick. Under the pin every draw already
  waits for the main frame, so the added cost is the animation update itself; whether it shows in the
  D-043 band is what the pin-1 re-proof measures (two-mini row with the real-graphic check). That
  proof came back on this head (kit m1-212 = 5a39b17, 2026-12-06; ADR 0109 "Evidence"): S7a and S7b
  exit 0 with no failures, and the two-mini D-043 row passed under the D-038 bar with a 1.72 ms
  between-events band (one late-paint hold, 2 repeats, cap 3) and a passing real-graphic check.
- Compositor-thread animations are gone while pinned: an animation can no longer keep moving through a
  main-thread stall. For a pinned renderer that was already true of everything else on screen, and the
  stall detectors (K2g, ADR 0062/0079) treat a stalled main thread the same either way.
- Rollback: revert the `PIN_SWITCHES` entry (the 504 returns under the pin), or return the first-air
  pin default to 0 (ADR 0109 / D-048 state).
- Not decided here: Windows and Linux timing (D-019), 1080p50 and the 2160p oracle (PLAN §6.1 items for
  Caleb), the CEF pump round-up experiment (card t_07a40c9c).
