// Adopted from review-u0web P5: held TAKE must not replay behind a newer operator action.
import { afterEach, expect, it, vi } from 'vitest';
import { call, configureApi, resetApi } from './api.ts';
import { ROUTES, type CallableRouteKey } from './routes.ts';
import { applyFrame, resetStore, store } from './store.svelte.ts';
import { transportStatus } from './transport-status.svelte.ts';
import { report } from '../playout/actions.ts';
import { resetUi, ui } from './ui.svelte.ts';
afterEach(resetApi);
const held = () => new Response(JSON.stringify({ title: 'Settings are being applied.', kind: 'held' }), { status: 409, headers: { 'content-type': 'application/problem+json', 'retry-after': '1' } });
it('P5 held transport is not resent behind a newer TAKE', async () => {
  const fetch = vi.fn(async () => fetch.mock.calls.length === 1 ? held() : new Response('{}', { headers: { 'content-type': 'application/json' } }));
  const sleep = vi.fn(async () => {}); configureApi({ origin: () => 'http://localhost', fetch, sleep });
  const first = await call('rundownTake').catch(e => e);
  await call('rundownTake');
  expect(first).toMatchObject({ kind: 'held' }); expect(fetch).toHaveBeenCalledTimes(2); expect(sleep).not.toHaveBeenCalled();
});
it.each<CallableRouteKey>(['rundownTake', 'rundownTakeAndAdvance', 'rundownOut', 'rundownClearLayer', 'rundownClearAll', 'rundownNextStep', 'itemCue', 'takeidTake', 'takeidCue', 'takeidOut', 'takeidNextStep', 'itemAction', 'takeidAction', 'rundownUndo', 'rundownRedo'])('%s never retries held even when explicitly requested', async key => {
  const fetch = vi.fn(async () => held()), sleep = vi.fn(async () => {});
  configureApi({ origin: () => 'http://localhost', fetch, sleep });
  await expect(call(key, { params: { itemId: 'a', n: 1, actionId: 'start' }, retryHeld: true })).rejects.toMatchObject({ kind: 'held' });
  expect(fetch).toHaveBeenCalledTimes(1); expect(sleep).not.toHaveBeenCalled();
});
it.each<CallableRouteKey>(['settingsGet', 'itemPatchData'])('%s keeps the one-second held retry', async key => {
  const fetch = vi.fn(async () => held()), sleep = vi.fn(async () => {});
  configureApi({ origin: () => 'http://localhost', fetch, sleep });
  await expect(call(key, { params: { itemId: 'a' } })).rejects.toMatchObject({ kind: 'held' });
  expect(fetch).toHaveBeenCalledTimes(2); expect(sleep).toHaveBeenCalledExactlyOnceWith(1000);
});
it.each((Object.keys(ROUTES) as CallableRouteKey[]).filter(key => ROUTES[key].method !== 'GET' && key !== 'itemPatchData'))('%s is denied held retries unless explicitly idempotent', async key => {
  const fetch = vi.fn(async () => held()), sleep = vi.fn(async () => {});
  configureApi({ origin: () => 'http://localhost', fetch, sleep });
  await expect(call(key, { params: { itemId: 'a', n: 1, actionId: 'start', graphicId: 'g', showId: 's', remoteName: 'home-score', fieldKey: 'score' }, retryHeld: true })).rejects.toMatchObject({ kind: 'held' });
  expect(fetch).toHaveBeenCalledTimes(1); expect(sleep).not.toHaveBeenCalled();
});
it.each<CallableRouteKey>(['itemAction', 'takeidAction', 'rundownUndo', 'rundownRedo'])('%s shows its held title once, without a duplicate toast', async key => {
  resetUi(); transportStatus.title = null;
  configureApi({ origin: () => 'http://localhost', fetch: vi.fn(async () => held()), sleep: vi.fn(async () => {}) });
  const error = await call(key, { params: { itemId: 'a', n: 1, actionId: 'start' } }).catch(e => e);
  report(error);
  expect(transportStatus.title).toBe('Not sent: settings are being applied. Try again in a moment.'); expect(ui.toasts).toHaveLength(0);
});
// m4-wording §5.2: the line is composed from the press's channel name (settings first, then
// Health), never from the engine title; whole-show presses get the channel-less line (Usopp,
// t_0b5dd061 C).
it.each<[CallableRouteKey, object, string]>([
  ['rundownOut', { body: { selector: { by: 'layer', channel: '2', layer: 1 } } },
    'Not sent: settings for Video Board are being applied. Try again in a moment.'],
  ['rundownTake', { body: { channel: '9' } },
    'Not sent: settings for Channel 9 are being applied. Try again in a moment.'],
  ['rundownClearAll', {}, 'Not sent: settings are being applied. Try again in a moment.'],
])('%s held line names the channel or none, never the engine title', async (key, opts, line) => {
  resetStore(); resetUi(); transportStatus.title = null;
  store.health = { channels: [{ id: '2', name: 'Video Board' }] } as unknown as typeof store.health;
  configureApi({ origin: () => 'http://localhost', fetch: vi.fn(async () => held()), sleep: vi.fn(async () => {}) });
  report(await call(key, opts).catch(e => e));
  expect(transportStatus.title).toBe(line); expect(ui.toasts).toHaveLength(0);
});
it('settings commit clears the held title; full-map channels frames do not', async () => {
  resetStore();
  const epoch = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
  applyFrame({ epoch, rev: 1, kind: 'heartbeat', payload: {} });
  configureApi({ origin: () => 'http://localhost', generation: () => store.generation, fetch: vi.fn(async () => held()) });
  await call('rundownOut', { body: { selector: { by: 'layer', channel: '1', layer: 1 } } }).catch(() => null);
  expect(transportStatus.title).not.toBeNull();
  const channels = { '1': { renderer: 'active', onAir: [] }, '2': { renderer: 'active', onAir: [] } };
  applyFrame({ epoch, rev: 2, kind: 'channels', payload: { channels } });
  expect(transportStatus.title).not.toBeNull();
  applyFrame({ epoch, rev: 1, kind: 'channels', payload: { channels } });
  expect(transportStatus.title).not.toBeNull(); // an older frame cannot end this hold
  applyFrame({ epoch, rev: 3, kind: 'channels', payload: { channels: { ...channels, '1': { renderer: 'restarting', onAir: [] } } } });
  expect(transportStatus.title).not.toBeNull(); // even target-channel changes can happen mid-apply
  applyFrame({ epoch, rev: 4, kind: 'settings', payload: { rev: 1, status: {} } });
  expect(transportStatus.title).toBeNull();
});
