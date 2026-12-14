// @vitest-environment happy-dom
// PLAN §2.13.6 load-frontier edge test 3 / ADR 0149 §8: the checkpoint-probe latch test against the
// REAL HostRuntime and the REAL Designed runtime (fixtures/designed/checkpoint-probe is a wrapper,
// not a fork). Scaffolding here is only what an engine would do: dispatch Actions, send one
// Checkpoint request, and hand a fresh page the Snapshot the engine would build from the page's
// own CheckpointResult plus the journal tail after it.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { HostRuntime, type RuntimeAdapters } from '../runtime';
import type { Action, HostUp, Snapshot, Timestamp } from '../protocol';
import { createDesignedRuntime } from '../../designed/runtime';
import { createCheckpointProbe, PROBE_BUMP, type CheckpointProbe, type ProbeKey } from '../../../fixtures/designed/checkpoint-probe/probe.mjs';
import probeDocument from '../../../fixtures/designed/checkpoint-probe/document.json';
import type { Document } from '../../shared/designed';

const hash = 'c'.repeat(64);
const ts = (ms: number): Timestamp => ({ utcUs: 1_000_000 + ms * 1000, mono: { run: 'run', us: ms * 1000 } });
const format = { resolution: { width: 1920, height: 1080 }, frameRate: 60000 / 1001 };
const action = (seq: number, method: Action['method'], params: Record<string, unknown>, atMs = seq * 1000): Action =>
  ({ type: 'Action', revision: seq, seq, ts: ts(atMs), instanceId: 'probe', generation: 1, method, params });
const load = (seq = 1) => action(seq, 'load', { graphicUrl: '/library/probe/checkpoint-probe.ograf.json', data: {}, renderCharacteristics: format, layer: 1 }, 0);
const bump = (seq: number, key: ProbeKey, hold = false) => action(seq, 'customAction', { id: PROBE_BUMP, payload: { key, hold } });
const flush = async () => { for (let i = 0; i < 40; i++) await Promise.resolve(); };

function page(options: { rejectRestores?: number } = {}) {
  const sent: HostUp[] = [];
  const probes: CheckpointProbe[] = [];
  const create = vi.fn<RuntimeAdapters['create']>(async () => {
    const mount = document.createElement('div'); document.body.appendChild(mount);
    const probe = createCheckpointProbe(createDesignedRuntime, { documentHash: hash, mount }, probeDocument as unknown as Document);
    // The failing-restore hook arms only the FIRST graphic this page creates: the engine's resend loads a new one.
    if (options.rejectRestores && probes.length === 0) probe.hooks.rejectNextRestore(options.rejectRestores);
    probes.push(probe);
    return { graphic: probe.graphic, surface: { show: vi.fn(), remove: () => mount.remove() }, manifest: { stepCount: 1, v_noplayout: { recovery: 'checkpoint' } } };
  });
  const host = new HostRuntime({ send: (m) => sent.push(m), create, now: () => performance.now() });
  return { host, sent, probes, probe: () => probes.at(-1)! };
}
const results = (sent: HostUp[]) => sent.filter((m): m is Extract<HostUp, { type: 'CheckpointResult' }> => m.type === 'CheckpointResult');
const deferred = (sent: HostUp[]) => sent.filter((m) => m.type === 'CheckpointDeferred').length;
const state = (m: Extract<HostUp, { type: 'CheckpointResult' }>) => m.state as { data: Record<ProbeKey, number> };

beforeEach(() => vi.useFakeTimers());
afterEach(() => { vi.useRealTimers(); document.body.innerHTML = ''; });

describe('checkpoint-probe: overlapping pair resolving out of order during a checkpoint request', () => {
  it('A/B held → Deferred; release B → still deferred, no cut; release A → cut at frontier n+1 after A; C is the tail; a fresh page applies A, B, C exactly once', async () => {
    const live = page();
    live.host.receive({ type: 'TimeSync', serverNow: ts(0) });
    live.host.receive(load(1)); await flush();
    live.host.receive(bump(2, 'a', true)); live.host.receive(bump(3, 'b', true)); await flush();
    // Effects land at dispatch; only the results are held.
    expect(live.probe().hooks.counters).toEqual({ a: 1, b: 1, c: 0 });
    expect(live.probe().hooks.held).toEqual(new Set(['a', 'b']));

    live.host.receive({ type: 'Checkpoint', instanceId: 'probe', generation: 1 }); await flush();
    expect(deferred(live.sent)).toBeGreaterThanOrEqual(1);
    expect(results(live.sent)).toEqual([]);

    live.probe().hooks.release('b'); await flush();
    expect(live.sent.filter((m) => m.type === 'Result').map((m) => (m as { seq: number }).seq)).toEqual([1, 3]);
    // B resolved first: A (seq 2) is still pending, no cut.
    expect(results(live.sent)).toEqual([]);

    live.host.receive({ type: 'TimeSync', serverNow: ts(5000) });
    live.probe().hooks.release('a'); await flush();
    const [cut] = results(live.sent);
    expect(cut).toBeDefined();
    expect(cut.frontierSeq).toBe(3);
    expect(cut.cutTs.mono.us).toBeGreaterThanOrEqual(ts(5000).mono.us);
    expect(state(cut).data).toEqual({ a: 1, b: 1, c: 0 });
    expect(results(live.sent)).toHaveLength(1);

    live.host.receive(bump(4, 'c')); await flush();
    expect(live.probe().hooks.counters).toEqual({ a: 1, b: 1, c: 1 });
    // No second request, no second cut.
    expect(results(live.sent)).toHaveLength(1);

    // The engine's snapshot for a fresh page: the page's own cut, then the journal tail after it.
    const snapshot: Snapshot = { type: 'Snapshot', revision: 1, lastSeq: 4, serverNow: ts(6000), flags: [], layers: [{
      layer: 1, instanceId: 'probe', generation: 1, graphicUrl: load().params.graphicUrl as string, dataAtLoad: {}, renderCharacteristics: format, loadTs: ts(0),
      journal: [{ seq: 4, ts: ts(4000), method: 'customAction', params: bump(4, 'c').params }],
      checkpoint: { state: cut.state, frontierSeq: cut.frontierSeq, cutTs: cut.cutTs },
    }] };
    const fresh = page();
    await fresh.host.receive(snapshot); await flush();
    expect(fresh.sent.at(-1)).toEqual({ type: 'Synced', seq: 4 });
    // A and B from the state, C from the tail, each once; only C was executed on the fresh page.
    expect(fresh.probe().hooks.counters).toEqual({ a: 1, b: 1, c: 1 });
    expect(fresh.probe().hooks.resolved).toBe(1);
    // The fresh page's own cut agrees with the live page's state at the same point.
    fresh.host.receive({ type: 'Checkpoint', instanceId: 'probe', generation: 1 }); await flush();
    expect(results(fresh.sent).at(-1)?.frontierSeq).toBe(4);
    expect(state(results(fresh.sent).at(-1)!).data).toEqual({ a: 1, b: 1, c: 1 });
  });

  it('test-only rejection marker survives a cut without changing the document data contract', async () => {
    const live = page();
    live.host.receive({ type: 'TimeSync', serverNow: ts(0) });
    live.host.receive(load(1)); await flush();
    live.host.receive({ ...bump(2, 'a'), params: { id: 'probe_arm_reject', payload: {} } }); await flush();
    live.host.receive({ type: 'Checkpoint', instanceId: 'probe', generation: 1 }); await flush();
    const cut = results(live.sent).at(-1)!;
    expect(cut).toBeDefined();
    expect(state(cut).data).toEqual({ a: 0, b: 0, c: 0 });
    expect(cut.state).toHaveProperty('probeReject', true);
  });

  it('variant: C dispatched while A is still held → no cut until A, B and C all resolved, frontier n+2, empty tail', async () => {
    const live = page();
    live.host.receive({ type: 'TimeSync', serverNow: ts(0) });
    live.host.receive(load(1)); await flush();
    live.host.receive(bump(2, 'a', true)); live.host.receive(bump(3, 'b', true)); await flush();
    live.host.receive({ type: 'Checkpoint', instanceId: 'probe', generation: 1 }); await flush();
    live.probe().hooks.release('b');
    live.host.receive(bump(4, 'c', true)); await flush();
    expect(results(live.sent)).toEqual([]);
    live.probe().hooks.release('c'); await flush();
    // A still pending.
    expect(results(live.sent)).toEqual([]);
    live.probe().hooks.release('a'); await flush();
    const [cut] = results(live.sent);
    expect(cut.frontierSeq).toBe(4);
    expect(state(cut).data).toEqual({ a: 1, b: 1, c: 1 });
    expect(results(live.sent)).toHaveLength(1);
    // Nothing after the frontier: a fresh page restores the state and has nothing to replay.
    const fresh = page();
    await fresh.host.receive({ type: 'Snapshot', revision: 1, lastSeq: 4, serverNow: ts(6000), flags: [], layers: [{
      layer: 1, instanceId: 'probe', generation: 1, graphicUrl: load().params.graphicUrl as string, dataAtLoad: {}, renderCharacteristics: format, loadTs: ts(0),
      journal: [], checkpoint: { state: cut.state, frontierSeq: 4, cutTs: cut.cutTs },
    }] }); await flush();
    expect(fresh.sent.at(-1)).toEqual({ type: 'Synced', seq: 4 });
    expect(fresh.probe().hooks.counters).toEqual({ a: 1, b: 1, c: 1 });
    expect(fresh.probe().hooks.resolved).toBe(0);
  });

  it('no stored cut ever names a frontier at or above an unresolved call; a rejected restore is reported structurally and the older cut then restores', async () => {
    const live = page();
    live.host.receive({ type: 'TimeSync', serverNow: ts(0) });
    live.host.receive(load(1)); await flush();
    live.host.receive(bump(2, 'a')); await flush();
    live.host.receive({ type: 'Checkpoint', instanceId: 'probe', generation: 1 }); await flush();
    const [older] = results(live.sent);
    expect(older.frontierSeq).toBe(2);
    live.host.receive(bump(3, 'b', true)); await flush();
    live.host.receive({ type: 'Checkpoint', instanceId: 'probe', generation: 1 }); await flush();
    // Held B: deferred, not cut at 2 again nor at 3.
    expect(results(live.sent)).toHaveLength(1);
    live.probe().hooks.release('b'); await flush();
    const newer = results(live.sent)[1];
    expect(newer.frontierSeq).toBe(3);
    for (const r of results(live.sent)) expect(r.frontierSeq).toBeLessThanOrEqual(3);

    // A fresh page whose graphic rejects the newest cut (the failing-restore hook): structured refusal naming
    // exactly that cut, then the engine's resend with the older cut (and the tail after it) restores and syncs.
    const fresh = page({ rejectRestores: 1 });
    const layer = { layer: 1, instanceId: 'probe', generation: 1, graphicUrl: load().params.graphicUrl as string, dataAtLoad: {}, renderCharacteristics: format, loadTs: ts(0) };
    await fresh.host.receive({ type: 'Snapshot', revision: 1, lastSeq: 3, serverNow: ts(6000), flags: [], layers: [{ ...layer, journal: [], checkpoint: { state: newer.state, frontierSeq: 3, cutTs: newer.cutTs } }] });
    await flush();
    expect(fresh.sent.filter((m) => m.type === 'CheckpointRefused')).toEqual([{ type: 'CheckpointRefused', instanceId: 'probe', generation: 1, frontierSeq: 3, reasonCode: 'restore_refused' }]);
    expect(fresh.sent.some((m) => m.type === 'Synced')).toBe(false);
    await fresh.host.receive({ type: 'Snapshot', revision: 1, lastSeq: 3, serverNow: ts(6000), flags: [], layers: [{ ...layer,
      journal: [{ seq: 3, ts: ts(3000), method: 'customAction', params: bump(3, 'b').params }], checkpoint: { state: older.state, frontierSeq: 2, cutTs: older.cutTs } }] });
    await flush();
    expect(fresh.sent.at(-1)).toEqual({ type: 'Synced', seq: 3 });
    expect(fresh.probe().hooks.counters).toEqual({ a: 1, b: 1, c: 0 });
  });

  it('a timed-out held call (504 Result) is still not quiescent: deferred until it settles, then one cut including its effect', async () => {
    const live = page();
    live.host.receive({ type: 'TimeSync', serverNow: ts(0) });
    live.host.receive(load(1)); await flush();
    live.host.receive(bump(2, 'a', true)); await flush();
    await vi.advanceTimersByTimeAsync(5000);
    expect(live.sent).toContainEqual(expect.objectContaining({ type: 'Result', seq: 2, statusCode: 504 }));
    live.host.receive({ type: 'Checkpoint', instanceId: 'probe', generation: 1 }); await flush();
    expect(live.sent.at(-1)).toEqual({ type: 'CheckpointDeferred', instanceId: 'probe' });
    expect(results(live.sent)).toEqual([]);
    live.probe().hooks.release('a'); await flush();
    const [cut] = results(live.sent);
    expect(cut.frontierSeq).toBe(2);
    expect(state(cut).data).toEqual({ a: 1, b: 0, c: 0 });
    expect(results(live.sent)).toHaveLength(1);
  });
});
