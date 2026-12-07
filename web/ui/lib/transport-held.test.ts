import { afterEach, expect, it, vi } from 'vitest';
import { call, configureApi, resetApi } from './api.ts';
import type { CallableRouteKey } from './routes.ts';

afterEach(resetApi);
const routes: CallableRouteKey[] = [
  'rundownTake', 'rundownTakeAndAdvance', 'rundownNextStep', 'rundownOut',
  'rundownClearLayer', 'rundownClearAll', 'itemCue', 'takeidCue', 'takeidTake',
  'takeidNextStep', 'takeidOut',
];
it.each(routes)('D4 %s never sleeps or retries a held transport/cue, even with retryHeld true', async (route) => {
  const fetch = vi.fn(async () => new Response(JSON.stringify({ title: 'Channel 1 is held.', kind: 'held' }), {
    status: 409, headers: { 'content-type': 'application/problem+json', 'retry-after': '1' },
  }));
  const sleep = vi.fn(async () => {});
  configureApi({ origin: () => 'http://localhost', fetch, sleep });
  await expect(call(route, { params: { n: 12, itemId: 'g' }, retryHeld: true })).rejects.toMatchObject({ kind: 'held' });
  expect(sleep).not.toHaveBeenCalled();
  expect(fetch).toHaveBeenCalledTimes(1);
});
