import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import { resetStore, store } from '../../lib/store.svelte.ts';
import { forget, load, manifestFor, manifestState } from './manifests.svelte.ts';

const response = (name: string) => new Response(JSON.stringify({ manifest: { name } }), { headers: { 'content-type': 'application/json' } });
beforeEach(() => { resetStore(); resetApi(); forget(); });
afterEach(resetApi);
it('cache reads are pure and an explicit cold load coalesces', async () => {
  const fetch = vi.fn(async () => response('Graphic'));
  configureApi({ origin: () => 'http://localhost', fetch });
  expect(manifestFor('g')).toBeNull();
  expect(manifestState('g').state).toBe('loading');
  expect(fetch).not.toHaveBeenCalled();
  await Promise.all([load('g'), load('g')]);
  expect(fetch).toHaveBeenCalledTimes(1);
  expect(manifestFor('g')?.name).toBe('Graphic');
});
it('a forgotten in-flight request cannot overwrite its replacement', async () => {
  let finish!: (r: Response) => void;
  const fetch = vi.fn().mockImplementationOnce(() => new Promise<Response>((r) => { finish = r; })).mockImplementationOnce(async () => response('New'));
  configureApi({ origin: () => 'http://localhost', fetch });
  const old = load('g'); forget('g'); await load('g');
  finish(response('Old')); await old;
  expect(manifestFor('g')?.name).toBe('New');
});
it('an old engine response cannot repopulate the new engine cache', async () => {
  let finish!: (r: Response) => void;
  const fetch = vi.fn().mockImplementationOnce(() => new Promise<Response>((r) => { finish = r; })).mockImplementationOnce(async () => response('New engine'));
  configureApi({ origin: () => 'http://localhost', fetch });
  const old = load('g'); store.generation++; await load('g');
  finish(response('Old engine')); await old;
  expect(manifestFor('g')?.name).toBe('New engine');
});
