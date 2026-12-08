// @vitest-environment happy-dom
// Adopted from review-r3/ui-u23-probes, B-owned findings and passing controls.
// Shared inline-form hotkey probes (S1/S2) remain slice A's responsibility.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { shellActions } from '../lib/actions.svelte.ts';
import { configureApi, resetApi } from '../lib/api.ts';
import { DEFAULT_BINDINGS, install, isFieldElement } from '../lib/hotkeys.ts';
import { applyChange, resetStore, store } from '../lib/store.svelte.ts';
import type { Change, OgrafManifest, PlayoutSnapshot, Show } from '../lib/types.ts';
import { modalOpen, resetUi, ui } from '../lib/ui.svelte.ts';
import { dispatchKey } from '../shell/keys.ts';
import { forget } from './data/manifests.svelte.ts';
import { loadLibrary, resetLibrary } from './library/library.svelte.ts';
import { resetTransport } from './actions.ts';
import PlayoutWorkspace from './PlayoutWorkspace.svelte';
import { resetView } from './view.svelte.ts';
const manifest: OgrafManifest = { id: 'g', name: 'Graphic', stepCount: 1,
  schema: { type: 'object', properties: { name: { type: 'string', default: 'Home' } } },
  customActions: [{ id: 'setClock', name: 'Set clock', schema: { type: 'object', properties: { clock: { type: 'string' } } } }],
};
const item = (id: string, takeId: number, channelId = '1') => ({ id, takeId, name: id, groupId: null,
  graphic: { id: 'g', versionHash: 'h' }, data: { name: 'Home' }, target: { channelId, layer: 3 }, liveUpdate: true, mappings: [], pinnedActions: [], links: {}, hiddenActions: [] });
const doc: Show = { schemaVersion: 2, variables: [], id: 's', name: 'Show', groups: [], items: [item('old', 1), item('new', 12, '2')], dataSources: [], takeIdKeys: [] };
const snapshot = (): PlayoutSnapshot => ({ rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 's', name: 'Show', revision: 1 }, selected: 'old',
  tally: [{ itemId: 'old', takeId: 1, name: 'old', onAir: [{ channel: '1', layer: 3 }], cued: [] }],
  channels: { '1': { renderer: 'active', onAir: [{ ...{ takeSeq: 1 }, layer: 3, instanceId: 'air', generation: 1, label: '1 old', graphicName: 'Graphic', itemId: 'old', takeId: 1, phase: 'loaded', step: 0, stepCount: 2, atEnd: false, journalLen: 0 }] }, '2': { renderer: 'active', onAir: [] } }, pending: {}, autosave: { state: 'saved' } });
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
let instance: ReturnType<typeof mount> | null;
let uninstall: (() => void) | undefined;
const requests: { method: string; url: string; body: Record<string, unknown> }[] = [];
let patchResponse: () => Promise<Response>;
const settle = async (ms = 0) => { await new Promise((r) => setTimeout(r, ms)); flushSync(); };
function show() {
  instance = mount(PlayoutWorkspace, { target: document.body }); flushSync();
  uninstall = install(window, { bindings: DEFAULT_BINDINGS, layout: 'standard', takeIdKeys: [],
    context: () => ({ screen: 'playout', dialogOpen: modalOpen(), fieldFocused: isFieldElement(document.activeElement) }),
    onKey: (resolved, event) => dispatchKey(resolved, event, { actions: shellActions, topDialog: () => ui.dialogs[0] ?? null, closeDialog: () => {}, blurActive: () => (document.activeElement as HTMLElement)?.blur() }),
  });
}
function key(shiftKey = false) { document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { code: 'Space', key: ' ', ctrlKey: true, shiftKey, bubbles: true, cancelable: true })); flushSync(); }
const field = () => document.querySelector('[data-testid="field-name"] input') as HTMLInputElement;
function type() { field().focus(); field().value = 'Carter'; field().dispatchEvent(new Event('input', { bubbles: true })); flushSync(); }
const writes = () => requests.filter((r) => r.method !== 'GET');
const patch = () => writes().filter((r) => r.method === 'PATCH');
beforeEach(() => {
  document.body.innerHTML = ''; resetStore(); resetUi(); resetView(); resetLibrary(); forget(); requests.length = 0;
  store.settings.document = { channels: [{ id: '1', name: 'Main' }, { id: '2', name: 'Second' }], hotkeys: { layout: 'standard', bindings: DEFAULT_BINDINGS, inEditMode: false }, ui: {} } as never;
  store.document = structuredClone(doc); store.playout = snapshot();
  patchResponse = async () => json({ revision: 2, kind: 'edit', affectedItems: ['old'], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [], items: [{ ...item('old', 1), data: { name: 'Carter' } }] });
  configureApi({ origin: () => 'http://localhost', generation: () => store.generation, fetch: vi.fn(async (url, init) => {
    const u = String(url); requests.push({ method: init?.method ?? 'GET', url: u, body: init?.body ? JSON.parse(String(init.body)) : {} });
    if (u.endsWith('/library')) return json({ graphics: [{ id: 'g', name: 'Graphic', current: 'h', thumbnails: [] }] });
    if (u.endsWith('/library/g')) return json({ manifest });
    if (u.endsWith('/restore')) return json({ offer: null });
    if (u.endsWith('/data')) return patchResponse();
    return json({});
  }) });
});
afterEach(async () => { uninstall?.(); if (instance) await unmount(instance); instance = null; resetTransport(); resetApi(); resetUi(); });

// Adopted from Claude review-r3/uifix-b-probes/zz-b-workspace.test.ts.
// Keep the real capturing listener, mounted workspace and held PATCH from B1/B2/B8.
describe('slice B re-review workspace probes', () => {
  function press(code: string, k = code) {
    (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { code, key: k, bubbles: true, cancelable: true })); flushSync();
  }
  it.each([
    ['B1', 'ArrowDown', '/cue'], ['B2', 'Escape', '/out'],
  ])('%s TAKE holds the later %s behind its data flush', async (_probe, code, suffix) => {
    let resolve!: (r: Response) => void; patchResponse = () => new Promise((r) => { resolve = r; });
    show(); await settle(); await settle(); type(); field().blur(); flushSync(); shellActions.focusRundown?.(); flushSync();
    press('Space', ' '); press(code!); await settle();
    expect(writes().filter((r) => r.method === 'POST')).toHaveLength(0);
    resolve(json({ revision: 2, affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false })); await settle(); await settle();
    const posts = writes().filter((r) => r.method === 'POST');
    expect(posts).toHaveLength(2); expect(posts[0]?.url).toMatch(/\/rundown\/take$/); expect(posts[1]?.url.endsWith(suffix!)).toBe(true);
  });
  it.each([false, true])('B1/B2 all click transports share the held TAKE chain except emergency CLEAR ALL (clear=%s)', async (emergency) => {
    let resolve!: (r: Response) => void; patchResponse = () => new Promise((r) => { resolve = r; });
    show(); await settle(); await settle(); type(); field().blur(); shellActions.focusRundown?.(); flushSync();
    press('Space', ' ');
    (document.querySelector('[data-item-id="new"]') as HTMLElement).click(); flushSync();
    for (const id of ['next-step', 'out', 'clear-layer', 'take', 'take-and-advance']) {
      const button = document.querySelector(`[data-testid="key-${id}"]`) as HTMLButtonElement;
      expect(button.disabled).toBe(false); button.click(); flushSync();
    }
    (document.querySelector('[data-testid="chip-out"]') as HTMLButtonElement).click(); flushSync();
    press('Digit1', '1'); press('Digit2', '2'); press('Enter', 'Enter'); await settle();
    expect(writes().filter((r) => r.method === 'POST')).toHaveLength(0);
    if (emergency) {
      (document.querySelector('[data-testid="key-clear-all"]') as HTMLButtonElement).click(); flushSync(); await settle();
      expect(writes().filter((r) => r.method === 'POST').map((r) => r.url.split('/').at(-1))).toEqual(['clear-all']);
    }
    resolve(json({ revision: 2, affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false })); await settle(); await settle();
    expect(writes().filter((r) => r.method === 'POST').map((r) => r.url.split('/').at(-1))).toEqual(emergency ? ['clear-all'] : [
      'take', 'cue', 'next-step', 'out', 'clear-layer', 'take', 'take-and-advance', 'out', 'cue',
    ]);
  });
  it('B3 two TAKE presses during the flush still send two TAKEs', async () => {
    let resolve!: (r: Response) => void; patchResponse = () => new Promise((r) => { resolve = r; });
    show(); await settle(); await settle(); type(); field().blur(); shellActions.focusRundown?.(); flushSync();
    press('Space', ' '); press('Space', ' '); await settle();
    resolve(json({ revision: 2, affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false })); await settle(); await settle();
    expect(writes().filter((r) => r.url.endsWith('/take'))).toHaveLength(2);
  });
  it('B5 a queued edit to a deleted item reports its refusal', async () => {
    patchResponse = async () => json({ title: 'Item not found.', kind: 'notFound' }, 404);
    show(); await settle(); await settle(); type();
    store.document = { ...structuredClone(doc), items: [item('new', 12, '1')] }; store.playout!.selected = 'new'; flushSync(); await settle(); await settle();
    expect(patch()[0]?.url).toContain('/items/old/data'); expect(ui.toasts.some((t) => t.text === 'Item not found.')).toBe(true);
  });
  it('B8 library reload while typing keeps the same field, focus and text; Space never TAKEs', async () => {
    show(); await settle(); await settle(); type();
    const before = field(); expect(document.activeElement).toBe(before);
    const reload = loadLibrary(); flushSync();
    expect(field()).toBe(before); expect(document.activeElement).toBe(before); expect(before.value).toBe('Carter');
    requests.length = 0; press('Space', ' '); await reload; await settle(); await settle();
    expect(field()).toBe(before); expect(document.activeElement).toBe(before); expect(before.value).toBe('Carter');
    expect(writes().filter((r) => r.url.endsWith('/take'))).toHaveLength(0);
  });
});

describe('integrated data-before-transport regressions (S3/S4/S5/S6/S7/S8)', () => {
  it('P1 pin survives applyChange, not just in-place mutation', async () => {
    show(); await settle(); (document.querySelector('[data-testid="tab-2"]') as HTMLButtonElement).click(); flushSync();
    applyChange({ revision: 2, kind: 'edit', affectedItems: ['old'], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [], items: [{ ...item('old', 1), data: { name: 'Away' } }] } as Change); flushSync();
    expect(document.querySelector('[data-testid="on-air-strip"]')?.getAttribute('data-channel')).toBe('2');
  });
  it.each(['selection', 'unmount', 'blur'])('P2 queued edit goes to its original item on %s', async (exit) => {
    show(); await settle(); await settle(); type();
    if (exit === 'selection') { store.playout!.selected = 'new'; flushSync(); }
    else if (exit === 'unmount') { await unmount(instance!); instance = null; }
    else { field().blur(); flushSync(); }
    expect(patch()).toHaveLength(1); expect(patch()[0]?.url).toContain('/items/old/data'); expect(patch()[0]?.body).toEqual({ name: 'Carter' });
    await settle(200); expect(patch()).toHaveLength(1);
  });
  it.each(['key', 'key-advance', 'button', 'button-advance'])('P3 %s awaits PATCH acknowledgement before TAKE', async (path) => {
    let resolve!: (r: Response) => void; patchResponse = () => new Promise((r) => { resolve = r; });
    show(); await settle(); await settle(); type();
    if (path.startsWith('button')) (document.querySelector(`[data-testid="key-${path === 'button' ? 'take' : 'take-and-advance'}"]`) as HTMLButtonElement).click();
    else if (path === 'key-advance') {
      field().blur(); flushSync(); shellActions.focusRundown?.();
      document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { code: 'Space', key: ' ', shiftKey: true, bubbles: true, cancelable: true })); flushSync();
    } else key();
    await settle(); expect(patch()).toHaveLength(1); expect(writes().filter((r) => r.method === 'POST')).toHaveLength(0);
    resolve(json({ revision: 2, affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false })); await settle();
    expect(writes().map((r) => r.method)).toEqual(['PATCH', 'POST']);
    expect(writes()[1]?.url).toMatch(path.includes('advance') ? /take-and-advance$/ : /take$/);
  });
  it('D8 refused field stays marked but TAKE proceeds with unsent toast', async () => {
    patchResponse = async () => json({ title: 'Check the highlighted fields.', kind: 'invalid', errors: [{ path: '/name', message: 'Name refused.' }] }, 422);
    show(); await settle(); await settle(); type(); key(); await settle();
    expect(writes().map((r) => r.method)).toEqual(['PATCH', 'POST']);
    expect(document.querySelector('[data-testid="field-error"]')?.textContent).toBe('Name refused.');
    expect(ui.toasts.some((t) => t.text === '1 change not sent')).toBe(true);
  });
  it('D8 a hung field never holds TAKE beyond 300 ms', async () => {
    let resolve!: (r: Response) => void; patchResponse = () => new Promise((r) => { resolve = r; });
    show(); await settle(); await settle(); type(); key(); await settle(320);
    expect(writes().map((r) => r.method)).toEqual(['PATCH', 'POST']); expect(ui.toasts.some((t) => t.text === '1 change not sent')).toBe(true);
    resolve(json({ revision: 2, affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false })); await settle();
  });
  it('P2c/S8 control: typed edit debounces for 150 ms, not 100', async () => {
    show(); await settle(); await settle(); type(); await settle(110); expect(patch()).toHaveLength(0);
    await settle(60); expect(patch()).toHaveLength(1);
  });
  it('P3c control: alternate in a field with no edits TAKEs once', async () => {
    show(); await settle(); await settle(); field().focus(); key(); await settle(); expect(writes()).toHaveLength(1); expect(writes()[0]?.url).toMatch(/take$/);
  });
  it('D9 generation change drops unsent edits even when the item id is reused', async () => {
    show(); await settle(); await settle(); type(); store.generation++; flushSync(); await settle(200); expect(patch()).toHaveLength(0);
  });
  it.each(['take', 'take-and-advance', 'next-step', 'out', 'clear-layer', 'clear-all', 'strip-out'])('S7 %s click never opens a dialog', async (id) => {
    show(); await settle(); await settle();
    const selector = id === 'strip-out' ? '[data-testid="chip-out"]' : `[data-testid="key-${id}"]`;
    const button = document.querySelector(selector) as HTMLButtonElement; expect(button).not.toBeNull(); expect(button.disabled).toBe(false);
    button.click(); await settle(); expect(writes()).toHaveLength(1); expect(ui.dialogs).toEqual([]);
  });
});
