// noPlayout checkpoint probe (PLAN §2.13.6 load-frontier edge test 3; ADR 0144 §11; ADR 0149 §8).
//
// A TEST-ONLY wrapper over the real Designed runtime (no runtime fork): the probe's effect
// counters are the document's Number fields `a`, `b`, `c`, so they ride in the ordinary Designed
// checkpoint state and are restored by the ordinary `v_noplayout_restore`. The wrapper adds
// exactly these things a deterministic exactly-once test needs:
//
//   - `probe_bump { key, hold?, holdMs? }`: increments the counter for `key` synchronously at the
//     action's own timestamp (one `updateAction` on the inner runtime), draws the counters as a
//     pixel patch, and keeps the call's promise unresolved while `hold` is set (until
//     `hooks.release(key)`) or for `holdMs` milliseconds (the page's own timer: real CEF pages,
//     where no test code can reach `release`). A held call is the "latch": the host must defer any
//     checkpoint while it is pending, so no stored cut can carry an effect whose action is not
//     inside its frontier.
//   - `probe_arm_reject`: arms a wrapper-only `probeReject` marker on later cuts; every restore
//     carrying that marker answers 500. The document/data contract stays byte-identical.
//   - `hooks.rejectNextRestore(n)`: the next n `v_noplayout_restore` calls answer 500 (the same
//     hook for unit tests), without touching the inner runtime.
//   - A patch drawn on an overlay canvas when a 2D context exists (CEF; happy-dom has none):
//     recovery-probe geometry (9 × 8 cells of 16 px), bits 0–15 a, 16–31 b, 32–47 c, 48–63 zero,
//     64 even parity, 65–71 sync 1010101.
//
// Plain JavaScript with no imports, typed by `probe.d.mts`, so the same bytes serve the vitest
// tests (web/host/designed/checkpoint-probe.test.ts) and the real-CEF package
// `crates/noplayout-core/tests/cef_designed_protocol.rs` appends after the embedded runtime
// bytes. Hooks are returned to the caller; a normal export never includes this file.

export const PROBE_KEYS = ['a', 'b', 'c'];
export const PROBE_BUMP = 'probe_bump';
export const PROBE_ARM_REJECT = 'probe_arm_reject';

const PROBE_CELL = 16, PROBE_COLS = 9, PROBE_SYNC = [1, 0, 1, 0, 1, 0, 1];
function probePatch(canvas, counters) {
  const ctx = canvas.getContext?.('2d');
  if (!ctx) return;
  const bits = [];
  for (const key of PROBE_KEYS) for (let i = 0; i < 16; i++) bits.push(Math.floor(counters[key] / 2 ** i) % 2);
  while (bits.length < 64) bits.push(0);
  bits.push(bits.reduce((x, y) => x + y, 0) % 2, ...PROBE_SYNC);
  bits.forEach((bit, i) => {
    ctx.fillStyle = bit ? '#ffffff' : '#000000';
    ctx.fillRect((i % PROBE_COLS) * PROBE_CELL, Math.floor(i / PROBE_COLS) * PROBE_CELL, PROBE_CELL, PROBE_CELL);
  });
}

const probeIsKey = (k) => PROBE_KEYS.includes(k);
const probeCountersOf = (data) => ({ a: Number(data?.a ?? 0), b: Number(data?.b ?? 0), c: Number(data?.c ?? 0) });

/**
 * @param {import('./probe.d.mts').RuntimeFactory} factory the real `createDesignedRuntime`
 * @param {import('./probe.d.mts').RuntimeInjection} injection `{ mount, documentHash }`
 * @param {import('./probe.d.mts').Document} probeDocument the checkpoint-probe document (document.json)
 * @returns {import('./probe.d.mts').CheckpointProbe}
 */
export function createCheckpointProbe(factory, injection, probeDocument) {
  const inner = factory(probeDocument, injection);
  // Read-only clock evidence for edge 1. This fixture is never bundled into normal exports.
  // Forward every native textContent write and every serverNow result unchanged. Capturing
  // the timestamp used by the paint (not the later observation request) permits an exact
  // displayed-unit assertion without adding a timing tolerance or changing frame pacing.
  const clock = probeDocument.elements.find(element => element.kind === 'clock');
  const clockNode = clock && [...(injection.mount?.querySelectorAll('[data-designed-id]') ?? [])]
    .find(node => node.dataset.designedId === clock.id);
  let paintTs, clockObservation;
  if (clockNode) {
    const text = Object.getOwnPropertyDescriptor(Node.prototype, 'textContent');
    Object.defineProperty(clockNode, 'textContent', {
      configurable: true,
      get() { return text.get.call(this); },
      set(value) {
        text.set.call(this, value);
        if (paintTs) clockObservation = { text: text.get.call(this), paintTs: structuredClone(paintTs) };
      },
    });
  }
  const observedInput = input => {
    if (!clockNode || !input.v_noplayout) return input;
    const context = input.v_noplayout;
    return { ...input, v_noplayout: { ...context, serverNow: () => {
      paintTs = context.serverNow(); return paintTs;
    } } };
  };
  let counters = { a: 0, b: 0, c: 0 };
  const latches = new Map();
  let rejectRemaining = 0, resolved = 0, rejectArmed = false;
  let canvas;
  const draw = () => { if (canvas) probePatch(canvas, counters); };
  const hooks = {
    release(key) { for (const fire of latches.get(key) ?? []) fire(); latches.delete(key); },
    rejectNextRestore(times = 1) { rejectRemaining += times; },
    get counters() { return { ...counters }; },
    get held() { return new Set(latches.keys()); },
    get resolved() { return resolved; },
  };
  const timed = (input) => (input.v_noplayout ? { v_noplayout: input.v_noplayout } : {});
  const protocolInput = (method, input) => {
    globalThis.__noplayoutProtocolTest?.recordInput(method, input);
    return observedInput(input);
  };
  const graphic = {
    async load(input) {
      const outcome = await inner.load(protocolInput('load', input));
      counters = probeCountersOf(input.data);
      if (injection.mount && typeof injection.mount.ownerDocument?.createElement === 'function') {
        canvas = injection.mount.ownerDocument.createElement('canvas');
        canvas.width = PROBE_COLS * PROBE_CELL; canvas.height = 8 * PROBE_CELL;
        canvas.style.position = 'absolute'; canvas.style.left = '0'; canvas.style.top = '0';
        injection.mount.appendChild(canvas);
      }
      draw();
      return outcome;
    },
    playAction: (input) => inner.playAction(protocolInput('playAction', input)),
    stopAction: (input) => inner.stopAction(protocolInput('stopAction', input)),
    updateAction: (input) => inner.updateAction(protocolInput('updateAction', input)),
    async dispose(input) { for (const key of [...latches.keys()]) hooks.release(key); canvas?.remove(); return inner.dispose(input); },
    customAction(input) {
      input = protocolInput('customAction', input);
      if (input.id === 'probe_observe_protocol' && globalThis.__noplayoutProtocolTest) {
        return Promise.resolve({ statusCode: 200, result: globalThis.__noplayoutProtocolTest.read(input.v_noplayout.serverNow(), input.v_noplayout.serverNow()) });
      }
      if (input.id === 'probe_block' && globalThis.__noplayoutProtocolTest) {
        // Only this explicit test package stalls, below the unchanged 500 ms detector.
        // A replay never repeats the test-induced page-main-thread throttle.
        if (!input.v_noplayout.replay) {
          const until = performance.now() + 150;
          while (performance.now() < until) { /* real page-main-thread throttle */ }
        }
        return Promise.resolve({ statusCode: 200 });
      }
      if (input.id === 'probe_observe_clock') {
        return Promise.resolve(clockObservation
          ? { statusCode: 200, result: { ...structuredClone(clockObservation), fontStatus: clockNode.ownerDocument.fonts.status } }
          : { statusCode: 422, statusMessage: 'probe: no clock paint observed' });
      }
      if (input.id === PROBE_BUMP) {
        const payload = input.payload;
        if (!payload || !probeIsKey(payload.key)) return Promise.resolve({ statusCode: 422, statusMessage: 'probe_bump needs key a|b|c' });
        const key = payload.key;
        counters = { ...counters, [key]: counters[key] + 1 };
        // The effect lands now, at the action's own timestamp; only the RESULT is held.
        const applied = inner.updateAction({ data: { [key]: counters[key] }, skipAnimation: true, ...timed(input) });
        draw();
        if (payload.holdMs !== undefined && Number.isFinite(payload.holdMs) && payload.holdMs > 0) {
          const ms = payload.holdMs;
          return applied.then((outcome) => new Promise((resolve) => { setTimeout(() => { resolved++; resolve(outcome); }, ms); }));
        }
        if (!payload.hold) return applied.then((outcome) => { resolved++; return outcome; });
        return new Promise((resolve) => {
          const fire = () => { resolved++; resolve({ statusCode: 200 }); };
          latches.set(key, [...(latches.get(key) ?? []), fire]);
        });
      }
      if (input.id === PROBE_ARM_REJECT) {
        rejectArmed = true;
        return Promise.resolve({ statusCode: 200 });
      }
      if (input.id === 'v_noplayout_checkpoint') {
        // The test wrapper, not the runtime/document, owns the injection marker. Capture it
        // synchronously at the same boundary as the inner state (before either promise settles).
        const armed = rejectArmed;
        return inner.customAction(input).then((outcome) => armed
          ? { ...outcome, result: { ...outcome.result, probeReject: true } } : outcome);
      }
      if (input.id === 'v_noplayout_restore') {
        const payload = input.payload;
        if (rejectRemaining > 0) { rejectRemaining--; return Promise.resolve({ statusCode: 500, statusMessage: 'probe: restore rejected by test hook' }); }
        if (payload?.state?.probeReject === true) return Promise.resolve({ statusCode: 500, statusMessage: 'probe: restore rejected (test marker)' });
        return inner.customAction(input).then((outcome) => {
          if (outcome && outcome.statusCode >= 200 && outcome.statusCode < 300) { counters = probeCountersOf(payload?.state?.data); draw(); }
          return outcome;
        });
      }
      return inner.customAction(input);
    },
  };
  return { graphic, hooks };
}
