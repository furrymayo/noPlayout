import { afterEach, describe, expect, it } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import { ensureManifest, library, loadLibrary, resetLibrary } from './library.svelte.ts';
afterEach(() => { resetApi(); resetLibrary(); });
describe('Library lifecycle', () => {
  it('refreshes a cached manifest on reload without an explicit ensure, including re-imported step count', async () => {
    let steps = 2;
    let reads = 0;
    configureApi({ origin: () => 'http://localhost', fetch: async (url) => {
      if (String(url).endsWith('/library/g')) reads++;
      return new Response(JSON.stringify(String(url).endsWith('/library/g')
        ? { manifest: { id: 'g', name: 'Graphic', stepCount: steps } }
        : { graphics: [{ id: 'g', current: 'new' }] }), { headers: { 'content-type': 'application/json' } });
    } });
    await ensureManifest('g');
    expect(library.manifests.g!.stepCount).toBe(2);
    steps = 5;
    await loadLibrary();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(reads).toBe(2);
    expect(library.manifests.g!.stepCount).toBe(5);
  });
  it('ignores a late library read after the view resets', async () => {
    let finish!: (r: Response) => void;
    configureApi({ origin: () => 'http://localhost', fetch: () => new Promise<Response>((r) => { finish = r; }) });
    const read = loadLibrary(); resetLibrary();
    finish(new Response(JSON.stringify({ graphics: [{ id: 'old' }] }), { headers: { 'content-type': 'application/json' } })); await read;
    expect(library.graphics).toBeNull(); expect(library.loading).toBe(false);
  });
  it('ignores an old manifest and does not delete the replacement in-flight request', async () => {
    const finishes: ((r: Response) => void)[] = [];
    configureApi({ origin: () => 'http://localhost', fetch: () => new Promise<Response>((r) => { finishes.push(r); }) });
    const old = ensureManifest('g'); resetLibrary(); const fresh = ensureManifest('g');
    finishes[0]!(new Response(JSON.stringify({ manifest: { id: 'old' } }), { headers: { 'content-type': 'application/json' } })); await old;
    expect(library.manifests.g).toBeUndefined(); expect(ensureManifest('g')).toBe(fresh);
    finishes[1]!(new Response(JSON.stringify({ manifest: { id: 'new' } }), { headers: { 'content-type': 'application/json' } })); await fresh;
    expect(library.manifests.g!.id).toBe('new');
  });
});
