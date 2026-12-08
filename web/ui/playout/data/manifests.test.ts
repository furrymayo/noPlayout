import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import { resetStore, store } from '../../lib/store.svelte.ts';
import { forget, load, manifestFor, manifestState, reloadManifests } from './manifests.svelte.ts';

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
it('B8 reload retains ready data while refreshing, and rejects the retired background answer', async () => {
  let oldRefresh!: (r: Response) => void;
  let newRefresh!: (r: Response) => void;
  const fetch = vi.fn().mockResolvedValueOnce(response('Original'))
    .mockImplementationOnce(() => new Promise<Response>((r) => { oldRefresh = r; }))
    .mockImplementationOnce(() => new Promise<Response>((r) => { newRefresh = r; }));
  configureApi({ origin: () => 'http://localhost', fetch });
  await load('g'); const original = manifestFor('g'); reloadManifests();
  expect(manifestState('g').state).toBe('ready'); expect(manifestFor('g')).toBe(original);
  reloadManifests(); oldRefresh(response('Retired'));
  await new Promise((r) => setTimeout(r, 0)); expect(manifestFor('g')).toBe(original);
  newRefresh(response('Fresh')); await new Promise((r) => setTimeout(r, 0));
  expect(manifestFor('g')?.name).toBe('Fresh'); expect(fetch).toHaveBeenCalledTimes(3);
});
it.each([404, 500])('B8 a refused background refresh (%s) does not hide a ready form', async (status) => {
  const fetch = vi.fn().mockResolvedValueOnce(response('Original')).mockResolvedValueOnce(new Response(JSON.stringify({ kind: status === 404 ? 'notFound' : 'failed', title: 'Refresh refused.' }), { status }));
  configureApi({ origin: () => 'http://localhost', fetch });
  await load('g'); const original = manifestFor('g'); reloadManifests();
  await new Promise((r) => setTimeout(r, 0));
  expect(manifestState('g').state).toBe('ready'); expect(manifestFor('g')).toBe(original);
});
it.each([404, 500])('B8 reload clears missing/failed entries (%s), permitting a fresh read', async (status) => {
  const fetch = vi.fn().mockResolvedValueOnce(new Response(JSON.stringify({ kind: status === 404 ? 'notFound' : 'failed', title: 'Read refused.' }), { status })).mockResolvedValueOnce(response('Imported'));
  configureApi({ origin: () => 'http://localhost', fetch });
  await load('g'); expect(manifestState('g').state).toBe(status === 404 ? 'missing' : 'failed');
  await load('g'); expect(fetch).toHaveBeenCalledTimes(1);
  reloadManifests(); await load('g'); expect(manifestFor('g')?.name).toBe('Imported'); expect(fetch).toHaveBeenCalledTimes(2);
});
it('B8 reload retires loading request ids so an older answer cannot replace the new read', async () => {
  let finish!: (r: Response) => void;
  const fetch = vi.fn().mockImplementationOnce(() => new Promise<Response>((r) => { finish = r; })).mockResolvedValueOnce(response('Imported'));
  configureApi({ origin: () => 'http://localhost', fetch });
  const old = load('g'); reloadManifests(); await load('g'); finish(response('Old')); await old;
  expect(manifestFor('g')?.name).toBe('Imported'); expect(fetch).toHaveBeenCalledTimes(2);
});
