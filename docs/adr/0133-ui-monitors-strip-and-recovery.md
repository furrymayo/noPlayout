# 0133. Visible monitor pair, channel tabs, On-air strip and recovery presentation

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-07
- **Deciders:** franky (card t_d0d66944, M4 UI package U2; UI plan §2 ADR-G and §3 U2)
- **Related:** ADRs 0091, 0123, 0124, 0125, 0128–0131, 0140; UI.md rev 4/4.1 §0.7, §2.1–§2.3, §2.5, §2.9, §2.10; D-007, D-015, D-023, D-032, D-033, D-035, D-054; PLAN §2.13.3a, §2.14

## Context

Program must display the renderer output, not a browser reconstruction. Preview displays the
cue alone. Recovery notes must preserve the distinction between exact scores/data/steps and
a third-party graphic's own timers. A warning on an unselected channel cannot be hidden by
the current channel tab. These views must not add work to the engine's timing path.

## Decision

1. Reuse `web/ui/monitor.ts` for both sources. One WebSocket per visible tile, binary JPEGs
   decoded with `createImageBitmap`, a 480×270 canvas and one `next` credit after draw. Extend
   the client with the preview's `restarting`, `ok`, `unavailable` text callback (ADR 0124),
   leaving program `no_signal` intact. Retired sockets cannot deliver state, frames or close
   notifications into a replacement. Late bitmap decodes are closed without painting after
   visibility/instance retirement.
2. `playout/monitors/Monitors.svelte` renders Preview left, Program right, keyed by engine
   generation, origin, channel and token. Switching tab unmounts the pair. Page visibility
   closes both sockets, returning visibility resets state and reconnects. Leaving Playout
   unmounts monitors through the shell/U1 grid; wizard tiles reuse ProgramMonitor separately.
   No offscreen tile continues decoding.
3. Channel tabs exist only with multiple channels. They follow selected-item target until
   manually chosen, with a manual choice held until selection changes. Red dot means on air,
   amber triangle means the standby warning, and the degraded-settings mark is separate.
   Headers/footers and recovery overlays are DOM, never drawn into program pixels.
4. Program with no frames uses the empty-monitor token, Connecting for 3 s then the approved
   no-picture sentence, monitor-only note and Health button. Transparent received frames are
   a picture, without empty-state text. The red cannot-draw overlay wins over cold-restore
   amber, and both suppress connecting/no-picture copy. Warm promotion has no cold overlay.
   Preview keeps its cue header during restart and uses the approved unaffected-air note.
5. `strip/recovery.ts` derives one presentation from optional Health recovery fields: neutral
   exact standby, amber inexact/rebuilding/not-ready/failed, off vocabulary only for tests;
   the light's hover, tab warning, per-timer chip notes, overlays and failover/recovered
   toasts. Clock notes carry the fixed replay bound in words, other timers say may differ,
   undeclared timing shows replay age only as information. Setting a clock never clears a
   note. Missing optional fields render nothing rather than fake controls.
6. The strip follows the active tab and always lists its on-air layers regardless of item
   selection. Each chip has OUT by U0's layer selector, so API-loaded graphics work too;
   transport never opens confirmation (D-054). Step and phase readouts are engine state.
   Pinned actions are the item's saved pins intersected with the manifest's actions. They
   call the item-action route without changing selection, cue or Preview. Payload forms
   open above the chip and use ADR 0140. No-payload refusals are reported, not left as
   unhandled rejected promises. Quarantined actions use that graphic's manifest label.
7. New warm-failover timestamps produce one 8 s amber toast; cold recovery produces the
   approved 5 s recovered toast with per-timer lines. Initial observation is not a failover.
   Output restart produces the approved strip sentence for 60 s. A 202 strip command shows
   the accepted/restarting badge without pretending the operation completed on air.
8. All state comes from U0's store/events/routes/types. In particular, events-v2 `channels`
   frames supply eventual renderer commits; a transport-time HTTP read is not completion.
   Engine epochs invalidate local editor/monitor lifecycle through U0's generation. No
   renderer, output-per-frame, pacer, guard, lead, launch-profile or harness-parser change.
9. The program monitor's background/key-view/PNG menu is hidden at M4: `TODO(M5)` in STATUS.
   No new dependency, Web output or M4.5 control is added.

## Verification and limits

- `monitor.test.ts`: preview frames, credit/retry/error handling, retired sockets and picture
  timeout. `monitors.test.ts`: tab following, marks, replacement footer and visibility helper.
- `Monitors.mount.test.ts`: two sockets only, tab/engine-generation retirement, preview words,
  program timeout/overlay priority, hidden reconnect and late-decode disposal.
- `strip.test.ts`, `recovery.test.ts`: pinned models, every supplied §2.9 state/note case,
  duration wording, expiry, warm/cold toast distinction and once-only timestamp observation.
- `OnAirStrip.test.ts`: mounted chips/notes/standby hover, selection-preserving actions,
  payload forms, OUT selectors without dialogs, refusal reporting and failover toast.
- Browser fixture captures exercise these components and the Basketball manifest, not the
  real engine's graphics or a physical NDI receiver. Desktop capture is unavailable in this
  session. Real cue/take/live score, renderer kill, pixel/focus and Usopp visual acceptance
  remain explicit integration checks, not inferred from fixture screenshots.

## Alternatives considered

`img` blob replacement churns allocations; always-connected hidden tiles waste decoding on
the mini; per-component polling forks authority. The round's plan rejects all three. Recovery
presentation remains in the UI, consuming existing control state, never in the frame path.
