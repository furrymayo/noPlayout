# 0178. Renderer load and long-task diagnostics behind `NOPLAYOUT_RENDERER_DIAG`

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** franky (card t_68d562d2); Caleb (D-057: diagnostics-only follow-up before choosing B/C/D)
- **Backfilled:** no
- **Related:** ADR 0057 (paint probe), 0072 (K2g page-load grace), 0077, 0102 (`NOPLAYOUT_RENDERER_STATS` lines), 0106, 0132 (pump triggers), 0135 (show kit), 0112 (evidence redaction)
- **Sources:** `docs/01-decisions.md` D-057; `docs/spikes/results/m4-show-20261208/evidence.md` (the m1-501 K2g: last paint 353 ms before the kill, probes unanswered 252 ms, pacer on time); build brief t_68d562d2.

## Context

On the 8 GB M2 show Mac a graphic's first load into the on-air renderer sometimes stops painting
for more than 250 ms. The output's probe check raises `PaintStall`, the supervisor logs `K2g:
paints stopped reaching the ring`, kills the renderer and promotes the warm standby; the output
pacer stays healthy throughout. Four of ten show runs had one such K2g. The existing logs say
*that* painting stopped (the probe seq, how long ago the last paint was) but not *what the
renderer was doing*: whether a module import, `customElements.define`, the graphic's `load()`,
layout, or something outside the page (the browser process, the GPU) held the frame. They also
cannot say whether the steady 10–12 paints/s of a static scene is content or the probe asking
for repaints every 100 ms.

Caleb's D-057 asks for a diagnostics-only step before the design choice (B: warm every graphic at
show open; C: cue into the standby and swap on TAKE; D: 8 GB below spec): no behaviour change, no
threshold change, then three API show repeats.

## Options considered

1. **Chromium tracing** (`--trace-startup` or the devtools protocol): complete, but a trace of a
   40-minute show is hundreds of MB, needs a tool to read, and its own overhead on an 8 GB machine
   is the thing under test.
2. **Engine-side inference only** (correlate K2g with the last load the engine sent): cheap, but it
   names a load, not the phase, and cannot see page work the engine did not request.
3. **Page-side observers plus renderer probe accounting, behind one knob, written as log lines:**
   the page already runs under our host runtime, so the standard `PerformanceObserver` entry types
   (`longtask`, `long-animation-frame`, resource timing) and our own load-phase stamps can be
   collected there and shipped out the channel that already exists (`console` → CEF
   `OnConsoleMessage` → renderer stderr → `app.log`). Costs a few lines per second and nothing when
   the knob is off.

## Decision

Option 3.

### The knob

`NOPLAYOUT_RENDERER_DIAG`: on when set and not `0`, read once at renderer start, announced by one
startup line (`noplayout-renderer: diag (NOPLAYOUT_RENDERER_DIAG) on|off`). Every code path this
ADR adds is behind it. With the knob unset the renderer and the page do exactly what they did
before: the only additions are an unused `window.noplayoutDiag` function on the page and the
startup line. The show kit sets it with `show-kit.py --diag`; `RUN-SHOW-API-DIAG.command` runs the
API show three times with it on. The app and engine pass their environment through to the
renderers (`children.rs` only removes the per-child `env_remove` list and the format knobs), so
the kit's variable reaches every renderer process, including respawns.

### Page side (`web/host/diag.ts`)

The renderer calls `window.noplayoutDiag()` on the **program** browser only, right after the
launch hand-off in `on_load_end`, only with the knob on. Until then nothing is recorded: the
runtime and loader hold `diag: undefined` and every hook is an optional call that evaluates
nothing. The diag:

- observes `longtask` and `long-animation-frame` with `buffered: true` (support is logged on the
  `page on` line) and raises the resource-timing buffer to 2000 entries;
- runs its own `requestAnimationFrame` loop (rAF count, widest gap) and a `MutationObserver` on the
  `#layers` stage that only sets a dirty flag and counts records; a diag rAF turns "dirty" into one
  mutated frame;
- times every load phase (`manifest`, `import`, `define`, `create`, `graphic-load`, `first-raf`)
  through the `LoadDiag` adapter on `HostRuntime` and `GraphicLoader`, keyed by the `LoadParams`
  object the runtime hands to `create()`, and keeps the last 32 loads for `during=`;
- emits every line with `console.info`, prefixed `noplayout-diag `; the first failure inside a hook
  logs `noplayout-diag error <message>` once and the hooks keep running. Nothing here throws into
  the host runtime.

### Why console → stderr

CEF already delivers the page's console messages to the browser process (`Console::on_console_message`
→ `Event::Console`), the renderer's stderr is the engine's stderr, and the engine's stderr is the
kit's `logs/app.log`. Writing each page line there (one `write_all`, like the `stats:` line) puts the
page's view, the renderer's view and the engine's K2g on one timeline in one file, with nothing
new to collect or redact. The event still goes to the engine unchanged (debug level there).

### Renderer side (`main.rs`, `cef_host.rs`)

With the knob on, the renderer writes:

- every forwarded page line as `noplayout-renderer: diag ch <c> slot <s> <active|standby>: <text> recv@<utc_ms>`;
- probe accounting beside the unchanged probe (`ProbeDiag`): a record opens when the probe fires
  (one at a time, the oldest kept); the first paint after it answers it with latency
  `last_paint − probe`. `probe N answered +<ms> ms` is said at 50 ms or more; `probe N unanswered
  for <ms> ms, last paint <ms> ms ago` once per record at 150 ms, so it prints before the 250 ms
  K2g kill; and a 1 Hz `second paints/probes/probe-paints/content-paints/probe-paint-max/
  begin-frames/last-paint` line from its own deltas (the `stats:` counters are never reset by it);
- `ui-thread busy <ms> ms (<what>: <ms> ms; pump <us> us)` for a loop iteration of 50 ms up to the
  existing 200 ms `UI thread busy` line, which is unchanged.

The supervisor's `K2g: paints stopped reaching the ring` line gains `channel=<id>` (one field); no
other engine change.

### The line grammar (the stable contract for `scripts/k2g-attribute.py`)

Times in ms with one decimal; `@<epoch ms>` is `Math.round(performance.timeOrigin + t)` on the page
and `utc_ms()` in the renderer; `inst` is the first 8 characters of the instance id; URLs appear as
paths only (no origin); values carry no spaces except where shown.

```
noplayout-diag page on channel=<c> role=<r> longtask=<yes|no> loaf=<yes|no>
noplayout-diag load-start inst=<8> gen=<g> layer=<n> cued=<0|1> replay=<0|1> @<epoch>
noplayout-diag load-end inst=<8> gen=<g> graphic=<manifest.id or main basename> status=<code> manifest=<ms> import=<ms> import-first=<yes|no> define=<ms> create=<ms> graphic-load=<ms> total=<ms> first-raf=+<ms|none> resources=<count>/<KiB> slowest-resource=<path>:<ms>|none @<epoch of load start>
noplayout-diag longtask dur=<ms> @<epoch start> attr=<containerType/name|none> during=<list|none>
noplayout-diag loaf dur=<ms> blocking=<ms> @<epoch start> script=<ms> style-layout=<ms> render=<ms> scripts=<item;item;item|none> during=<list|none>
noplayout-diag cadence window=10 rafs=<n> raf-max-gap=<ms> mutated-frames=<n> mutations=<n> animations=<n> longtasks=<n> longtask-ms=<ms> heap-mb=<n|na> @<epoch window end>
noplayout-diag error <message>
noplayout-renderer: diag ch <c> slot <s> <role>: <any page line above> recv@<utc_ms>
noplayout-renderer: diag ch <c> slot <s> <role>: probe <seq> answered +<ms> ms (probe @<utc_ms>)
noplayout-renderer: diag ch <c> slot <s> <role>: probe <seq> unanswered for <ms> ms, last paint <ms> ms ago|none @<utc_ms>
noplayout-renderer: diag ch <c> slot <s> <role>: second paints <n> probes <n> probe-paints <n> content-paints <n> probe-paint-max <ms> begin-frames <n> last-paint <ms> ms ago|none @<utc_ms>
noplayout-renderer: diag ch <c> slot <s> <role>: ui-thread busy <ms> ms (<what>: <ms> ms; pump <us> us) @<utc_ms>
```

`load-end` is emitted after the first diag rAF following `graphic.load()` settling (so it carries
`first-raf`); a failed or retired load still emits it with its status and `first-raf=+none` when no
rAF came within 2 s. `import-first=yes` when the main module URL had not been imported in this page
before. `resources` counts `PerformanceResourceTiming` entries whose start lies in the load
interval and sums their `encodedBodySize` in KiB; `slowest-resource` is the longest one.
`during=` lists `<inst8>:<phase>` for each kept load phase whose interval overlaps the entry
(open phases overlap everything after their start). `loaf`'s `script` is the sum of
`scripts[].duration`, `style-layout` and `render` are measured from the frame end, and `scripts`
are the three longest as `<invokerType>:<invoker>|<sourceFunctionName or ->|<path>:<charPosition>=<ms>(fl <forced style/layout ms>)`
with spaces in the invoker replaced by `_`. `cadence` comes every 10 s; `animations` is
`document.getAnimations().length`; `heap-mb` is `performance.memory.usedJSHeapSize` when present.
`last paint none` means no paint yet in this renderer's life.

Changing a key, an order or a unit here is a change to `k2g-attribute.py` and its synthetic fixture
in the same PR.

### Clocks

Both stamps are wall clock: the page's `@` is its `performance.timeOrigin + performance.now()`, the
renderer's is `SystemTime::now()`. They agree to the page's clock skew against the host, which is
nil on one machine. Receipt of a page line is **delayed during a stall** (the console message
cannot leave a blocked renderer main thread, and the renderer's own loop may be held), so every page
line carries the stamp of the thing it describes (a load's start, a task's start, a window's end)
and the renderer adds `recv@` for the receipt; `k2g-attribute.py` places page lines by their own
stamp and renderer lines by theirs.

### Deliberately not changed

`PROBE_AFTER_NS` and the probe/invalidate logic, the pump, guard and hint logic, begin-frame issue,
`UI_BUSY_LOG`, K2g detection and every engine threshold, and the existing line formats (`stats:`,
`pump triggers`, `late begin-frame`, `UI thread busy`, which `scripts/` parsers read). No new crate
or npm dependency; the renderer still links `proto`, `frames` and `cef` only.

### Reading the result

`scripts/k2g-attribute.py <results-folder>...` (Python 3.9, stdlib; it ships in the kit) reads
`logs/app.log(.gz)`, strips ANSI, attributes each K2g to the renderer whose `probe … unanswered`
line came within 400 ms before it (else the renderer that went silent), lists that renderer's
lines in [−1500 ms, +200 ms] and gives a one-line verdict: the longest `longtask`/`loaf`
overlapping the stall window (from the unanswered line's last paint to the kill) with its
`during=` and top script, or "no page long task in the window" with the `ui-thread busy` lines.
It also tabulates long tasks of 250 ms or more (with a count of all 50 ms or more), paint
cadence per renderer over active seconds (median and p90 of paints, probe-paints and
content-paints per second, rAFs and mutated frames per 10 s, and the median probe-paints/paints,
which answers the content-or-starvation question), every load, and `vm.csv`.

## Consequences

- With the knob on, a stalled first load leaves a trace of what held the page: the phase
  (`during=`), the long task's attribution and, for long animation frames, the script and its
  forced style/layout time. A stall with no page long task points outside the page's main thread.
- Three API runs with the knob on cost nothing but log volume (about ten renderer lines and one
  page cadence line per renderer per second, plus one `load-start`/`load-end` pair per load).
- The log grammar becomes a parsed contract; the renderer's existing lines were already one.

### Limits

- `longtask` and `long-animation-frame` see the renderer process's **main thread** only. A stall
  in the browser process (CEF UI thread) shows as `ui-thread busy` or as a late `probe …
  unanswered`; a GPU or compositor stall shows as a stall **with no page long task**. The
  diagnostics then say where it is *not*, which still decides between B/C/D.
- Mutation counting misses canvas and CSS-only animation (no DOM records), so a page can be
  animating with `mutated-frames=0`; `animations=` (running `document.getAnimations()`) covers the
  CSS/WAAPI case, canvas stays invisible to it.
- `heap-mb` is Chromium's coarse `performance.memory` value, present on CEF; `vm.csv` is the
  machine's view at 1 Hz, not the renderer's.
- The probe accounting attributes the first paint after a probe to that probe; content that
  happens to paint right after a probe is counted as a probe paint. Over a static scene this is
  what we want to measure; over an animating scene probes rarely fire at all.
- `long-animation-frame` measures from a frame's first task to its presentation, so a renderer
  that gets begin-frames at 10 Hz (the standby, and every renderer in a coalescing agent shell)
  reports frames of 50–100 ms with `blocking=0.0 script=0.0`: no page work, just the wait for a
  rendering opportunity. They are kept (a frame that waited 300 ms for a begin-frame is exactly
  the "stall with no page long task" signal) and cost about ten lines a second on a standby;
  `k2g-attribute.py` ranks by duration and shows `blocking`, so readers can tell the two apart.
- The diag's own rAF loop asks Blink for a main frame on every begin-frame the renderer issues.
  That is observation cost, not a paint source: with no DOM or style change the frame has no
  damage and CEF calls no `OnPaint` (the wiring smoke's standby showed `content-paints 0` with
  every paint a probe answer). The cadence question is still judged against the knob-off show
  runs' `stats:` paint rates, so an observer effect would show as a difference there.
- Timing numbers from an agent shell on a Mac with timer coalescing are wiring evidence only; the
  kit runs from a Terminal `.command` in the logged-in desktop.
- Numbered 0178: 0177 was taken on another branch (`d064/pinned-links`) while this one was open.
