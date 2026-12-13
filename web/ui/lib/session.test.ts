// @vitest-environment happy-dom
// Session + actual HTTP client/store with controlled completion order. Derived from P12–P14.
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { call, configureApi, resetApi } from './api.ts';
import { REFETCH_RETRY_MS, startSession } from './session.svelte.ts';
import { resetStore, store } from './store.svelte.ts';
import type { EventFrame, PlayoutSnapshot } from './types.ts';
import type { SocketLike } from './events.ts';
vi.mock('./app.ts', () => ({ engineStatus: async () => ({ mode: 'spawned', port: 8686, token: null, error: null, health: null }) }));
const epoch = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', nextEpoch = 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';
const snap = (rev: number, step = 0): PlayoutSnapshot => ({ rev, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 'show', name: 'Original', revision: 1 }, selected: null, tally: [], channels: { '1': { renderer: 'active', onAir: [{ takeSeq: 1, layer: 1, instanceId: 'instance', generation: 1, label: '10 Scorebug', graphicName: 'Scorebug', itemId: 'a', takeId: 10, phase: 'loaded', step, stepCount: 2, atEnd: step === 1, journalLen: 3 }] } }, pending: {}, autosave: { state: 'saved' } });
const doc = (name = 'Original') => ({ schemaVersion: 2, variables: [], id: 'show', name, groups: [], items: [], dataSources: [], takeIdKeys: [] });
const status = { harnessMode: false, loadedFrom: 'settings', rejected: [], migrated: null, newerVersionHeld: false, degraded: [], warnings: [] };
const settings = (rev: number) => ({ document: { channels: [] }, rev, status });
const settle = async () => { for (let i = 0; i < 30; i++) await Promise.resolve(); };
const response = (body: unknown) => new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json' } });
let sockets: FakeSocket[];
class FakeSocket implements SocketLike {
  onopen: SocketLike['onopen'] = null; onmessage: SocketLike['onmessage'] = null;
  onclose: SocketLike['onclose'] = null; onerror: SocketLike['onerror'] = null;
  send = vi.fn(); close = vi.fn();
  constructor(readonly url: string) { sockets.push(this); }
  frame(rev: number, kind: EventFrame['kind'], payload: unknown, process = epoch) {
    this.onmessage?.({ data: JSON.stringify({ rev, epoch: process, kind, payload }) });
  }
}
let stop: (() => void) | undefined;
beforeEach(() => { vi.useFakeTimers(); resetStore(); resetApi(); sockets = []; vi.stubGlobal('WebSocket', FakeSocket); });
afterEach(() => { stop?.(); stop = undefined; vi.unstubAllGlobals(); vi.useRealTimers(); resetApi(); resetStore(); });
async function begin(handle?: (path: string) => Promise<Response>) {
  configureApi({ fetch: (async (url) => {
    const path = new URL(String(url)).pathname;
    if (handle) return handle(path);
    return response(path.endsWith('/settings') ? settings(1) : doc());
  }) as typeof fetch });
  stop = startSession(); await settle();
  const ws = sockets.at(-1)!; ws.onopen?.(); ws.frame(1, 'snapshot', snap(1));
  await settle(); return ws;
}
const op = { op: 'nextStep', channel: '1', layer: 1, seq: 3 };
it('P12 unrelated autosave does not discard a current channel HTTP response', async () => {
  let finish!: (r: Response) => void;
  const ws = await begin(async p => p.endsWith('/playout') ? new Promise<Response>(r => { finish = r; }) : response(p.endsWith('/settings') ? settings(1) : doc()));
  ws.frame(2, 'playout', op); await settle();
  ws.frame(3, 'autosave', { state: 'saved' });
  finish(response(snap(2, 1))); await settle();
  expect(store.playout?.channels['1']?.onAir[0]?.step).toBe(1);
  expect(store.lastRev).toBe(3);
});
it('P13 bursts coalesce and keep retrying a response below the slice requirement', async () => {
  let reads = 0, finish!: (r: Response) => void;
  const ws = await begin(async p => {
    if (!p.endsWith('/playout')) return response(p.endsWith('/settings') ? settings(1) : doc());
    reads++; return reads === 1 ? new Promise<Response>(r => { finish = r; }) : response(snap(reads === 2 ? 3 : 4, 1));
  });
  for (const rev of [2, 3, 4]) ws.frame(rev, 'playout', op);
  await settle(); expect(reads).toBe(1);
  finish(response(snap(2))); await settle(); expect(reads).toBe(2);
  await vi.advanceTimersByTimeAsync(REFETCH_RETRY_MS);
  expect(reads).toBe(3); expect(store.playout?.rev).toBe(4);
});
it('P14 later channels frame commits the renderer result after the interim GET', async () => {
  const ws = await begin(async p => response(p.endsWith('/playout') ? snap(2) : p.endsWith('/settings') ? settings(1) : doc()));
  ws.frame(2, 'playout', op); await settle();
  expect(store.playout?.channels['1']?.onAir[0]?.step).toBe(0);
  ws.frame(3, 'channels', { channels: snap(3, 1).channels });
  expect(store.playout?.channels['1']?.onAir[0]?.step).toBe(1);
});
it('new epoch drops old in-flight HTTP and accepts lower settings and document revisions', async () => {
  let finish!: (r: Response) => void;
  const ws = await begin(async p => p.endsWith('/playout') ? new Promise<Response>(r => { finish = r; }) : response(p.endsWith('/settings') ? settings(1) : doc()));
  ws.frame(100, 'playout', op); await settle();
  ws.frame(1, 'snapshot', snap(1), nextEpoch); await settle();
  finish(response(snap(100, 1))); await settle();
  expect(store.epoch).toBe(nextEpoch);
  expect(store.playout?.rev).toBe(1);
  expect(store.playout?.channels['1']?.onAir[0]?.step).toBe(0);
  expect(store.settings.rev).toBe(1);
  expect(store.documentRevision).toBe(1);
});
it('rundown read crossing another document change is retried and names stay consistent', async () => {
  let reads = 0, finish!: (r: Response) => void;
  const ws = await begin(async p => {
    if (p.endsWith('/settings')) return response(settings(1));
    reads++; return reads === 2 ? new Promise<Response>(r => { finish = r; }) : response(doc(reads > 2 ? 'Newest' : 'Original'));
  });
  const change = (revision: number) => ({ revision, kind: 'edit', affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [] });
  ws.frame(2, 'show', change(2)); await settle();
  ws.frame(3, 'show', change(3));
  finish(response(doc('Old'))); await settle();
  expect(store.document?.name).toBe('Newest');
  expect(store.playout?.show.name).toBe('Newest');
  expect(store.documentRevision).toBe(3);
});
it('settings invalidation retries failures and too-old revisions without another event', async () => {
  let reads = 0;
  const ws = await begin(async p => {
    if (!p.endsWith('/settings')) return response(doc());
    reads++;
    if (reads === 2) throw new Error('synthetic network failure');
    return response(settings(reads < 4 ? 1 : 9));
  });
  ws.frame(2, 'settings', { rev: 9, status }); await settle();
  await vi.advanceTimersByTimeAsync(REFETCH_RETRY_MS * 2);
  expect(store.settings.rev).toBe(9);
});
it('readiness is the event upgrade/state, never a successful GET health or IPC poll', async () => {
  const ws = await begin();
  expect(store.engine.state).toBe('running');
  await vi.advanceTimersByTimeAsync(1000);
  expect(store.engine.state).toBe('running');
  ws.onclose?.(); await vi.advanceTimersByTimeAsync(1000);
  const retry = sockets.at(-1)!; retry.onclose?.();
  expect(store.link).toBe('connecting');
  expect(store.engine.state).toBe('unreachable');
});
it('all request types reject late responses across an epoch, before callers see edit results', async () => {
  await begin();
  let finish!: (r: Response) => void;
  configureApi({ fetch: (async () => new Promise<Response>(r => { finish = r; })) as typeof fetch });
  const request = call('rundownEdit', { body: { op: 'renameShow', name: 'Old' } });
  const rejected = expect(request).rejects.toMatchObject({ kind: 'stale' });
  store.generation++;
  finish(response({ revision: 100 }));
  await rejected;
});
