// @vitest-environment happy-dom
// D14/D15 and merged U0 contracts: drive real session, HTTP client and monitor mounts.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { call, configureApi, resetApi } from './api.ts';
import { startSession, linkInfo } from './session.svelte.ts';
import { resetStore, store } from './store.svelte.ts';
import type { EngineStatus, Settings } from './types.ts';
import Monitors from '../playout/monitors/Monitors.svelte';
import Other from '../settings/Other.svelte';
import TopBar from '../shell/TopBar.svelte';
import { shell as W } from '../wording/shell.ts';
const mock = vi.hoisted(() => ({ status: {} as EngineStatus }));
vi.mock('./app.ts', () => ({ engineStatus: async () => mock.status, copyText: vi.fn(), revealPath: vi.fn() }));
class Socket {
  onopen: (() => void) | null = null; onclose: (() => void) | null = null;
  onerror: (() => void) | null = null; onmessage: ((e: { data: string }) => void) | null = null;
  close = vi.fn(); send = vi.fn(); binaryType = '';
  constructor(readonly url: string) { sockets.push(this); }
}
let sockets: Socket[], stop: (() => void) | undefined;
let mounts: ReturnType<typeof mount>[];
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
const settle = async () => { for (let i = 0; i < 30; i++) await Promise.resolve(); flushSync(); };
const events = () => sockets.filter(s => s.url.includes('/ws/events'));
beforeEach(() => {
  vi.useFakeTimers(); resetStore(); resetApi(); sockets = []; mounts = []; document.body.innerHTML = '';
  linkInfo.reason = 'ok'; mock.status = { mode: 'spawned', port: 8686, health: null, error: null, token: 'SYNTHETIC_A' };
  vi.stubGlobal('WebSocket', Socket); configureApi({ fetch: vi.fn(async () => json({})) });
});
afterEach(async () => { stop?.(); stop = undefined; for (const m of mounts) await unmount(m); vi.unstubAllGlobals(); vi.useRealTimers(); resetApi(); resetStore(); });
async function live() {
  stop = startSession(); await settle(); const ws = events().at(-1)!; ws.onopen?.();
  ws.onmessage?.({ data: JSON.stringify({ epoch: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', rev: 5, kind: 'snapshot', payload: { rev: 5, show: { id: 's', name: 'S', revision: 1 }, selected: null, tally: [], channels: { '1': { renderer: 'active', onAir: [] } }, pending: {}, autosave: { state: 'saved' } } }) });
  await settle(); return ws;
}
it.each([false, true])('D15 token-only rotation keeps all slices and reconnects events and both monitor sockets (store already updated=%s)', async preUpdate => {
  await live(); store.document = { schemaVersion: 2, variables: [], id: 's', name: 'S', groups: [], items: [], dataSources: [], takeIdKeys: [] };
  mounts.push(mount(Monitors, { target: document.body })); flushSync();
  const generation = store.generation, playout = store.playout, doc = store.document, settings = store.settings;
  const prior = sockets.slice();
  // Remote rotates store.engine.token immediately; the next IPC poll already has that same key.
  if (preUpdate) store.engine.token = 'SYNTHETIC_B';
  mock.status = { ...mock.status, token: 'SYNTHETIC_B' };
  await vi.advanceTimersByTimeAsync(1000); await settle();
  expect(store.generation).toBe(generation); expect(store.playout).toBe(playout); expect(store.document).toBe(doc); expect(store.settings).toBe(settings);
  expect(prior.every(s => s.close.mock.calls.length > 0)).toBe(true);
  expect(events().length).toBe(2); expect(new URL(events().at(-1)!.url).searchParams.get('token') === mock.status.token).toBe(true);
  expect(sockets.filter(s => s.url.includes('/ws/monitor') && new URL(s.url).searchParams.get('token') === mock.status.token)).toHaveLength(2);
});
it('D14 an HTTP 401 maps to tokenRequired and polling does not erase the state', async () => {
  await live(); configureApi({ fetch: vi.fn(async () => json({ title: 'Unauthorized', kind: 'failed' }, 401)) });
  await expect(call('rundownTake')).rejects.toMatchObject({ kind: 'tokenRequired' });
  await vi.advanceTimersByTimeAsync(1000); expect(store.engine.state).toBe('tokenRequired');
  mounts.push(mount(TopBar, { target: document.body })); flushSync();
  expect(document.querySelector('[data-testid="engine-line"]')?.textContent).toBe('Access key changed. Open Settings › Remote to use the new key.');
});
it('D14 probes every third failed upgrade while tokenRequired and detects a later outage', async () => {
  const fetch = vi.fn(async (_url: string | URL | Request, init?: RequestInit) => {
    expect(new Headers(init?.headers).has('x-noplayout-token')).toBe(true); return json({}, 401);
  }); configureApi({ fetch }); stop = startSession(); await settle();
  for (let n = 0; n < 3; n++) { events().at(-1)!.onclose?.(); await vi.advanceTimersByTimeAsync(n < 2 ? 1000 : 0); }
  await settle(); expect(fetch).toHaveBeenCalledTimes(1); expect(store.engine.state).toBe('tokenRequired');
  for (let n = 0; n < 3; n++) { await vi.advanceTimersByTimeAsync(1000); events().at(-1)!.onclose?.(); }
  await settle(); expect(fetch).toHaveBeenCalledTimes(2); expect(store.engine.state).toBe('tokenRequired');
  fetch.mockImplementation(async () => { throw new TypeError('connection refused'); });
  for (let n = 0; n < 3; n++) { await vi.advanceTimersByTimeAsync(1000); events().at(-1)!.onclose?.(); }
  await settle(); expect(fetch).toHaveBeenCalledTimes(3); expect(store.engine.state).toBe('unreachable');
  await vi.advanceTimersByTimeAsync(1000); expect(store.engine.state).toBe('unreachable');
});
it('an HTTP 401 stays tokenRequired through opaque upgrades until HTTP proves an outage', async () => {
  await live();
  const fetch = vi.fn(async () => json({}, 401)); configureApi({ fetch });
  await call('rundownTake').catch(() => null);
  events().at(-1)!.onclose?.(); await vi.advanceTimersByTimeAsync(1000);
  events().at(-1)!.onclose?.(); await settle();
  expect(store.engine.state).toBe('tokenRequired');
});
it('an HTTP unreachable result clears tokenRequired, and an event frame restores running through polling', async () => {
  const ws = await live(); configureApi({ fetch: vi.fn(async () => json({}, 401)) });
  await call('rundownTake').catch(() => null);
  configureApi({ fetch: vi.fn(async () => { throw new TypeError('connection refused'); }) });
  await expect(call('rundownTake')).rejects.toMatchObject({ kind: 'unreachable' });
  expect(store.engine.state).toBe('unreachable');
  ws.onmessage?.({ data: JSON.stringify({ epoch: store.epoch, rev: 6, kind: 'heartbeat', payload: {} }) });
  await settle(); await vi.advanceTimersByTimeAsync(1000);
  expect(store.engine.state).toBe('running');
});
it('attached with an access credential can probe 401 instead of showing attachedNoToken', async () => {
  mock.status = { mode: 'attached', port: 8686, health: null, error: null, token: null };
  store.engine.accessToken = 'SYNTHETIC_ACCESS';
  const fetch = vi.fn(async (_url: string | URL | Request, init?: RequestInit) => {
    expect(new Headers(init?.headers).has('authorization')).toBe(true); return json({}, 401);
  }); configureApi({ fetch }); stop = startSession(); await settle();
  expect(store.engine.state).not.toBe('attachedNoToken');
  for (let n = 0; n < 3; n++) { events().at(-1)!.onclose?.(); await vi.advanceTimersByTimeAsync(n < 2 ? 1000 : 0); }
  await settle(); expect(fetch).toHaveBeenCalledTimes(1); expect(store.engine.state).toBe('tokenRequired');
});
it('merged Mode::Starting takes precedence over stale live slices', async () => {
  await live(); mock.status = { ...mock.status, mode: 'starting' as EngineStatus['mode'] };
  await vi.advanceTimersByTimeAsync(1000); expect(store.engine.state).toBe('starting');
});
it('merged LAN paths:null hides storage rows, then loopback paths shows them', () => {
  store.settings.status = { harnessMode: false, loadedFrom: 'settings', rejected: [], migrated: null, newerVersionHeld: false, degraded: [], warnings: [], paths: null } as unknown as NonNullable<typeof store.settings.status>;
  mounts.push(mount(Other, { target: document.body, props: { section: 'storage', doc: {} as Settings, onedit: () => {} } })); flushSync();
  expect(document.querySelector('.mono')).toBeNull();
  store.settings.status!.paths = { data: 'synthetic-data', shows: '', library: '', logs: '', backups: '' }; flushSync();
  expect(document.querySelector('.mono')?.textContent).toBe('synthetic-data');
  expect(W.ENGINE_STARTING).toBeTruthy();
});

// Adopted from Claude's UI-fix re-review PC1–PC3.
it('PC1 tokenRequired gives way to unreachable when the engine disappears', async () => {
  await live(); configureApi({ fetch: vi.fn(async () => json({ title: 'Unauthorized' }, 401)) });
  await call('rundownTake').catch(() => null);
  mounts.push(mount(TopBar, { target: document.body })); flushSync();
  expect(store.engine.state).toBe('tokenRequired');
  configureApi({ fetch: vi.fn(async () => { throw new TypeError('connection refused'); }) });
  mock.status = { ...mock.status, mode: 'attached', health: null };
  for (let n = 0; n < 30; n++) { events().at(-1)?.onclose?.(); await vi.advanceTimersByTimeAsync(1000); }
  await settle();
  expect(store.engine.state).toBe('unreachable');
  expect(document.querySelector('[data-testid="engine-line"]')?.textContent).toBe(W.ENGINE_NOT_ANSWERING);
});
it('PC2 token rotation racing an epoch change resets once and uses the new credential', async () => {
  const ws = await live(); const generation = store.generation;
  store.engine.token = 'SYNTHETIC_B'; mock.status = { ...mock.status, token: 'SYNTHETIC_B' };
  ws.onclose?.(); await vi.advanceTimersByTimeAsync(1000); await settle();
  const fresh = events().at(-1)!; fresh.onopen?.();
  fresh.onmessage?.({ data: JSON.stringify({ epoch: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb', rev: 1, kind: 'channels', payload: { channels: { '1': { renderer: 'active', onAir: [] } } } }) });
  await settle();
  expect(store.epoch).toBe('bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb');
  expect(store.generation).toBe(generation + 1); expect(store.engine.state).toBe('running');
  expect(new URL(fresh.url).searchParams.get('token') === mock.status.token).toBe(true);
});
it('PC3 attached without either credential never probes or shows access-key-changed', async () => {
  mock.status = { mode: 'attached', port: 8686, health: null, error: null, token: null };
  const fetch = vi.fn(async () => json({ title: 'Unauthorized' }, 401)); configureApi({ fetch });
  stop = startSession(); await settle();
  for (let n = 0; n < 6; n++) { events().at(-1)!.onclose?.(); await vi.advanceTimersByTimeAsync(1000); }
  await settle();
  expect(fetch).not.toHaveBeenCalled();
  await expect(call('settingsGet')).rejects.toMatchObject({ kind: 'tokenRequired' });
  await settle(); mounts.push(mount(TopBar, { target: document.body })); flushSync();
  expect(store.engine.state).toBe('attachedNoToken');
  expect(document.querySelector('[data-testid="engine-line"]')?.textContent).toBe(W.ENGINE_ATTACHED_NO_TOKEN);
});

// Adopted from Claude's pass-2 check, PE1/PE3/PE4.
it.each(['probe', 'HTTP'] as const)('PE1 tokenRequired -> %s outage -> engine back with 401 returns to tokenRequired', async source => {
  const fetch = vi.fn(async () => json({}, 401)); configureApi({ fetch }); stop = startSession(); await settle();
  for (let n = 0; n < 3; n++) { events().at(-1)!.onclose?.(); await vi.advanceTimersByTimeAsync(n < 2 ? 1000 : 0); }
  await settle(); expect(store.engine.state).toBe('tokenRequired');
  fetch.mockImplementation(async () => { throw new TypeError('connection refused'); });
  if (source === 'HTTP') await expect(call('rundownTake')).rejects.toMatchObject({ kind: 'unreachable' });
  else for (let n = 0; n < 3; n++) { await vi.advanceTimersByTimeAsync(1000); events().at(-1)!.onclose?.(); }
  await settle(); expect(store.engine.state).toBe('unreachable');
  fetch.mockImplementation(async () => json({}, 401));
  const before = fetch.mock.calls.length;
  for (let n = 0; n < 3; n++) { await vi.advanceTimersByTimeAsync(1000); events().at(-1)!.onclose?.(); }
  await settle();
  expect(fetch).toHaveBeenCalledTimes(before + 1);
  expect(store.engine.state).toBe('tokenRequired');
});
it('PE3 rundown refetch backs off through a 30 second outage', async () => {
  await live(); const times: number[] = [], start = Date.now();
  configureApi({ fetch: vi.fn(async u => {
    if (new URL(String(u)).pathname.endsWith('/rundown')) times.push(Date.now() - start);
    throw new TypeError('connection refused');
  }) });
  for (let n = 0; n < 30; n++) { events().at(-1)?.onclose?.(); await vi.advanceTimersByTimeAsync(1000); }
  await settle();
  expect(times).toEqual([250, 750, 1750, 3750, 7750, 12750, 17750, 22750, 27750]);
  expect(store.engine.state).toBe('unreachable');
  // Recovery wakes the pending invalidation now and resets its next retry to 250 ms.
  configureApi({ fetch: vi.fn(async u => {
    if (new URL(String(u)).pathname.endsWith('/rundown')) times.push(Date.now() - start);
    return json({}); // still too old: keep the invalidation pending
  }) });
  events().at(-1)!.onopen?.(); await settle();
  expect(times.at(-1)).toBe(30000);
  await vi.advanceTimersByTimeAsync(249); expect(times.at(-1)).toBe(30000);
  await vi.advanceTimersByTimeAsync(1); expect(times.at(-1)).toBe(30250);
});
it.each(['starting', 'none', 'attached'] as const)('PE4 socket failures never override managed %s state', async mode => {
  await live(); mock.status = { ...mock.status, mode, ...(mode === 'attached' ? { token: null } : {}) };
  configureApi({ fetch: vi.fn(async () => { throw new TypeError('connection refused'); }) });
  // Observe the authoritative shell state before sampling socket failures.
  await vi.advanceTimersByTimeAsync(1000);
  const expected = mode === 'none' ? 'stopped' : mode === 'attached' ? 'attachedNoToken' : 'starting';
  const seen: string[] = [];
  events().at(-1)?.onclose?.();
  for (let n = 0; n < 40; n++) {
    await vi.advanceTimersByTimeAsync(250); seen.push(store.engine.state);
    if (n % 4 === 1) events().at(-1)?.onclose?.();
    seen.push(store.engine.state);
  }
  expect(new Set(seen)).toEqual(new Set([expected]));
});
