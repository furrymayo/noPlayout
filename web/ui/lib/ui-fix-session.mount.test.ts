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
  await live(); store.document = { schemaVersion: 1, id: 's', name: 'S', groups: [], items: [], dataSources: [], takeIdKeys: [] };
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
it('D14 three failed upgrades do one authenticated GET; 401 is not reported as down', async () => {
  const fetch = vi.fn(async (_url: string | URL | Request, init?: RequestInit) => {
    expect(new Headers(init?.headers).has('x-noplayout-token')).toBe(true); return json({}, 401);
  }); configureApi({ fetch }); stop = startSession(); await settle();
  for (let n = 0; n < 3; n++) { events().at(-1)!.onclose?.(); await vi.advanceTimersByTimeAsync(n < 2 ? 1000 : 0); }
  await settle(); expect(fetch).toHaveBeenCalledTimes(1); expect(store.engine.state).toBe('tokenRequired');
  for (let n = 0; n < 3; n++) { await vi.advanceTimersByTimeAsync(1000); events().at(-1)!.onclose?.(); }
  expect(fetch).toHaveBeenCalledTimes(1); expect(store.engine.state).toBe('tokenRequired');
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
