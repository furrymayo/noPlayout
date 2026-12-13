// noPlayout checkpoint probe (PLAN §2.13.6 load-frontier edge test 3; ADR 0144 §11; ADR 0149 §8).
//
// A TEST-ONLY wrapper over the real Designed runtime (no runtime fork): the probe's effect
// counters are the document's Number fields `a`, `b`, `c`, so they ride in the ordinary Designed
// checkpoint state and are restored by the ordinary `v_noplayout_restore`. The wrapper adds
// exactly three things a deterministic exactly-once test needs:
//
//   - `probe_bump { key, hold? }`: increments the counter for `key` synchronously at the action's
//     own timestamp (one `updateAction` on the inner runtime), draws the counters as a pixel patch,
//     and, when `hold` is set, keeps the call's promise unresolved until `hooks.release(key)`.
//     A held call is the "latch": the host must defer any checkpoint while it is pending, so no
//     stored cut can carry an effect whose action is not inside its frontier.
//   - `hooks.rejectNextRestore(n)`: the next n `v_noplayout_restore` calls answer 500 (the
//     failing-restore hook of PLAN §2.13.6 test 2), without touching the inner runtime.
//   - A patch drawn on an overlay canvas when a 2D context exists (CEF; happy-dom has none):
//     recovery-probe geometry (9 × 8 cells of 16 px), bits 0–15 a, 16–31 b, 32–47 c, 48–63 zero,
//     64 even parity, 65–71 sync 1010101.
//
// Hooks are returned to the caller (tests) and, for a real page, attached to
// `globalThis.__noplayoutCheckpointProbe`; a normal export never includes this file.

import type { Data, Document } from '../../../web/shared/designed';
import type { CustomActionInput, DesignedRuntime, RestorePayload, RuntimeFactory, RuntimeInjection, TimedInput } from '../../../web/designed/runtime-contract';
import probeDocument from './document.json';

// Derived from the frozen contract so this file resolves without web/node_modules on its path.
type ReturnPayload = Awaited<ReturnType<DesignedRuntime['stopAction']>>;

export const PROBE_KEYS = ['a', 'b', 'c'] as const;
export type ProbeKey = (typeof PROBE_KEYS)[number];
export const PROBE_BUMP = 'probe_bump';
export interface BumpPayload { key: ProbeKey; hold?: boolean }

export interface ProbeHooks {
  /** Resolve every held `probe_bump` for `key`, in dispatch order. */
  release(key: ProbeKey): void;
  /** Answer the next `times` restore calls with 500 (default 1). */
  rejectNextRestore(times?: number): void;
  /** Effects applied by THIS page's inner runtime since load/restore: the exactly-once evidence. */
  readonly counters: Readonly<Record<ProbeKey, number>>;
  /** Keys with at least one held call still pending. */
  readonly held: ReadonlySet<ProbeKey>;
  /** Number of `probe_bump` calls that have resolved, held or not. */
  readonly resolved: number;
}
export interface CheckpointProbe { graphic: DesignedRuntime; hooks: ProbeHooks }

const CELL = 16, COLS = 9, SYNC = [1, 0, 1, 0, 1, 0, 1];
function patch(canvas: HTMLCanvasElement, counters: Record<ProbeKey, number>): void {
  const ctx = canvas.getContext?.('2d');
  if (!ctx) return;
  const bits: number[] = [];
  for (const key of PROBE_KEYS) for (let i = 0; i < 16; i++) bits.push(Math.floor(counters[key] / 2 ** i) % 2);
  while (bits.length < 64) bits.push(0);
  bits.push(bits.reduce((x, y) => x + y, 0) % 2, ...SYNC);
  bits.forEach((bit, i) => {
    ctx.fillStyle = bit ? '#ffffff' : '#000000';
    ctx.fillRect((i % COLS) * CELL, Math.floor(i / COLS) * CELL, CELL, CELL);
  });
}

const isKey = (k: unknown): k is ProbeKey => (PROBE_KEYS as readonly unknown[]).includes(k);
const countersOf = (data: Data | undefined): Record<ProbeKey, number> => ({
  a: Number(data?.a ?? 0), b: Number(data?.b ?? 0), c: Number(data?.c ?? 0),
});

/** The probe document (frozen fixture bytes). */
export const document = probeDocument as unknown as Document;

export function createCheckpointProbe(factory: RuntimeFactory, injection: RuntimeInjection): CheckpointProbe {
  const inner = factory(document, injection);
  let counters: Record<ProbeKey, number> = { a: 0, b: 0, c: 0 };
  const latches = new Map<ProbeKey, Array<() => void>>();
  let rejectRemaining = 0, resolved = 0;
  let canvas: HTMLCanvasElement | undefined;
  const draw = () => { if (canvas) patch(canvas, counters); };
  const hooks: ProbeHooks = {
    release(key) { for (const fire of latches.get(key) ?? []) fire(); latches.delete(key); },
    rejectNextRestore(times = 1) { rejectRemaining += times; },
    get counters() { return { ...counters }; },
    get held() { return new Set(latches.keys()); },
    get resolved() { return resolved; },
  };
  const graphic: DesignedRuntime = {
    async load(input) {
      const outcome = await inner.load(input);
      counters = countersOf(input.data as Data | undefined);
      if (injection.mount && typeof injection.mount.ownerDocument?.createElement === 'function') {
        canvas = injection.mount.ownerDocument.createElement('canvas');
        canvas.width = COLS * CELL; canvas.height = 8 * CELL;
        canvas.style.position = 'absolute'; canvas.style.left = '0'; canvas.style.top = '0';
        injection.mount.appendChild(canvas);
      }
      draw();
      return outcome;
    },
    playAction: (input) => inner.playAction(input),
    stopAction: (input) => inner.stopAction(input),
    updateAction: (input) => inner.updateAction(input),
    async dispose(input) { for (const key of [...latches.keys()]) hooks.release(key); canvas?.remove(); return inner.dispose(input); },
    customAction(input: CustomActionInput): Promise<ReturnPayload> {
      if (input.id === PROBE_BUMP) {
        const payload = input.payload as Partial<BumpPayload> | undefined;
        if (!payload || !isKey(payload.key)) return Promise.resolve({ statusCode: 422, statusMessage: 'probe_bump needs key a|b|c' });
        const key = payload.key;
        counters = { ...counters, [key]: counters[key] + 1 };
        // The effect lands now, at the action's own timestamp; only the RESULT is held.
        const applied = inner.updateAction({ data: { [key]: counters[key] }, skipAnimation: true, ...(input.v_noplayout ? { v_noplayout: input.v_noplayout } : {}) } as Parameters<DesignedRuntime['updateAction']>[0]);
        draw();
        if (!payload.hold) return applied.then((outcome) => { resolved++; return outcome; });
        return new Promise<ReturnPayload>((resolve) => {
          const fire = () => { resolved++; resolve({ statusCode: 200 }); };
          latches.set(key, [...(latches.get(key) ?? []), fire]);
        });
      }
      if (input.id === 'v_noplayout_restore') {
        if (rejectRemaining > 0) { rejectRemaining--; return Promise.resolve({ statusCode: 500, statusMessage: 'probe: restore rejected by test hook' }); }
        const payload = input.payload as RestorePayload | undefined;
        return (inner.customAction(input as CustomActionInput & TimedInput) as Promise<ReturnPayload>).then((outcome) => {
          if (outcome && outcome.statusCode >= 200 && outcome.statusCode < 300) { counters = countersOf(payload?.state?.data); draw(); }
          return outcome;
        });
      }
      return inner.customAction(input as CustomActionInput & TimedInput) as Promise<ReturnPayload>;
    },
  } as DesignedRuntime;
  return { graphic, hooks };
}
