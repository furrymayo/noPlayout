// @vitest-environment happy-dom
// Adopted from review-r3/ui-u1-probes: P1/P2/P4/P5/P6/P7/P8/P9/P10,
// with wanted-behaviour assertions (the review originally logged most observations).
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { shellActions } from '../lib/actions.svelte.ts';
import { configureApi, resetApi } from '../lib/api.ts';
import { DEFAULT_BINDINGS, install, isFieldElement } from '../lib/hotkeys.ts';
import { applyFrame, resetStore, store } from '../lib/store.svelte.ts';
import type { OnAirEntry, PlayoutSnapshot, Show } from '../lib/types.ts';
import { modalOpen, resetUi, ui } from '../lib/ui.svelte.ts';
import { dispatchKey } from '../shell/keys.ts';
import { resetTransport } from './actions.ts';
import { registerDataFlush } from './data/flush.ts';
import { ensureManifest, loadLibrary, resetLibrary } from './library/library.svelte.ts';
import Playout from './Playout.svelte';
import { resetView, showChannel, view } from './view.svelte.ts';

const item = (id: string, takeId: number, channelId = '1', layer = 3) => ({
  id, takeId, name: id, groupId: null as string | null, graphic: { id: 'g', versionHash: 'h' }, data: {},
  target: { channelId, layer }, liveUpdate: true, mappings: [], pinnedActions: [], links: {}, hiddenActions: [],
});
const doc: Show = { schemaVersion: 2, variables: [], id: 's', name: 'Show', groups: [],
  items: [item('bug', 10, '1', 1), item('l3', 12), item('card', 13, '1', 4)], dataSources: [], takeIdKeys: [] };
const onAir = (): OnAirEntry => ({ ...{ takeSeq: 1 }, layer: 1, instanceId: 'air', generation: 1, label: '10 bug', graphicName: 'Graphic', itemId: 'bug', takeId: 10, phase: 'loaded', step: 0, stepCount: 2, atEnd: false, journalLen: 0 });
const snapshot = (): PlayoutSnapshot => ({ rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 's', name: 'Show', revision: 1 },
  selected: 'bug', tally: [], channels: { '1': { renderer: 'active', onAir: [onAir()] }, '2': { renderer: 'active', onAir: [] } },
  pending: {}, autosave: { state: 'saved' } });
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
let instance: ReturnType<typeof mount> | null;
let uninstall: (() => void) | undefined;
const requests: { url: string; body: Record<string, unknown>; method: string }[] = [];
let responder: (url: string, init?: RequestInit) => Promise<Response>;
const settle = async (ms = 0) => { await new Promise((r) => setTimeout(r, ms)); flushSync(); };
function show() {
  instance = mount(Playout, { target: document.body }); flushSync();
  uninstall = install(window, {
    bindings: DEFAULT_BINDINGS, layout: 'standard', get takeIdKeys() { return store.document?.takeIdKeys ?? []; },
    context: () => ({ screen: 'playout', dialogOpen: modalOpen(), fieldFocused: isFieldElement(document.activeElement) }),
    onKey: (resolved, event) => dispatchKey(resolved, event, {
      actions: shellActions, topDialog: () => ui.dialogs[0] ?? null,
      closeDialog: () => {}, blurActive: () => (document.activeElement as HTMLElement)?.blur(),
    }),
  });
}
function key(code: string, k = code, extra: KeyboardEventInit = {}) {
  (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { code, key: k, bubbles: true, cancelable: true, ...extra })); flushSync();
}
function enter12() { key('Digit1', '1'); key('Digit2', '2'); key('Enter', 'Enter'); }
const posts = (suffix: string) => requests.filter((r) => r.method === 'POST' && r.url.endsWith(suffix));
beforeEach(() => {
  document.body.innerHTML = ''; resetStore(); resetUi(); resetView(); resetLibrary(); requests.length = 0;
  store.epoch = 'e1'; store.document = structuredClone(doc); store.playout = snapshot();
  responder = async (url) => {
    if (url.endsWith('/library')) return json({ graphics: [{ id: 'g', name: 'Graphic', current: 'h', thumbnails: [] }] });
    if (url.endsWith('/library/g')) return json({ manifest: { id: 'g', name: 'Graphic', stepCount: 2 } });
    if (url.endsWith('/restore')) return json({ offer: null });
    if (url.endsWith('/edits')) return json({ revision: 2, affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [] });
    return json({});
  };
  configureApi({ origin: () => 'http://localhost', fetch: vi.fn(async (url, init) => {
    requests.push({ url: String(url), body: init?.body ? JSON.parse(String(init.body)) : {}, method: init?.method ?? 'GET' }); return responder(String(url), init);
  }) });
});
let offFlush: (() => void) | undefined;
afterEach(async () => { offFlush?.(); offFlush = undefined; uninstall?.(); if (instance) await unmount(instance); instance = null; resetTransport(); resetApi(); resetUi(); vi.useRealTimers(); vi.restoreAllMocks(); });

// Adopted from Claude review-r3/uifix2-b-probes C1–C5; observations are assertions.
describe('bounded transport chain review regressions', () => {
  const click = (id: string) => { (document.querySelector(`[data-testid="${id}"]`) as HTMLButtonElement).click(); flushSync(); };
  // Adopted from Claude's pass-4 E1/E2 probes, with both bounds and entry points pinned.
  describe.each(['click', 'keyboard'])('CLEAR ALL via %s', (path) => {
    it.each(['E1 dispatched TAKE', 'E2 cue-queued TAKE'])('%s keeps its dispatch gap, bounded to 50 ms', async (scenario) => {
      const normal = responder;
      const times: { action: string; at: number }[] = [];
      responder = async (url, init) => {
        if (url.includes('/takeid/12/cue')) return new Promise((resolve) => setTimeout(() => resolve(json({})), 300));
        if (url.endsWith('/rundown/take')) {
          times.push({ action: 'take', at: Date.now() });
          return new Promise(() => {});
        }
        if (url.endsWith('/clear-all')) times.push({ action: 'clear-all', at: Date.now() });
        return normal(url, init);
      };
      show(); await settle(); await settle(); requests.length = 0;
      vi.useFakeTimers();
      if (scenario.startsWith('E2')) enter12();
      key('Space', ' ');
      await vi.advanceTimersByTimeAsync(scenario.startsWith('E2') ? 305 : 1);
      expect(posts('/rundown/take')).toHaveLength(1);
      if (path === 'click') click('key-clear-all');
      else key('Escape', 'Escape', { shiftKey: true });
      await vi.advanceTimersByTimeAsync(100);
      expect(posts('/clear-all')).toHaveLength(1);
      expect(times.map((t) => t.action)).toEqual(['take', 'clear-all']);
      const gap = times[1]!.at - times[0]!.at;
      expect(gap).toBeGreaterThanOrEqual(25);
      expect(gap).toBeLessThanOrEqual(50);
      expect(ui.toasts).toEqual([]);
    });
  });
  it.each(['held', 'hung'])('C1/C2 OUT and CLEAR ALL dispatch within 50 ms after a %s TAKE', async (kind) => {
    const normal = responder;
    const sleep = vi.fn(() => new Promise<void>(() => {}));
    configureApi({ sleep });
    responder = async (url, init) => url.endsWith('/rundown/take')
      ? kind === 'hung' ? new Promise<Response>(() => {}) : new Response(JSON.stringify({ title: 'Channel 1 is held.', kind: 'held' }), {
        status: 409, headers: { 'content-type': 'application/problem+json', 'retry-after': '1' },
      }) : normal(url, init);
    show(); await settle(); await settle(); requests.length = 0;
    vi.useFakeTimers();
    key('Space', ' '); await vi.advanceTimersByTimeAsync(0);
    key('Escape');
    await vi.advanceTimersByTimeAsync(25);
    expect(posts('/out')).toHaveLength(1);
    click('key-clear-all');
    await vi.advanceTimersByTimeAsync(25);
    expect(requests.filter((r) => r.method === 'POST').map((r) => r.url.split('/').at(-1))).toEqual(['take', 'out', 'clear-all']);
    expect(sleep).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1500);
    expect(posts('/take')).toHaveLength(1);
  });
  it('a refused TAKE held title clears at the next press, before its data flush dispatches', async () => {
    const normal = responder;
    let takes = 0;
    responder = async (url, init) => url.endsWith('/rundown/take') && takes++ === 0
      ? json({ title: 'Channel 1 is held.', kind: 'held' }, 409) : normal(url, init);
    show(); await settle(); await settle(); requests.length = 0;
    vi.useFakeTimers();
    key('Space', ' '); await vi.advanceTimersByTimeAsync(0); flushSync();
    expect(document.querySelector('[data-testid="transport-status"]')?.textContent).toBe('Not sent: settings for Channel 1 are being applied. Try again in a moment.');
    let finish!: (failed: number) => void;
    offFlush = registerDataFlush(() => new Promise((resolve) => { finish = resolve; }));
    key('Space', ' ');
    expect(document.querySelector('[data-testid="transport-status"]')).toBeNull();
    expect(posts('/rundown/take')).toHaveLength(1);
    finish(0); await vi.advanceTimersByTimeAsync(0); flushSync();
    expect(posts('/rundown/take')).toHaveLength(2);
    expect(document.querySelector('[data-testid="transport-status"]')).toBeNull();
    expect(ui.toasts).toEqual([]);
  });
  it('a cue answered after the 500 ms hold cannot send its queued TAKE after CLEAR ALL', async () => {
    let resolve!: (r: Response) => void; const normal = responder;
    responder = async (url, init) => url.includes('/takeid/12/cue') ? new Promise((r) => { resolve = r; }) : normal(url, init);
    show(); await settle(); requests.length = 0; vi.useFakeTimers();
    enter12(); key('Space', ' '); click('key-clear-all');
    await vi.advanceTimersByTimeAsync(500);
    expect(posts('/clear-all')).toHaveLength(1);
    resolve(json({})); await vi.advanceTimersByTimeAsync(50);
    expect(posts('/take')).toHaveLength(0);
  });
  it('C3 a rejected data flush drops TAKE, reports failure and releases CLEAR ALL', async () => {
    show(); await settle(); await settle(); requests.length = 0;
    offFlush = registerDataFlush(() => Promise.reject(new Error('flush blew up')));
    key('Space', ' '); await settle(); click('key-clear-all'); await settle();
    expect(posts('/take')).toHaveLength(0);
    expect(posts('/clear-all')).toHaveLength(1);
    expect(ui.toasts).toHaveLength(1);
  });
  it('C4 a refused Add releases its layer reservation', async () => {
    let n = 0; const normal = responder;
    responder = async (url, init) => url.endsWith('/edits') && n++ === 0 ? json({ title: 'Refused.', kind: 'invalid' }, 422) : normal(url, init);
    show(); await settle(); await settle();
    for (let i = 0; i < 2; i++) {
      click('rundown-add'); click('picker-card'); click('picker-add'); await settle(); await settle();
    }
    expect(posts('/edits').map((r) => (r.body.items as { target: { layer: number } }[])[0]!.target.layer)).toEqual([2, 2]);
    expect(ui.toasts.some((t) => t.text === 'Refused.')).toBe(true);
  });
  it.each(['digits', 'Backspace'])('C5 12 Enter Space then %s still takes 12, not the edited entry', async (edit) => {
    let resolve!: (r: Response) => void; const normal = responder;
    let selectedTakeId = 10;
    const aired: number[] = [];
    responder = async (url, init) => {
      if (url.includes('/takeid/12/cue')) return new Promise((r) => { resolve = r; });
      if (url.endsWith('/rundown/take')) aired.push(selectedTakeId);
      return normal(url, init);
    };
    show(); await settle(); requests.length = 0;
    enter12(); key('Space', ' ');
    if (edit === 'digits') { key('Digit1', '1'); key('Digit3', '3'); } else key('Backspace');
    await settle(); expect(posts('/take')).toHaveLength(0);
    selectedTakeId = 12;
    resolve(json({})); await settle(); await settle();
    expect(requests.filter((r) => r.method === 'POST').map((r) => r.url.split('/').slice(-2).join('/'))).toEqual(['12/cue', 'rundown/take']);
    expect(aired).toEqual([12]);
    expect(document.querySelector('[data-testid="takeid-status"]')?.textContent?.trim()).toBe(edit === 'digits' ? 'Typed 13 · not cued' : 'Type a number');
  });
});

// Adopted from review-r3/uifix3-b-probes D1–D7; observations are assertions.
describe('pass 3 bounded queue regressions', () => {
  const clickClear = () => { (document.querySelector('[data-testid="key-clear-all"]') as HTMLButtonElement).click(); flushSync(); };
  async function start() { show(); await settle(); await settle(); requests.length = 0; vi.useFakeTimers(); }
  it('D1 expires the queued slot so a Space re-press at 700 ms sends exactly one TAKE', async () => {
    let resolve!: (r: Response) => void; const normal = responder;
    responder = async (url, init) => url.includes('/takeid/12/cue') ? new Promise((r) => { resolve = r; }) : normal(url, init);
    await start(); enter12(); key('Space', ' ');
    await vi.advanceTimersByTimeAsync(700); key('Space', ' ');
    await vi.advanceTimersByTimeAsync(300); resolve(json({}));
    await vi.advanceTimersByTimeAsync(600);
    expect(posts('/take')).toHaveLength(1);
    expect(ui.toasts.filter((t) => t.text === "TAKE not sent: noPlayout wasn't ready in time. Press TAKE again.")).toHaveLength(1);
  });
  it('D2 a lone expired TAKE shows the provisional wording exactly once', async () => {
    let resolve!: (r: Response) => void; const normal = responder;
    responder = async (url, init) => url.includes('/takeid/12/cue') ? new Promise((r) => { resolve = r; }) : normal(url, init);
    await start(); enter12(); key('Space', ' ');
    await vi.advanceTimersByTimeAsync(600); resolve(json({})); await vi.advanceTimersByTimeAsync(100);
    expect(posts('/take')).toHaveLength(0);
    expect(ui.toasts.map((t) => t.text)).toEqual(["TAKE not sent: noPlayout wasn't ready in time. Press TAKE again."]);
  });
  it.each([false, true])('D3/D4 CLEAR ALL drops every unsent queued entry within 50 ms (stacked=%s)', async (stacked) => {
    const normal = responder;
    responder = async (url, init) => url.endsWith('/cue') ? new Promise(() => {}) : normal(url, init);
    await start(); enter12(); key('Space', ' ');
    if (stacked) { key('Digit1', '1'); key('Digit3', '3'); key('Enter', 'Enter'); key('Space', ' '); }
    key('Escape'); clickClear();
    await vi.advanceTimersByTimeAsync(50);
    expect(posts('/clear-all')).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(2000);
    expect(requests.filter((r) => r.method === 'POST').map((r) => r.url.split('/').slice(-2).join('/'))).toEqual(['12/cue', 'rundown/clear-all']);
    expect(ui.toasts).toHaveLength(0);
  });
  it('D6 CLEAR ALL preempts a 300 ms flush and queued OUT without a late TAKE', async () => {
    await start();
    offFlush = registerDataFlush(() => new Promise((r) => setTimeout(() => r(0), 300)));
    key('Space', ' '); key('Escape'); clickClear();
    await vi.advanceTimersByTimeAsync(50); expect(posts('/clear-all')).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(950);
    expect(requests.filter((r) => r.method === 'POST').map((r) => r.url.split('/').at(-1))).toEqual(['clear-all']);
  });
  it('D7 cue answers at 400 ms then flushes: no TAKE after CLEAR ALL', async () => {
    const normal = responder;
    responder = async (url, init) => url.includes('/takeid/12/cue') ? new Promise((r) => setTimeout(() => r(json({})), 400)) : normal(url, init);
    await start();
    offFlush = registerDataFlush(() => new Promise((r) => setTimeout(() => r(0), 300)));
    enter12(); key('Space', ' '); clickClear();
    await vi.advanceTimersByTimeAsync(50); expect(posts('/clear-all')).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1450);
    expect(posts('/take')).toHaveLength(0);
    expect(posts('/clear-all')).toHaveLength(1);
  });
  it('D7 CLEAR ALL during the post-cue flush invalidates the prepared TAKE', async () => {
    const normal = responder;
    responder = async (url, init) => url.includes('/takeid/12/cue') ? new Promise((r) => setTimeout(() => r(json({})), 400)) : normal(url, init);
    await start();
    const flush = vi.fn(() => new Promise<number>((r) => setTimeout(() => r(0), 300)));
    offFlush = registerDataFlush(flush);
    enter12(); key('Space', ' ');
    await vi.advanceTimersByTimeAsync(450); expect(flush).toHaveBeenCalledTimes(1);
    key('Escape', 'Escape', { shiftKey: true });
    await vi.advanceTimersByTimeAsync(50); expect(posts('/clear-all')).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1000); expect(posts('/take')).toHaveLength(0);
  });
  it('D5 a flush beyond the 500 ms bound drops TAKE and toasts even without CLEAR ALL', async () => {
    await start();
    offFlush = registerDataFlush(() => new Promise((r) => setTimeout(() => r(0), 700)));
    key('Space', ' ');
    await vi.advanceTimersByTimeAsync(1000);
    expect(posts('/take')).toHaveLength(0);
    expect(ui.toasts.map((t) => t.text)).toEqual(["TAKE not sent: noPlayout wasn't ready in time. Press TAKE again."]);
  });
});

// Adopted from Claude review-r3/uifix-b-probes/zz-b-playout.mount.test.ts.
describe('slice B re-review Playout probes', () => {
  it.each(['take', 'take-and-advance'])('B4 pending Take ID cue has one queued slot shared by Space and %s click', async (button) => {
    let resolve!: (r: Response) => void; const normal = responder;
    responder = async (url, init) => url.includes('/takeid/12/cue') ? new Promise((r) => { resolve = r; }) : normal(url, init);
    show(); await settle(); enter12(); key('Space', ' ');
    (document.querySelector(`[data-testid="key-${button}"]`) as HTMLButtonElement).click(); await settle();
    expect(posts('/take')).toHaveLength(0); expect(posts('/take-and-advance')).toHaveLength(0);
    resolve(json({})); await settle(); await settle();
    expect(posts(button === 'take' ? '/take' : '/take-and-advance')).toHaveLength(1);
    expect(posts('/take').length + posts('/take-and-advance').length).toBe(1);
  });
  it('B4 ordered cue, queued TAKE, OUT does not erase the earlier TAKE', async () => {
    let resolve!: (r: Response) => void; const normal = responder;
    responder = async (url, init) => url.includes('/takeid/12/cue') ? new Promise((r) => { resolve = r; }) : normal(url, init);
    show(); await settle(); enter12(); key('Space', ' '); key('Escape', 'Escape'); await settle();
    expect(posts('/out')).toHaveLength(0);
    resolve(json({})); await settle(); await settle();
    expect(requests.filter((r) => r.method === 'POST').map((r) => r.url.split('/').at(-1))).toEqual(['cue', 'take', 'out']);
  });
  it('B4b refused cue drops the shared queued TAKE, shows failure and leaves an empty zone', async () => {
    let resolve!: (r: Response) => void; const normal = responder;
    responder = async (url, init) => url.includes('/takeid/12/cue') ? new Promise((r) => { resolve = r; }) : normal(url, init);
    show(); await settle(); enter12(); key('Space', ' ');
    resolve(json({ title: 'Channel 1 is not running.', kind: 'conflict' }, 409)); await settle(); await settle();
    expect(posts('/take')).toHaveLength(0); expect(ui.toasts.some((t) => t.text === 'Channel 1 is not running.')).toBe(true);
    expect(document.querySelector('[data-testid="takeid-status"]')?.textContent?.trim()).toBe('Type a number');
  });
  it('B6 memoised rows follow tally and on-air step changes', async () => {
    show(); await settle(); await settle();
    const row = (id: string) => document.querySelector(`[data-item-id="${id}"]`)!;
    applyFrame({ epoch: 'e1', rev: 2, kind: 'tally', payload: { items: [{ itemId: 'l3', takeId: 12, name: 'l3', onAir: [], cued: [{ channel: '1', layer: 3 }] }], selected: 'bug' } }); flushSync();
    expect(row('l3').querySelector('[data-testid="row-tag"]')).not.toBeNull();
    applyFrame({ epoch: 'e1', rev: 3, kind: 'tally', payload: { items: [{ itemId: 'bug', takeId: 10, name: 'bug', onAir: [{ channel: '1', layer: 1 }], cued: [] }], selected: 'bug' } }); flushSync();
    const before = row('bug').querySelector('[data-testid="row-meta"]')?.textContent;
    applyFrame({ epoch: 'e1', rev: 4, kind: 'channels', payload: { channels: { '1': { renderer: 'active', onAir: [{ ...onAir(), step: 1 }] }, '2': { renderer: 'active', onAir: [] } } } }); flushSync();
    expect(row('bug').querySelector('[data-testid="row-meta"]')?.textContent).not.toBe(before);
    expect(row('l3').querySelector('[data-testid="row-tag"]')).toBeNull();
    applyFrame({ epoch: 'e1', rev: 5, kind: 'channels', payload: { channels: { '1': { renderer: 'active', onAir: [] }, '2': { renderer: 'active', onAir: [] } } } }); flushSync();
    applyFrame({ epoch: 'e1', rev: 6, kind: 'tally', payload: { items: [], selected: 'bug' } }); flushSync();
    // Selection remains bug, so its off-air tag returns to PVW (derive.ts selected fallback).
    expect(row('bug').querySelector('[data-testid="row-tag"]')?.textContent?.trim()).toBe('PVW');
  });
  it('B7 after an acknowledged cue, a remote selection is the next arrow origin', async () => {
    show(); await settle(); requests.length = 0; key('ArrowDown'); await settle();
    applyFrame({ epoch: 'e1', rev: 2, kind: 'tally', payload: { items: [], selected: 'card' } }); flushSync(); await settle();
    key('ArrowUp'); await settle();
    expect(posts('/cue').map((r) => r.url.split('/').at(-2))).toEqual(['l3', 'l3']);
  });
  it('B7 a remote selection before the cue answer also retires the requested origin', async () => {
    let resolve!: (r: Response) => void; const normal = responder;
    responder = async (url, init) => url.endsWith('/items/l3/cue') && !resolve ? new Promise((r) => { resolve = r; }) : normal(url, init);
    show(); await settle(); key('ArrowDown');
    applyFrame({ epoch: 'e1', rev: 2, kind: 'tally', payload: { items: [], selected: 'card' } }); flushSync();
    resolve(json({})); await settle(); key('ArrowUp'); await settle();
    expect(posts('/cue').map((r) => r.url.split('/').at(-2))).toEqual(['l3', 'l3']);
  });
  it.each([false, true])('B9 generation reset follows the unchanged selected item/channel pair again (replace objects=%s)', async (replaceObjects) => {
    store.document!.items[1]!.target.channelId = '2'; store.playout!.selected = 'l3';
    show(); await settle(); expect(view.channel).toBe('2');
    store.generation++;
    if (replaceObjects) { store.document = JSON.parse(JSON.stringify(store.document!)); store.playout = { ...snapshot(), selected: 'l3' }; }
    flushSync(); await settle();
    expect(view.channel).toBe('2');
  });
  it('B10 remote group expansion drops the local override before the first collapse click', async () => {
    store.document!.groups = [{ id: 'half', name: 'Half', collapsed: true }]; store.document!.items[1]!.groupId = 'half';
    show(); await settle(); store.playout!.selected = 'l3'; flushSync(); await settle();
    store.document = { ...JSON.parse(JSON.stringify(store.document!)), groups: [{ id: 'half', name: 'Half', collapsed: false }] }; flushSync(); requests.length = 0;
    (document.querySelector('[data-testid="rundown-group"]') as HTMLElement).click(); await settle();
    expect(posts('/edits')).toHaveLength(1); expect(posts('/edits')[0]?.body).toEqual({ op: 'collapseGroup', groupId: 'half', collapsed: true });
  });
  it.each([false, true])('B11 two unanswered Adds reserve different free layers (only L1 occupied=%s)', async (onlyL1) => {
    if (onlyL1) store.document!.items = [store.document!.items[0]!];
    let resolve!: (r: Response) => void; const normal = responder;
    responder = async (url, init) => url.endsWith('/edits') && !resolve ? new Promise((r) => { resolve = r; }) : normal(url, init);
    show(); await settle(); await settle();
    for (let i = 0; i < 2; i++) {
      (document.querySelector('[data-testid="rundown-add"]') as HTMLButtonElement).click(); flushSync();
      (document.querySelector('[data-testid="picker-card"]') as HTMLElement).click(); flushSync();
      (document.querySelector('[data-testid="picker-add"]') as HTMLButtonElement).click(); await settle();
    }
    const layers = posts('/edits').map((r) => (r.body.items as { target: { layer: number } }[])[0]!.target.layer);
    resolve(json({ revision: 2, affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [] })); await settle();
    expect(layers).toEqual(onlyL1 ? [2, 3] : [2, 5]);
  });
});

describe('Playout review regressions', () => {
  it.each([false, true])('P1 Enter leaves digits and queues transport until cue acknowledgement (advance=%s)', async (shiftKey) => {
    let resolve!: (r: Response) => void; const normal = responder;
    responder = async (url, init) => url.includes('/takeid/12/cue') ? new Promise((r) => { resolve = r; }) : normal(url, init);
    show(); await settle(); enter12();
    expect(document.querySelector('[data-testid="takeid-status"]')?.textContent).toContain('cueing 12…');
    key('Space', ' ', { shiftKey }); expect(posts(shiftKey ? '/take-and-advance' : '/take')).toHaveLength(0);
    resolve(json({})); await settle();
    expect(posts(shiftKey ? '/take-and-advance' : '/take')).toHaveLength(1);
    expect(document.body.textContent).not.toContain('Space ignored');
  });
  it('P1 refused cue drops the queued TAKE and reports failure', async () => {
    let resolve!: (r: Response) => void; const normal = responder;
    responder = async (url, init) => url.includes('/takeid/12/cue') ? new Promise((r) => { resolve = r; }) : normal(url, init);
    show(); await settle(); enter12(); key('Space', ' ');
    resolve(json({ title: 'Cue refused.', kind: 'failed' }, 500)); await settle();
    expect(posts('/take')).toHaveLength(0); expect(ui.toasts.some((t) => t.text === 'Cue refused.')).toBe(true);
  });
  it('P2 Esc immediately after Enter sends OUT, never spends Esc on submitted digits', async () => {
    show(); await settle(); enter12(); key('Escape', 'Escape'); await settle();
    expect(posts('/out')).toHaveLength(1); expect(posts('/out')[0]?.body).toEqual({ selector: { by: 'item', itemId: 'bug' } });
  });
  it('P7 accepted cue without matching tally expires to empty after 2 seconds', async () => {
    show(); await settle(); enter12(); await settle();
    await settle(2050);
    expect(document.querySelector('[data-testid="takeid-status"]')?.textContent?.trim()).toBe('Type a number');
    key('Space', ' '); await settle(); expect(posts('/take')).toHaveLength(1);
  });
  it('P5 pin survives document replacement, but selection channel changes release it', async () => {
    show(); await settle(); showChannel('2'); flushSync();
    store.document = { ...structuredClone(doc), name: 'Renamed' }; flushSync();
    expect(view.channel).toBe('2'); expect(view.channelPinned).toBe(true);
    store.document.items[0]!.target.channelId = '2'; flushSync(); expect(view.channelPinned).toBe(false);
  });
  it('P8 fast down/down steps from the requested cue before tally arrives', async () => {
    let finish!: (r: Response) => void; const normal = responder;
    responder = async (url, init) => url.endsWith('/items/l3/cue') ? new Promise((r) => { finish = r; }) : normal(url, init);
    show(); await settle(); vi.useFakeTimers(); key('ArrowDown'); key('ArrowDown');
    await vi.advanceTimersByTimeAsync(24);
    expect(posts('/cue').map((r) => r.url.split('/').at(-2))).toEqual(['l3']);
    await vi.advanceTimersByTimeAsync(1);
    // The second cue dispatches at 25 ms without waiting for the first network answer.
    expect(posts('/cue').map((r) => r.url.split('/').at(-2))).toEqual(['l3', 'card']);
    finish(json({})); await vi.advanceTimersByTimeAsync(0);
    expect(posts('/cue').map((r) => r.url.split('/').at(-2))).toEqual(['l3', 'card']);
  });
  it('P4 channels frames do not scroll, selection and group expansion do', async () => {
    const scroll = vi.fn();
    Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable: true, value: scroll });
    show(); await settle(); scroll.mockClear();
    for (let rev = 2; rev < 12; rev++) { applyFrame({ epoch: 'e1', rev, kind: 'channels', payload: { channels: snapshot().channels } }); flushSync(); }
    expect(scroll).not.toHaveBeenCalled(); store.playout!.selected = 'l3'; flushSync(); expect(scroll).toHaveBeenCalledTimes(1);
    store.document!.groups = [{ id: 'half', name: 'Half', collapsed: true }];
    store.document!.items[1]!.groupId = 'half'; flushSync(); scroll.mockClear();
    store.document!.groups[0]!.collapsed = false; flushSync(); expect(scroll).toHaveBeenCalledTimes(1);
  });
  it('D12 cues expand groups only in the view, never in show edits or undo history', async () => {
    store.document!.groups = [{ id: 'half', name: 'Half', collapsed: true }]; store.document!.items[1]!.groupId = 'half';
    show(); await settle(); store.playout!.selected = 'l3'; flushSync(); await settle();
    expect(document.querySelector('[data-item-id="l3"]')).not.toBeNull();
    expect(posts('/edits')).toHaveLength(0); expect(store.document!.groups[0]!.collapsed).toBe(true);
  });
  it('P6 caches missing manifests until library reload', async () => {
    const normal = responder; responder = async (url, init) => url.endsWith('/library/gone') ? json({ kind: 'notFound', title: 'Missing' }, 404) : normal(url, init);
    await ensureManifest('gone'); await ensureManifest('gone');
    expect(requests.filter((r) => r.url.endsWith('/library/gone'))).toHaveLength(1);
    await loadLibrary(); await ensureManifest('gone'); expect(requests.filter((r) => r.url.endsWith('/library/gone'))).toHaveLength(2);
  });
  it('P9 obsolete restore offer is dismissed on 404 and transport resumes', async () => {
    store.playout!.restoreOffer = { channels: [] }; const normal = responder;
    responder = async (url, init) => url.endsWith('/restore') && init?.method === 'POST' ? json({ kind: 'notFound', code: 'NO_RESTORE_OFFER', title: 'There is nothing to restore.' }, 404) : normal(url, init);
    show(); await settle(); (document.querySelector('[data-testid="restore-accept"]') as HTMLButtonElement).click(); await settle();
    expect(document.querySelector('[data-testid="restore-prompt"]')).toBeNull();
    (document.activeElement as HTMLElement)?.blur(); key('Space', ' '); await settle(); expect(posts('/take')).toHaveLength(1);
  });
  it('D19 a restore event outranks an older in-flight GET', async () => {
    let resolve!: (r: Response) => void; const normal = responder; store.engine.origin = 'http://localhost';
    responder = async (url, init) => url.endsWith('/restore') ? new Promise((r) => { resolve = r; }) : normal(url, init);
    show(); await settle(); applyFrame({ epoch: 'e1', rev: 2, kind: 'restore', payload: { answered: true } }); flushSync();
    resolve(json({ offer: { channels: [] } })); await settle(); expect(document.querySelector('[data-testid="restore-prompt"]')).toBeNull();
  });
  it.each([
    ['Space', ' ', {}, '/take'], ['Space', ' ', { shiftKey: true }, '/take-and-advance'],
    ['ArrowRight', 'ArrowRight', {}, '/next-step'], ['Escape', 'Escape', {}, '/out'],
    ['Escape', 'Escape', { shiftKey: true }, '/clear-all'], ['ArrowDown', 'ArrowDown', {}, '/cue'], ['ArrowUp', 'ArrowUp', {}, '/cue'],
  ] as const)('D20 shell keyboard table: %s %s %j -> %s once, without a dialog', async (code, k, modifiers, suffix) => {
    if (code === 'ArrowUp') store.playout!.selected = 'l3';
    show(); await settle(); requests.length = 0; key(code, k, modifiers); await settle();
    expect(posts(suffix)).toHaveLength(1); expect(ui.dialogs).toEqual([]);
  });
  it.each([false, true])('D13 Add uses the lowest unused layer or L1 if full (full=%s)', async (full) => {
    store.document!.items[0]!.target = { channelId: '2', layer: 1 };
    store.document!.items[1]!.target = { channelId: '2', layer: 3 };
    if (full) store.document!.items = Array.from({ length: 20 }, (_, i) => item(`layer-${i + 1}`, i + 1, '2', i + 1));
    show(); await settle(); showChannel('2'); flushSync();
    (document.querySelector('[data-testid="rundown-add"]') as HTMLButtonElement).click(); flushSync();
    (document.querySelector('[data-testid="picker-card"]') as HTMLElement).click(); flushSync();
    (document.querySelector('[data-testid="picker-add"]') as HTMLButtonElement).click(); await settle();
    expect(posts('/edits')[0]?.body).toMatchObject({ op: 'add', items: [{ target: { channelId: '2', layer: full ? 1 : 2 } }] });
  });
  it('P10 measures 300 rows across 100 channels frames', async () => {
    store.document = { ...structuredClone(doc), items: Array.from({ length: 300 }, (_, i) => item(`it${i}`, i + 1, i % 2 ? '2' : '1', i % 9 + 1)) };
    store.playout!.selected = 'it150'; show(); await settle(); await settle(); const t0 = performance.now();
    for (let rev = 2; rev < 102; rev++) {
      applyFrame({ epoch: 'e1', rev, kind: 'channels', payload: { channels: { '1': { renderer: 'active', onAir: [{ ...onAir(), itemId: 'it0', step: rev % 2 }] }, '2': { renderer: 'active', onAir: [] } } } }); flushSync();
    }
    const ms = performance.now() - t0; console.log(`P10: 300 rows x 100 frames: ${ms.toFixed(1)} ms total; ${(ms / 100).toFixed(2)} ms/frame (happy-dom)`);
    expect(document.querySelectorAll('[data-item-id]')).toHaveLength(300);
    // Measurement only (no time assertion); slow CI runners (macos-x64) need more than 5 s.
  }, 60_000);
});
