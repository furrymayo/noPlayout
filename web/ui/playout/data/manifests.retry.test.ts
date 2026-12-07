// Adopted from review-r3/ui-u0web-probes/review-ui-u0web-manifests.test.ts (W7).
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import { resetStore } from '../../lib/store.svelte.ts';
import { forget, load, manifestFor, manifestState } from './manifests.svelte.ts';
const response = () => new Response(JSON.stringify({ manifest: { name: 'Graphic' } }), { headers: { 'content-type': 'application/json' } });
beforeEach(() => { resetStore(); resetApi(); forget(); });
afterEach(resetApi);
it('P3 manifest reloads after an unreachable answer on the same generation', async () => {
  const fetch = vi.fn().mockRejectedValueOnce(new TypeError('network')).mockImplementation(async () => response());
  configureApi({ origin: () => 'http://localhost', fetch });
  await load('g'); expect(manifestState('g').state).toBe('loading');
  await load('g'); expect(fetch).toHaveBeenCalledTimes(2); expect(manifestFor('g')?.name).toBe('Graphic');
});
