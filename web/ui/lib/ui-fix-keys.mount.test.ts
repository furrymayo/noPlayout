// @vitest-environment happy-dom
// Adopted from review-u0web P4a/P4b/P7 and U23 S1/S2; real workspace + shell listener.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { shellActions } from './actions.svelte.ts';
import { configureApi, resetApi } from './api.ts';
import { DEFAULT_BINDINGS, install, isFieldElement } from './hotkeys.ts';
import { resetStore, store } from './store.svelte.ts';
import { modalOpen, resetUi, ui } from './ui.svelte.ts';
import { dispatchKey } from '../shell/keys.ts';
import { resetLibrary } from '../playout/library/library.svelte.ts';
import PlayoutWorkspace from '../playout/PlayoutWorkspace.svelte';
import { resetView } from '../playout/view.svelte.ts';
import { resetTransport } from '../playout/actions.ts';
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
const requests: string[] = [];
let instance: ReturnType<typeof mount>;
let uninstall: () => void;
const settle = async () => { await new Promise(r => setTimeout(r, 0)); flushSync(); };
function key(target: Element, code: string, extra: KeyboardEventInit = {}) {
  const event = new KeyboardEvent('keydown', { code, bubbles: true, cancelable: true, ...extra });
  target.dispatchEvent(event); flushSync(); return event;
}
beforeEach(async () => {
  document.body.innerHTML = ''; resetStore(); resetUi(); resetView(); resetLibrary(); requests.length = 0;
  store.document = { schemaVersion: 2, variables: [], id: 's', name: 'S', groups: [], items: ['a', 'b'].map((id, n) => ({ id, takeId: n + 1, name: id, groupId: null, graphic: { id: 'g', versionHash: 'h' }, data: {}, target: { channelId: '1', layer: n + 1 }, liveUpdate: true, mappings: [], pinnedActions: [], links: {}, hiddenActions: [] })), dataSources: [], takeIdKeys: [] };
  store.playout = { rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 's', name: 'S', revision: 1 }, selected: 'a', tally: [], channels: { '1': { renderer: 'active', onAir: [{ takeSeq: 1, layer: 1, instanceId: 'i', generation: 1, label: '1 a', graphicName: 'g', itemId: 'a', takeId: 1, phase: 'loaded', step: 0, stepCount: 2, atEnd: false, journalLen: 0 }] } }, pending: {}, autosave: { state: 'saved' } };
  configureApi({ origin: () => 'http://localhost', fetch: vi.fn(async url => {
    const u = String(url); requests.push(u);
    if (u.endsWith('/library')) return json({ graphics: [{ id: 'g', name: 'g', current: 'h', thumbnails: [] }] });
    if (u.endsWith('/library/g')) return json({ manifest: { id: 'g', name: 'g', stepCount: 2 } });
    if (u.endsWith('/restore')) return json({ offer: null });
    return json({});
  }) });
  instance = mount(PlayoutWorkspace, { target: document.body }); flushSync();
  uninstall = install(window, { bindings: DEFAULT_BINDINGS, layout: 'standard', context: () => ({ screen: 'playout', dialogOpen: modalOpen(), fieldFocused: isFieldElement(document.activeElement) }), onKey: (r, e) => dispatchKey(r, e, { actions: shellActions, topDialog: () => ui.dialogs[0] ?? null, closeDialog: () => {}, blurActive: () => (document.activeElement as HTMLElement)?.blur() }) });
  await settle();
});
afterEach(async () => { resetTransport(); vi.useRealTimers(); uninstall(); await unmount(instance); resetApi(); resetUi(); });
function inline() {
  const form = document.createElement('div'); form.dataset.inlineDialog = ''; form.tabIndex = -1;
  const input = document.createElement('input'); form.append(input); document.body.append(form); return { form, input };
}
it('P4a inline form elsewhere does not swallow TAKE or OUT', async () => {
  inline(); (document.activeElement as HTMLElement)?.blur(); key(document.body, 'Space'); await settle(); key(document.body, 'Escape'); await settle();
  expect(requests.filter(u => u.endsWith('/rundown/take'))).toHaveLength(1);
  expect(requests.filter(u => u.endsWith('/rundown/out'))).toHaveLength(1);
});
it.each([[false, 'take'], [true, 'next-step']] as const)('P4b typing-safe alternate in inline form shift=%s', async (shiftKey, route) => {
  const { input } = inline(); input.focus(); const e = key(input, 'Space', { ctrlKey: true, shiftKey }); await settle();
  expect(e.defaultPrevented).toBe(true); expect(requests.filter(u => u.endsWith(`/rundown/${route}`))).toHaveLength(1);
});
it.each(['checkbox', 'radio', 'range', 'button', 'file', 'color'])('P7 focused %s allows TAKE and prevents its native action', async type => {
  const input = document.createElement('input'); input.type = type; document.body.append(input); input.focus();
  const e = key(input, 'Space'); await settle();
  expect(e.defaultPrevented).toBe(true); expect(requests.filter(u => u.endsWith('/rundown/take'))).toHaveLength(1);
  expect(document.querySelector('[data-testid="hotkeys-paused"]')).toBeNull();
});
it.each(['text', 'search', 'email', 'tel', 'url', 'password', 'number', 'date', 'time'])('text-entry %s still pauses unmodified transport', async type => {
  const input = document.createElement('input'); input.type = type; document.body.append(input); input.focus();
  key(input, 'Space'); await settle(); expect(requests.some(u => u.endsWith('/rundown/take'))).toBe(false);
});
it('inline Enter/Escape/Ctrl+Enter stay local; first Escape blurs, second cancels', async () => {
  const { form, input } = inline(); const cancel = vi.fn(); form.addEventListener('noplayout:inline-cancel', cancel); input.focus();
  key(input, 'Enter'); key(input, 'Enter', { ctrlKey: true }); key(input, 'Escape');
  expect(document.activeElement).toBe(form); expect(cancel).not.toHaveBeenCalled();
  key(form, 'Escape'); expect(cancel).toHaveBeenCalledTimes(1); await settle();
  expect(requests.some(u => /rundown\/(?:take|out)$/.test(u))).toBe(false);
});
// m4-wording §5.2: the engine's held title is never shown; the UI composes "Not sent: …" with the
// press's channel (no channel name in this fixture's settings/health → the W1 fallback).
const ENGINE_HELD = 'Settings for Main are being applied. Try again in a moment.';
const HELD_LINE = 'Not sent: settings for Channel 1 are being applied. Try again in a moment.';
it('P5 held transport title appears once in transport status and never retries', async () => {
  vi.useFakeTimers();
  configureApi({ fetch: vi.fn(async () => json({ title: ENGINE_HELD, kind: 'held' }, 409)) });
  key(document.body, 'Space'); await vi.advanceTimersByTimeAsync(1500); flushSync();
  expect(document.querySelector('[data-testid="transport-status"]')?.textContent).toBe(HELD_LINE);
  expect(ui.toasts).toHaveLength(0); vi.useRealTimers();
});

// Adopted from Claude's UI-fix re-review PB1–PB6; observation probes now assert.
it('PB1 Space and Escape in a select pause transport', async () => {
  const select = document.createElement('select'); select.innerHTML = '<option>a</option><option>b</option>'; document.body.append(select); select.focus();
  key(select, 'Space'); key(select, 'Escape'); await settle();
  expect(requests.some(u => /rundown\/(?:take|out)$/.test(u))).toBe(false);
});
it('PB2 Ctrl+Shift+Space in a plain field is NEXT STEP, not TAKE & ADVANCE', async () => {
  const input = document.createElement('input'); document.body.append(input); input.focus();
  key(input, 'Space', { ctrlKey: true, shiftKey: true }); await settle();
  expect(requests.filter(u => u.endsWith('/rundown/next-step'))).toHaveLength(1);
  expect(requests.filter(u => u.endsWith('/rundown/take-and-advance'))).toHaveLength(0);
});
// Q1/Q2 adopted from the I5 review; both original probes failed at 0d19aa6.
it.each([0, 25])('PB3/Q1 keyboard Space, Esc, then held TAKE at %i ms keeps the refusal visible after OUT', async heldDelay => {
  vi.useFakeTimers();
  let releaseFirst!: (r: Response) => void;
  configureApi({ fetch: vi.fn(async url => {
    const u = String(url); requests.push(u);
    if (u.endsWith('/rundown/take')) return new Promise<Response>(r => { releaseFirst = r; });
    return json({});
  }) });
  requests.length = 0;
  key(document.body, 'Space'); await vi.advanceTimersByTimeAsync(0);
  key(document.body, 'Escape'); await vi.advanceTimersByTimeAsync(heldDelay); flushSync();
  expect(document.querySelector('[data-testid="transport-status"]')).toBeNull();
  releaseFirst(json({ title: ENGINE_HELD, kind: 'held' }, 409));
  await vi.advanceTimersByTimeAsync(25); flushSync();
  expect(requests.filter(u => /rundown\/(?:take|out)$/.test(u)).map(u => u.split('/').at(-1))).toEqual(['take', 'out']);
  expect(document.querySelector('[data-testid="transport-status"]')?.textContent).toBe(HELD_LINE);
  expect(ui.toasts).toHaveLength(0);
});
it('Q2 hung keyboard TAKE does not block OUT or CLEAR ALL beyond 50 ms of either press', async () => {
  vi.useFakeTimers();
  const wire: { route: string; at: number }[] = [];
  configureApi({ fetch: vi.fn(async url => {
    const route = String(url).split('/').at(-1)!;
    wire.push({ route, at: Date.now() });
    if (route === 'take') return new Promise<Response>(() => {});
    return json({});
  }) });
  key(document.body, 'Space'); await vi.advanceTimersByTimeAsync(0);
  const outAt = Date.now(); key(document.body, 'Escape');
  await vi.advanceTimersByTimeAsync(24);
  expect(wire.map(r => r.route)).toEqual(['take']);
  await vi.advanceTimersByTimeAsync(1);
  expect(wire.map(r => r.route)).toEqual(['take', 'out']);
  const clearAt = Date.now();
  (document.querySelector('[data-testid="key-clear-all"]') as HTMLButtonElement).click();
  await vi.advanceTimersByTimeAsync(0); flushSync();
  expect(wire.map(r => r.route)).toEqual(['take', 'out', 'clear-all']);
  expect(wire[1]!.at - outAt).toBeLessThanOrEqual(50);
  expect(wire[2]!.at - clearAt).toBeLessThanOrEqual(50);
  expect(ui.toasts).toHaveLength(0);
});
it('PB4 held title expires at five seconds without retrying the TAKE', async () => {
  vi.useFakeTimers();
  try {
    const fetch = vi.fn(async () => json({ title: ENGINE_HELD, kind: 'held' }, 409));
    configureApi({ fetch }); key(document.body, 'Space'); await vi.advanceTimersByTimeAsync(0); flushSync();
    await vi.advanceTimersByTimeAsync(4999); flushSync();
    expect(document.querySelector('[data-testid="transport-status"]')).not.toBeNull();
    await vi.advanceTimersByTimeAsync(1); flushSync();
    expect(document.querySelector('[data-testid="transport-status"]')).toBeNull();
    expect(fetch).toHaveBeenCalledTimes(1);
  } finally { vi.useRealTimers(); }
});
it('PB5 no selection: Esc OUTs the graphic on the shown channel', async () => {
  await unmount(instance); resetView(); store.playout!.selected = null;
  store.playout!.channels['1']!.onAir = [{ takeSeq: 7, layer: 4, instanceId: 'api', generation: 1, label: 'API: Ticker', graphicName: 'g', phase: 'loaded', step: 0, stepCount: 1, atEnd: false, journalLen: 0 }];
  instance = mount(PlayoutWorkspace, { target: document.body }); flushSync(); await settle(); requests.length = 0;
  (document.activeElement as HTMLElement)?.blur(); key(document.body, 'Escape'); await settle();
  expect(requests.filter(u => u.endsWith('/rundown/out'))).toHaveLength(1);
});
it('PB6 unchanged selection after a generation bump still OUTs the newest graphic', async () => {
  store.playout!.selected = 'b'; flushSync(); await settle();
  store.generation += 1; flushSync(); await settle(); requests.length = 0;
  (document.activeElement as HTMLElement)?.blur(); key(document.body, 'Escape'); await settle();
  expect(requests.filter(u => u.endsWith('/rundown/out'))).toHaveLength(1);
});
