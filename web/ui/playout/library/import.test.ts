import { afterEach, describe, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import { resetUi, ui } from '../../lib/ui.svelte.ts';
import { runImport } from './import.ts';
import { resetLibrary } from './library.svelte.ts';
afterEach(() => { resetApi(); resetUi(); resetLibrary(); });
describe('OGraf import', () => {
  it('uploads a multipart file and shows engine refusal/detail in a dialog', async () => {
    const fetch = vi.fn(async () => new Response(JSON.stringify({ title: "This package can't be imported.", detail: 'The manifest is missing.', kind: 'invalid' }), { status: 422, headers: { 'content-type': 'application/json' } }));
    configureApi({ origin: () => 'http://localhost', fetch });
    expect(await runImport(new File(['zip'], 'graphic.zip'))).toBeNull();
    const request = fetch.mock.calls as unknown as [string, RequestInit][];
    const form = request[0]![1].body as FormData;
    expect((form.get('file') as File).name).toBe('graphic.zip');
    expect(ui.dialogs[0]!.body).toEqual(["This package can't be imported.", 'The manifest is missing.']);
  });
  it('does not open an import failure dialog for a retired engine response', async () => {
    let generation = 1; let finish!: (r: Response) => void;
    configureApi({ origin: () => 'http://localhost', generation: () => generation, fetch: () => new Promise<Response>((r) => { finish = r; }) });
    const pending = runImport(new File(['zip'], 'graphic.zip')); generation += 1;
    finish(new Response('{}', { headers: { 'content-type': 'application/json' } })); await pending;
    expect(ui.dialogs).toEqual([]);
  });
});
