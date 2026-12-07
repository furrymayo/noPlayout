// Adopted from review-u0web P5: held TAKE must not replay behind a newer operator action.
import { afterEach, expect, it, vi } from 'vitest';
import { call, configureApi, resetApi } from './api.ts';
import type { CallableRouteKey } from './routes.ts';
afterEach(resetApi);
const held = () => new Response(JSON.stringify({ title: 'Settings are being applied.', kind: 'held' }), { status: 409, headers: { 'content-type': 'application/problem+json', 'retry-after': '1' } });
it('P5 held transport is not resent behind a newer TAKE', async () => {
  const fetch = vi.fn(async () => fetch.mock.calls.length === 1 ? held() : new Response('{}', { headers: { 'content-type': 'application/json' } }));
  const sleep = vi.fn(async () => {}); configureApi({ origin: () => 'http://localhost', fetch, sleep });
  const first = await call('rundownTake').catch(e => e);
  await call('rundownTake');
  expect(first).toMatchObject({ kind: 'held' }); expect(fetch).toHaveBeenCalledTimes(2); expect(sleep).not.toHaveBeenCalled();
});
it.each<CallableRouteKey>(['rundownTake', 'rundownTakeAndAdvance', 'rundownOut', 'rundownClearLayer', 'rundownClearAll', 'rundownNextStep', 'itemCue', 'takeidTake', 'takeidCue', 'takeidOut', 'takeidNextStep'])('%s never retries held even when explicitly requested', async key => {
  const fetch = vi.fn(async () => held()), sleep = vi.fn(async () => {});
  configureApi({ origin: () => 'http://localhost', fetch, sleep });
  await expect(call(key, { params: { itemId: 'a', n: 1 }, retryHeld: true })).rejects.toMatchObject({ kind: 'held' });
  expect(fetch).toHaveBeenCalledTimes(1); expect(sleep).not.toHaveBeenCalled();
});
it.each<CallableRouteKey>(['settingsGet', 'itemPatchData'])('%s keeps the one-second held retry', async key => {
  const fetch = vi.fn(async () => held()), sleep = vi.fn(async () => {});
  configureApi({ origin: () => 'http://localhost', fetch, sleep });
  await expect(call(key, { params: { itemId: 'a' } })).rejects.toMatchObject({ kind: 'held' });
  expect(fetch).toHaveBeenCalledTimes(2); expect(sleep).toHaveBeenCalledExactlyOnceWith(1000);
});
