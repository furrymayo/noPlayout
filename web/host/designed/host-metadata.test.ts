import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { HostRuntime, type Graphic, type RuntimeAdapters } from '../runtime';
import type { Action, HostUp, Snapshot, Timestamp } from '../protocol';

const ts = (us = 0): Timestamp => ({ utcUs: 1000000 + us, mono: { run: 'run', us } });
const format = { resolution: { width: 1920, height: 1080 }, frameRate: 60000 / 1001 };
const action = (seq: number, method: Action['method'], params = {}): Action =>
  ({ type: 'Action', revision: seq, seq, ts: ts(seq * 1000), instanceId: 'i', generation: 1, method, params });
const load = (seq = 1) => action(seq, 'load', { graphicUrl: '/graphics/test/manifest.ograf.json', data: {}, renderCharacteristics: format, layer: 2 });
const flush = async () => { for (let i = 0; i < 30; i++) await Promise.resolve(); };
function setup(customAction: (p: { id: string }) => Promise<{ statusCode: number }> = async () => ({ statusCode: 200 })) {
  const calls: Record<string, unknown>[] = [];
  const graphic: Graphic = {
    load: vi.fn(async () => ({ statusCode: 200 })),
    playAction: vi.fn(async (p: Record<string, unknown>) => { calls.push(p); return { statusCode: 200, currentStep: 0 }; }),
    updateAction: vi.fn(async (p: Record<string, unknown>) => { calls.push(p); return undefined; }),
    stopAction: vi.fn(async (p: Record<string, unknown>) => { calls.push(p); return undefined; }),
    customAction: vi.fn(customAction), dispose: vi.fn(async () => undefined),
  } as unknown as Graphic;
  const sent: HostUp[] = [];
  const create = vi.fn<RuntimeAdapters['create']>(async () => ({ graphic, surface: { show: vi.fn(), remove: vi.fn() }, manifest: { stepCount: 2, v_noplayout: { recovery: 'checkpoint' } } }));
  const host = new HostRuntime({ send: (m) => sent.push(m), create, now: () => performance.now() });
  return { host, calls, sent, create, graphic };
}
beforeEach(() => vi.useFakeTimers()); afterEach(() => vi.useRealTimers());

describe('HostRuntime per-call editor/runtime metadata (ADR 0144 §7)', () => {
  it('copies the ORIGINAL skipAnimation intent into v_noplayout before the stale/replay override', async () => {
    const { host, calls } = setup();
    host.receive({ type: 'TimeSync', serverNow: ts(0) });
    host.receive(load()); host.receive(action(2, 'playAction', { delta: 1 })); host.receive(action(3, 'stopAction', { skipAnimation: true }));
    await flush();
    // Live, fresh: the host adds no skip; intent false/true is reported as sent.
    expect(calls[0]).toMatchObject({ v_noplayout: expect.objectContaining({ replay: false, skipAnimationRequested: false }) });
    expect(calls[0].skipAnimation).toBeUndefined();
    expect(calls[1]).toMatchObject({ skipAnimation: true, v_noplayout: expect.objectContaining({ skipAnimationRequested: true }) });
    // Stale delivery (> 500 ms lag) forces skipAnimation on the call, but the requested intent stays false.
    host.receive({ type: 'TimeSync', serverNow: ts(10_000_000) });
    host.receive(action(4, 'playAction', { goto: 0 })); await flush();
    expect(calls[2]).toMatchObject({ skipAnimation: true, v_noplayout: expect.objectContaining({ replay: false, skipAnimationRequested: false }) });
  });
  it('keeps the original intent through a snapshot replay, which forces skipAnimation on every journal entry', async () => {
    const { host, calls } = setup();
    const snapshot: Snapshot = { type: 'Snapshot', revision: 3, lastSeq: 3, serverNow: ts(9_000_000), flags: [], layers: [{
      layer: 2, instanceId: 'i', generation: 1, graphicUrl: '/graphics/test/manifest.ograf.json', dataAtLoad: {}, renderCharacteristics: format, loadTs: ts(1000),
      journal: [{ seq: 2, ts: ts(2000), method: 'playAction', params: { delta: 1 } }, { seq: 3, ts: ts(3000), method: 'updateAction', params: { data: { a: 1 }, skipAnimation: true } }],
    }] };
    await host.receive(snapshot); await flush();
    expect(calls[0]).toMatchObject({ skipAnimation: true, v_noplayout: expect.objectContaining({ ts: ts(2000), replay: true, skipAnimationRequested: false }) });
    expect(calls[1]).toMatchObject({ skipAnimation: true, v_noplayout: expect.objectContaining({ ts: ts(3000), replay: true, skipAnimationRequested: true }) });
  });
});

describe('HostRuntime checkpoint refusal (ADR 0149 §5)', () => {
  const snapshotWith = (checkpoint: { state: unknown; frontierSeq: number; cutTs: Timestamp }): Snapshot => ({
    type: 'Snapshot', revision: 3, lastSeq: 4, serverNow: ts(9_000_000), flags: [], layers: [{
      layer: 2, instanceId: 'i', generation: 1, graphicUrl: '/graphics/test/manifest.ograf.json', dataAtLoad: {}, renderCharacteristics: format, loadTs: ts(1000),
      journal: [{ seq: 4, ts: ts(4000), method: 'playAction', params: {} }], checkpoint,
    }],
  });
  it('reports a restore the graphic refused as a structured CheckpointRefused naming exactly the fed cut, then the diagnostic PageError, and stays unsynced', async () => {
    const { host, sent, calls } = setup(async (p) => ({ statusCode: p.id === 'v_noplayout_restore' ? 500 : 200 }));
    await host.receive(snapshotWith({ state: { v: 1 }, frontierSeq: 3, cutTs: ts(3000) })); await flush();
    expect(sent.at(-2)).toEqual({ type: 'CheckpointRefused', instanceId: 'i', generation: 1, frontierSeq: 3, reasonCode: 'restore_refused' });
    expect(sent.at(-1)).toMatchObject({ type: 'PageError', text: expect.stringContaining('restore_refused') });
    expect(sent.some((m) => m.type === 'Synced')).toBe(false);
    expect(calls).toEqual([]);
  });
  it('refuses a cut whose frontier is not ahead of the fed journal with reasonCode invalid_frontier, without calling the graphic', async () => {
    const { host, sent, graphic } = setup();
    await host.receive(snapshotWith({ state: {}, frontierSeq: 4, cutTs: ts(4000) })); await flush();
    expect(sent.at(-2)).toEqual({ type: 'CheckpointRefused', instanceId: 'i', generation: 1, frontierSeq: 4, reasonCode: 'invalid_frontier' });
    expect(graphic.customAction).not.toHaveBeenCalled();
  });
});
