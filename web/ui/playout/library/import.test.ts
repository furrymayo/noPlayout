import { afterEach, describe, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import { resetUi, ui } from '../../lib/ui.svelte.ts';
import { configureImport, importInProgress, runImport, uploadDeadlineMs } from './import.ts';
import { resetLibrary } from './library.svelte.ts';
import { playout as W } from '../../wording/playout.ts';
afterEach(() => { resetApi(); resetUi(); resetLibrary(); configureImport({}); vi.useRealTimers(); vi.restoreAllMocks(); });

const stoppedTitle = "The import didn't finish";
const silentBody = "noPlayout isn't answering, so the import couldn't finish. Try again.";
const importedBody = { id: 'graphic', name: 'Scorebug', contentHash: 'hash', manifestUrl: '/manifest', manifestId: 'scorebug' };
const json = (body: unknown) => new Response(JSON.stringify(body), { headers: { 'content-type': 'application/json' } });

// These two regressions also run unchanged against the unbounded importer (RED evidence).
describe('bounded import regressions', () => {
  it('aborts an upload that never answers at the deadline and dismisses the busy toast', async () => {
    vi.useFakeTimers();
    let signal: AbortSignal | null | undefined;
    let finish!: (r: Response) => void;
    const fetch = vi.fn((url: string | URL | Request, opts?: RequestInit) => {
      if (!String(url).endsWith('/import')) return Promise.resolve(json({ graphics: [] }));
      signal = opts?.signal;
      return new Promise<Response>((resolve, reject) => {
        finish = resolve;
        signal?.addEventListener('abort', () => reject(new DOMException('Aborted', 'AbortError')), { once: true });
      });
    });
    configureApi({ origin: () => 'http://localhost', fetch });
    const pending = runImport(new File(['zip'], 'graphic.zip'));
    try {
      await vi.waitFor(() => expect(fetch).toHaveBeenCalledTimes(1));
      await vi.advanceTimersByTimeAsync(61_000);
      expect(signal?.aborted).toBe(true);
      expect(await pending).toBeNull();
      expect(ui.dialogs[0]?.title).toBe(stoppedTitle);
      expect(ui.dialogs[0]?.body).toEqual(["noPlayout didn't answer within 61 seconds, so the import was stopped. If the package shows up in the library later, it did import; otherwise try again."]);
      expect(ui.toasts).toEqual([]);
    } finally {
      finish(json(importedBody));
      await pending;
    }
  });

  it('names a fetch TypeError as an engine-silent failure, not a bad package', async () => {
    configureApi({ origin: () => 'http://localhost', fetch: vi.fn(async () => { throw new TypeError('Load failed'); }) });
    expect(await runImport(new File(['zip'], 'graphic.zip'))).toBeNull();
    expect(ui.dialogs[0]?.title).toBe(stoppedTitle);
    expect(ui.dialogs[0]?.body).toEqual([silentBody]);
    expect(ui.toasts).toEqual([]);
  });
});
describe('OGraf import', () => {
  it.each([
    [0, 60_000], [8_388_608, 61_000], [8_388_609, 62_000], [536_870_912, 124_000],
  ])('bounds %i bytes at %i ms', (bytes, ms) => {
    expect(uploadDeadlineMs(bytes)).toBe(ms);
  });

  it('names an unreadable File before trying fetch', async () => {
    const file = new File(['zip'], 'private.zip');
    const slice = vi.spyOn(file, 'slice').mockReturnValue({ arrayBuffer: () => Promise.reject(new TypeError('unreadable')) } as Blob);
    const fetch = vi.fn();
    configureApi({ origin: () => 'http://localhost', fetch });
    expect(await runImport(file)).toBeNull();
    expect(slice).toHaveBeenCalledExactlyOnceWith(0, 4);
    expect(fetch).not.toHaveBeenCalled();
    expect(ui.dialogs[0]?.title).toBe(W.IMPORT_STOPPED_TITLE);
    expect(ui.dialogs[0]?.body).toEqual([W.IMPORT_UNREADABLE(file.name)]);
    expect(ui.toasts).toEqual([]);
    expect(importInProgress()).toBe(false);
  });

  it.each([10_000, 10])('bounds a File read at %i ms and ignores a late rejection', async (ms) => {
    vi.useFakeTimers();
    configureImport({ readTimeoutMs: ms });
    const file = new File(['zip'], 'stalled.zip');
    let rejectRead!: (e: unknown) => void;
    vi.spyOn(file, 'slice').mockReturnValue({ arrayBuffer: () => new Promise((_, reject) => { rejectRead = reject; }) } as Blob);
    const fetch = vi.fn(); configureApi({ origin: () => 'http://localhost', fetch });
    const pending = runImport(file);
    expect(ui.toasts.map(t => t.text)).toEqual([W.IMPORTING(file.name)]);
    await vi.advanceTimersByTimeAsync(ms - 1);
    expect(ui.dialogs).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(await pending).toBeNull();
    expect(fetch).not.toHaveBeenCalled();
    expect(ui.dialogs[0]?.body).toEqual([W.IMPORT_UNREADABLE(file.name)]);
    expect(ui.toasts).toEqual([]);
    expect(vi.getTimerCount()).toBe(0);
    rejectRead(new Error('late failure'));
    await Promise.resolve();
    expect(ui.dialogs).toHaveLength(1);
  });

  it('keeps the busy toast sticky until success, then shows the existing added-as toast', async () => {
    vi.useFakeTimers();
    let finish!: (r: Response) => void;
    const fetch = vi.fn((url: string | URL | Request) => String(url).endsWith('/import')
      ? new Promise<Response>(resolve => { finish = resolve; }) : Promise.resolve(json({ graphics: [] })));
    configureApi({ origin: () => 'http://localhost', fetch });
    const file = new File(['not ZIP magic'], 'graphic.zip');
    const addedAs = vi.fn(async () => 16);
    const pending = runImport(file, { addedAs });
    await vi.waitFor(() => expect(fetch).toHaveBeenCalledTimes(1));
    const busyId = ui.toasts[0]!.id;
    await vi.advanceTimersByTimeAsync(6000);
    expect(ui.toasts.map(t => t.text)).toEqual([W.IMPORTING(file.name)]);
    expect(importInProgress()).toBe(true);
    finish(json(importedBody));
    expect(await pending).toEqual({ imported: importedBody });
    expect(addedAs).toHaveBeenCalledExactlyOnceWith(importedBody);
    expect(ui.toasts.some(t => t.id === busyId)).toBe(false);
    expect(ui.toasts.map(t => t.text)).toEqual([W.IMPORTED_ADDED(importedBody.name, 16)]);
    expect(ui.dialogs).toEqual([]);
    expect(importInProgress()).toBe(false);
    resetUi(); expect(vi.getTimerCount()).toBe(0);
  });

  it('does not start a second read or upload while an import is running, then allows another', async () => {
    let finish!: (r: Response) => void;
    const fetch = vi.fn((url: string | URL | Request) => String(url).endsWith('/import')
      ? new Promise<Response>(resolve => { finish = resolve; }) : Promise.resolve(json({ graphics: [] })));
    configureApi({ origin: () => 'http://localhost', fetch });
    const first = runImport(new File(['zip'], 'first.zip'));
    const secondFile = new File(['zip'], 'second.zip');
    const slice = vi.spyOn(secondFile, 'slice');
    expect(await runImport(secondFile)).toBeNull();
    expect(slice).not.toHaveBeenCalled();
    await vi.waitFor(() => expect(fetch).toHaveBeenCalledTimes(1));
    finish(json(importedBody)); await first;
    expect(ui.toasts.map(t => t.text)).toEqual([W.IMPORTED(importedBody.name)]);
    expect(importInProgress()).toBe(false);
    configureApi({ fetch: async (url) => json(String(url).endsWith('/import') ? importedBody : { graphics: [] }) });
    expect(await runImport(secondFile)).toEqual({ imported: importedBody });
  });

  it('bounds a webview fetch that ignores abort and never lets its late answer add to the rundown', async () => {
    vi.useFakeTimers(); configureImport({ uploadBaseMs: 10 });
    let finish!: (r: Response) => void;
    const fetch = vi.fn((url: string | URL | Request) => String(url).endsWith('/import')
      ? new Promise<Response>(resolve => { finish = resolve; }) : Promise.resolve(json({ graphics: [] })));
    configureApi({ origin: () => 'http://localhost', fetch });
    const addedAs = vi.fn(async () => 16);
    const pending = runImport(new File([], 'empty.zip'), { addedAs });
    await vi.waitFor(() => expect(fetch).toHaveBeenCalledTimes(1));
    await vi.advanceTimersByTimeAsync(10);
    expect(await pending).toBeNull(); expect(ui.toasts).toEqual([]);
    expect(ui.dialogs[0]?.body).toEqual([W.IMPORT_TIMED_OUT(1)]);
    expect(importInProgress()).toBe(false); expect(vi.getTimerCount()).toBe(0);
    finish(json(importedBody)); await vi.advanceTimersByTimeAsync(0);
    expect(addedAs).not.toHaveBeenCalled(); expect(ui.toasts).toEqual([]);
  });

  it.each([undefined, 25])('keeps a successful import successful when the library refresh never answers (bound %s)', async (overrideMs) => {
    vi.useFakeTimers(); configureImport({ uploadBaseMs: 10, refreshTimeoutMs: overrideMs });
    const ms = overrideMs ?? 10_000;
    let uploadSignal: AbortSignal | null | undefined;
    let listSignal: AbortSignal | null | undefined;
    // Ignore abort too: the refresh must bound the UI even if fetch never settles.
    const fetch = vi.fn((url: string | URL | Request, opts?: RequestInit) => {
      if (String(url).endsWith('/import')) {
        uploadSignal = opts?.signal;
        return Promise.resolve(json(importedBody));
      }
      listSignal = opts?.signal;
      return new Promise<Response>(() => {});
    });
    configureApi({ origin: () => 'http://localhost', fetch });
    const file = new File([], 'empty.zip');
    const pending = runImport(file);
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch).toHaveBeenCalledTimes(2);
    const busyId = ui.toasts[0]!.id;
    await vi.advanceTimersByTimeAsync(ms - 1);
    expect(ui.toasts.map(t => t.text)).toEqual([W.IMPORTING(file.name)]);
    expect(importInProgress()).toBe(true);
    await vi.advanceTimersByTimeAsync(1);
    // Check visible success before awaiting, so an unbounded refresh fails rather than hangs.
    expect(ui.toasts.map(t => t.text)).toEqual([W.IMPORTED(importedBody.name)]);
    expect(await pending).toEqual({ imported: importedBody });
    expect(ui.dialogs).toEqual([]);
    expect(ui.toasts.some(t => t.id === busyId)).toBe(false);
    expect(importInProgress()).toBe(false);
    expect(listSignal?.aborted).toBe(true);
    expect(uploadSignal?.aborted).toBe(false);
    resetUi(); expect(vi.getTimerCount()).toBe(0);
  });

  it('uses the engine-silent cause when the engine is stopped', async () => {
    const fetch = vi.fn(); configureApi({ fetch });
    expect(await runImport(new File(['zip'], 'graphic.zip'))).toBeNull();
    expect(fetch).not.toHaveBeenCalled();
    expect(ui.dialogs[0]?.body).toEqual([W.IMPORT_ENGINE_SILENT]);
    expect(ui.toasts).toEqual([]);
  });

  it('reports a published import as imported when the rundown-add callback throws', async () => {
    configureApi({ origin: () => 'http://localhost', fetch: async (url) => json(String(url).endsWith('/import') ? importedBody : { graphics: [] }) });
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    expect(await runImport(new File(['zip'], 'graphic.zip'), { addedAs: async () => { throw new Error('unexpected'); } }))
      .toEqual({ imported: importedBody });
    expect(ui.dialogs).toEqual([]);
    expect(ui.toasts.map(t => t.text)).toEqual([W.IMPORTED(importedBody.name)]);
    expect(importInProgress()).toBe(false);
    expect(warn).toHaveBeenCalledOnce();
  });
  it('releases the busy toast and flag before a rundown add that never settles', async () => {
    configureApi({ origin: () => 'http://localhost', fetch: async (url) => json(String(url).endsWith('/import') ? importedBody : { graphics: [] }) });
    const addedAs = vi.fn(() => new Promise<number | null>(() => {}));
    const file = new File(['zip'], 'graphic.zip');
    void runImport(file, { addedAs });
    await vi.waitFor(() => expect(addedAs).toHaveBeenCalledExactlyOnceWith(importedBody));
    expect(ui.toasts.map(t => t.text)).not.toContain(W.IMPORTING(file.name));
    expect(importInProgress()).toBe(false);
    expect(ui.dialogs).toEqual([]);
  });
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
    const fetch = vi.fn(() => new Promise<Response>((r) => { finish = r; }));
    configureApi({ origin: () => 'http://localhost', generation: () => generation, fetch });
    const pending = runImport(new File(['zip'], 'graphic.zip'));
    await vi.waitFor(() => expect(fetch).toHaveBeenCalledTimes(1));
    generation += 1;
    finish(new Response('{}', { headers: { 'content-type': 'application/json' } })); await pending;
    expect(ui.dialogs).toEqual([]);
    expect(ui.toasts).toEqual([]);
    expect(importInProgress()).toBe(false);
  });
});
