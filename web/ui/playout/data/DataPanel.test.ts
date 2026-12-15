// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import { transportStatus } from '../../lib/transport-status.svelte.ts';
import { DEFAULT_BINDINGS, install, isFieldElement } from '../../lib/hotkeys.ts';
import { shellActions } from '../../lib/actions.svelte.ts';
import { resetStore, store } from '../../lib/store.svelte.ts';
import type { OgrafManifest, PlayoutSnapshot, RundownItem, Show } from '../../lib/types.ts';
import { resetUi, ui } from '../../lib/ui.svelte.ts';
import DataPanel from './DataPanel.svelte';
import { forget, manifests } from './manifests.svelte.ts';
import * as schemaModel from './schema-form/model.ts';

const item = (over: Partial<RundownItem> = {}): RundownItem => ({
  id: 'item-10', takeId: 10, name: 'Scorebug', groupId: null,
  graphic: { id: 'g1', versionHash: 'h' }, data: { score: 0, name: 'Home' },
  target: { channelId: '1', layer: 1 }, liveUpdate: true, mappings: [], pinnedActions: [], links: {}, hiddenActions: [], ...over,
});
const manifest: OgrafManifest = {
  id: 'scorebug', name: 'Scorebug',
  schema: { type: 'object', properties: { score: { type: 'integer', minimum: 0, default: 0 }, name: { type: 'string', default: 'Home' } } },
  customActions: [{ id: 'startClock', name: 'Start clock' }, { id: 'setClock', name: 'Set clock', schema: { type: 'object', properties: { clock: { type: 'string' } } } }],
};
let instance: ReturnType<typeof mount> | null = null;
let requests: { url: string; body: unknown; method: string }[] = [];
function seed(onAir = false, frozen = false) {
  store.settings.document = { channels: [{ id: '1', name: 'Main' }] } as never;
  store.document = { schemaVersion: 2, variables: [], id: 'show', name: 'Show', groups: [], items: [item({ liveUpdate: !frozen })], dataSources: [], takeIdKeys: [] };
  store.playout = {
    rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 'show', name: 'Show', revision: 1 }, selected: 'item-10',
    tally: [{ itemId: 'item-10', takeId: 10, name: 'Scorebug', onAir: onAir ? [{ channel: '1', layer: 1 }] : [], cued: ['1'] }],
    channels: { '1': { renderer: 'active', onAir: [] } }, pending: frozen ? { 'item-10': ['score', 'name'] } : {}, autosave: { state: 'saved' },
  };
  manifests.g1 = { state: 'ready', manifest };
}
function show() { instance = mount(DataPanel, { target: document.body }); flushSync(); }
function field(key: string) { return document.querySelector(`[data-testid="field-${key}"] input`) as HTMLInputElement; }
function type(key: string, value: string) {
  const input = field(key); input.focus(); input.value = value;
  input.dispatchEvent(new Event('input', { bubbles: true })); flushSync();
}
async function settle(ms = 0) { await vi.advanceTimersByTimeAsync(ms); flushSync(); }
function changeData(data: Record<string, unknown>) {
  const doc = JSON.parse(JSON.stringify(store.document)) as Show;
  doc.items[0]!.data = data; store.document = doc; flushSync();
}
let stopKeys: () => void;
beforeEach(() => {
  stopKeys = install(window, { context: () => ({ screen: 'playout', dialogOpen: !!ui.dialogs.length, fieldFocused: isFieldElement(document.activeElement) }), bindings: DEFAULT_BINDINGS, layout: 'standard', onKey: (resolved) => {
    if (resolved.kind === 'action' && resolved.action === 'sendPending') shellActions.sendPending?.();
  } });
  vi.useFakeTimers(); resetStore(); resetApi(); resetUi(); forget(); requests = []; document.body.innerHTML = '';
  configureApi({ origin: () => 'http://localhost:8686', token: () => 'fixture', fetch: async (url, init) => {
    requests.push({ url: String(url), body: init?.body ? JSON.parse(String(init.body)) : null, method: init?.method ?? 'GET' });
    if (String(url).endsWith('/library/g1')) return new Response(JSON.stringify({ manifest }), { status: 200, headers: { 'content-type': 'application/json' } });
    return new Response(JSON.stringify({ revision: 2, affectedItems: [], removedItems: [], insertedItems: [], orderChanged: false }), { status: 200 });
  } });
});
afterEach(() => { stopKeys(); if (instance) unmount(instance); instance = null; vi.restoreAllMocks(); vi.useRealTimers(); });

describe('DataPanel mount and request boundaries', () => {
  it.each([false, true])('Reset sends resetData with defaults, never setData (onAir=%s)', async (onAir) => {
    seed(onAir); changeData({ score: 44, name: 'Edited' }); show();
    (document.querySelector('button[aria-haspopup="menu"]') as HTMLButtonElement).click(); flushSync();
    (document.querySelector('[data-testid="reset-defaults"]') as HTMLButtonElement).click(); await settle();
    if (onAir) {
      expect(ui.dialogs).toHaveLength(1);
      expect(requests).toHaveLength(0);
      ui.dialogs[0]!.resolve({ button: 'reset' }); await settle();
    } else expect(ui.dialogs).toHaveLength(0);
    expect(requests.map(r => ({ method: r.method, route: r.url.split('/').slice(-2).join('/'), body: r.body }))).toEqual([
      { method: 'POST', route: 'rundown/edits', body: { op: 'resetData', itemId: 'item-10', data: { score: 0, name: 'Home' } } },
    ]);
    expect(requests.some(r => (r.body as { op?: string } | null)?.op === 'setData')).toBe(false);
  });
  it.each([false, true].flatMap(onAir => [false, true].map(frozen => ({ onAir, frozen }))))(
    'all-linked Reset is disabled and inert (onAir=$onAir, frozen=$frozen)', async ({ onAir, frozen }) => {
      seed(onAir, frozen);
      store.document!.items[0]!.links = {
        score: { variableId: 'score', format: 'identity' }, name: { variableId: 'home', format: 'as-is' },
      };
      show();
      (document.querySelector('button[aria-haspopup="menu"]') as HTMLButtonElement).click(); flushSync();
      const reset = document.querySelector('[data-testid="reset-defaults"]') as HTMLButtonElement;
      // Exercise the click even on the RED implementation before asserting disabled state.
      reset.click(); await settle();
      expect({ disabled: reset.disabled, title: reset.title, requests, dialogs: ui.dialogs.length, toasts: ui.toasts.length }).toEqual({
        disabled: true, title: 'All fields are linked to show variables. Nothing to reset.', requests: [], dialogs: 0, toasts: 0,
      });
    },
  );
  it('counts hidden schema fields, not the number of links, when disabling Reset', async () => {
    seed();
    store.document!.items[0]!.links = { score: { variableId: 'score', format: 'identity' } };
    manifests.g1 = { state: 'ready', manifest: { ...manifest, schema: { type: 'object', properties: {
      score: { type: 'integer', default: 0 }, name: { type: 'string', default: 'Home', hidden: true },
    } } } };
    show();
    (document.querySelector('button[aria-haspopup="menu"]') as HTMLButtonElement).click(); flushSync();
    const reset = document.querySelector('[data-testid="reset-defaults"]') as HTMLButtonElement;
    expect(reset.disabled).toBe(false);
    expect(reset.title).toBe('');
    store.document!.items[0]!.links.name = { variableId: 'home', format: 'as-is' }; flushSync();
    expect(reset.disabled).toBe(true);
    expect(reset.title).toBe('All fields are linked to show variables. Nothing to reset.');
    delete store.document!.items[0]!.links.name; flushSync();
    expect(reset.disabled).toBe(false);
    expect(reset.title).toBe('');
    reset.click(); await settle();
    expect(requests.map(r => r.body)).toEqual([{ op: 'resetData', itemId: 'item-10', data: { score: 0, name: 'Home' } }]);
    expect(ui.toasts.map(t => t.text)).toEqual(["Scorebug reset to the graphic's defaults · linked fields unchanged · Ctrl+Z undoes"]);
  });
  it('shows RESET_FAILED with the cause for an unexpected client error', async () => {
    seed(); show();
    vi.spyOn(schemaModel, 'defaultsOf').mockImplementationOnce(() => { throw new TypeError('Defaults failed unexpectedly'); });
    (document.querySelector('button[aria-haspopup="menu"]') as HTMLButtonElement).click(); flushSync();
    (document.querySelector('[data-testid="reset-defaults"]') as HTMLButtonElement).click(); await settle();
    expect(ui.toasts.map(t => ({ text: t.text, tone: t.tone, lines: t.lines }))).toEqual([
      { text: "Couldn't reset Scorebug to the graphic's defaults", tone: 'error', lines: ['Defaults failed unexpectedly'] },
    ]);
    expect(requests).toHaveLength(0);
    expect(store.document!.items[0]!.data).toEqual({ score: 0, name: 'Home' });
  });
  it.each([[false, false, 'CUED', 'Not on air yet'], [true, false, 'ON AIR', 'changes go live'], [true, true, 'ON AIR', '']])(
    'header onAir=%s frozen=%s', (onAir, frozen, chip, sub) => {
      seed(onAir, frozen); show();
      expect(document.querySelector('[data-testid="data-title"]')?.textContent).toBe('10 Scorebug');
      expect(document.querySelector('[data-testid="data-chip"]')?.textContent).toBe(chip);
      expect(document.querySelector('[data-testid="data-sub"]')?.textContent ?? '').toBe(sub);
      expect(!!document.querySelector('[data-testid="frozen-chip"]')).toBe(frozen);
      expect((document.querySelector('[data-testid="action-startClock"]') as HTMLButtonElement).disabled).toBe(!onAir);
    });
  it('echoes immediately, debounces per field for 150 ms, holds only remote focused changes until blur', async () => {
    seed(true); show(); type('name', 'Typed');
    expect(field('name').value).toBe('Typed');
    await settle(149); expect(requests).toEqual([]);
    changeData({ name: 'Remote', score: 3 });
    expect(field('name').value).toBe('Typed'); expect(field('score').value).toBe('3');
    await settle(1); expect(requests[0]?.body).toEqual({ name: 'Typed' });
    field('name').blur(); flushSync(); expect(field('name').value).toBe('Remote');
  });
  it('PD2 superseded held data edit stays silent after the newer value lands', async () => {
    seed(true); show();
    const bodies: unknown[] = [];
    let release!: () => void;
    configureApi({
      sleep: () => new Promise<void>(resolve => { release = resolve; }),
      fetch: async (_url, init) => {
        const body = JSON.parse(String(init?.body)); bodies.push(body);
        if (bodies.length === 1) return new Response(JSON.stringify({ title: 'Settings for Main are being applied. Try again in a moment.', kind: 'held' }), { status: 409, headers: { 'content-type': 'application/problem+json' } });
        const updated = { ...store.document!.items[0]!, data: { ...store.document!.items[0]!.data, ...body } };
        return new Response(JSON.stringify({ revision: 2, affectedItems: [updated.id], items: [updated], removedItems: [], insertedItems: [], orderChanged: false }), { headers: { 'content-type': 'application/json' } });
      },
    });
    type('name', 'Smith'); await settle(150);
    type('name', 'Smithers'); await settle(150);
    expect(store.document!.items[0]!.data.name).toBe('Smithers');
    release(); await settle();
    expect(bodies).toEqual([{ name: 'Smith' }, { name: 'Smithers' }]);
    expect(field('name').value).toBe('Smithers');
    expect(ui.toasts).toHaveLength(0);
  });
  it('invalid input cancels an older valid value instead of sending it later', async () => {
    seed(true); show(); type('score', '12'); type('score', '-1'); await settle(100);
    expect(requests).toEqual([]); expect(document.body.textContent).toContain('Use 0 or more');
  });
  it('an unparsable number cancels an older valid value', async () => {
    seed(true); show(); type('score', '12'); type('score', '-'); await settle(100);
    expect(requests).toEqual([]); expect(field('score').value).toBe('-');
  });
  it('an engine generation change cancels a queued edit even if item identity is reused', async () => {
    seed(true); show(); type('name', 'Old engine'); store.generation++; flushSync(); await settle(100);
    // The new engine's manifest must be read again, but the queued PATCH must never escape.
    expect(requests.map((r) => [r.method, r.url.split('/').at(-1)])).toEqual([['GET', 'g1']]);
  });
  it('selection loss and unmount both send captured edits to their original item (D9)', async () => {
    seed(true); show(); type('name', 'Send on selection loss');
    store.playout!.selected = null; flushSync(); await settle(150);
    expect(requests.map((r) => r.body)).toEqual([{ name: 'Send on selection loss' }]);
    store.playout!.selected = 'item-10'; flushSync(); type('name', 'Send on unmount');
    unmount(instance!); instance = null; await settle(150);
    expect(requests.map((r) => [r.url.split('/').at(-2), r.body])).toEqual([
      ['item-10', { name: 'Send on selection loss' }], ['item-10', { name: 'Send on unmount' }],
    ]);
  });
  it('a pending edit is not erased by an unrelated server field update after blur', async () => {
    seed(true); show(); type('name', 'Typed'); field('name').blur(); flushSync();
    changeData({ name: 'Home', score: 2 }); expect(field('name').value).toBe('Typed');
    await settle(100); expect(requests[0]?.body).toEqual({ name: 'Typed' });
  });
  it('Ctrl+Enter sends once, but never through an open dialog or an already handled key', async () => {
    seed(true, true); show(); field('name').focus();
    const key = () => new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', ctrlKey: true, bubbles: true, cancelable: true });
    field('name').dispatchEvent(key()); await settle(); expect(requests).toHaveLength(1);
    ui.dialogs.push({ id: 99 } as never); field('name').dispatchEvent(key()); await settle(); expect(requests).toHaveLength(1);
    ui.dialogs = []; const handled = key(); handled.preventDefault(); field('name').dispatchEvent(handled); await settle(); expect(requests).toHaveLength(1);
    expect(shellActions.sendPending).toBeTypeOf('function');
  });
  it('Ctrl+Enter flushes the latest debounced edit before sending pending data; Discard cancels a queued edit', async () => {
    seed(true, true); show(); type('name', 'Latest');
    field('name').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', ctrlKey: true, bubbles: true, cancelable: true }));
    await settle(); expect(requests.map((r) => [r.method, r.body])).toEqual([['PATCH', { name: 'Latest' }], ['POST', null]]);
    await settle(100); expect(requests).toHaveLength(2);
    type('name', 'Discard this'); (document.querySelector('[data-testid="discard"]') as HTMLButtonElement).click();
    await settle(100); expect(requests.map((r) => r.method)).toEqual(['PATCH', 'POST', 'POST']);
  });
  it('frozen footer Update and Discard use the item routes without confirmation', async () => {
    seed(true, true); show(); expect(document.querySelector('[data-testid="pending-footer"]')?.textContent).toContain('2 changes not sent');
    (document.querySelector('[data-testid="update-now"]') as HTMLButtonElement).click(); await settle();
    (document.querySelector('[data-testid="discard"]') as HTMLButtonElement).click(); await settle();
    expect(requests.map((r) => r.url.split('/').at(-1))).toEqual(['update-now', 'discard-pending']); expect(ui.dialogs).toEqual([]);
  });
  it('pinning is server confirmed and enabled before take', async () => {
    seed(); show(); const pin = document.querySelector('[data-testid="pin-startClock"]') as HTMLInputElement;
    pin.checked = true; pin.dispatchEvent(new Event('change', { bubbles: true })); await settle();
    expect(requests[0]?.body).toEqual({ op: 'setPinnedActions', itemId: 'item-10', actions: ['startClock'] });
    expect(store.document!.items[0]!.pinnedActions).toEqual([]);
  });
  it('actions still render when the graphic has no item schema', () => {
    seed(true); manifests.g1 = { state: 'ready', manifest: { ...manifest, schema: undefined } }; show();
    expect(document.querySelector('[data-testid="action-startClock"]')).not.toBeNull();
  });
  it('missing manifest renders the missing-graphic state, never a schema placeholder', () => {
    seed(); manifests.g1 = { state: 'missing' }; show();
    expect(document.querySelector('[data-testid="graphic-missing"]')?.textContent).toContain('This graphic is no longer in the library.');
    expect(document.querySelector('[data-testid="schema-form"]')).toBeNull();
  });
  it('a held custom action shows only the transport refusal and never retries', async () => {
    seed(true); show();
    const fetch = vi.fn(async () => new Response(JSON.stringify({ title: 'Settings for Main are being applied. Try again in a moment.', kind: 'held' }), { status: 409, headers: { 'content-type': 'application/problem+json' } }));
    configureApi({ fetch });
    (document.querySelector('[data-testid="action-startClock"]') as HTMLButtonElement).click();
    await settle(1500);
    expect(fetch).toHaveBeenCalledTimes(1); expect(transportStatus.title).toBe('Not sent: settings for Main are being applied. Try again in a moment.');
    expect(transportStatus.channelId).toBe('1'); expect(ui.toasts).toHaveLength(0);
  });
  it('changing selected item closes an open action form so its payload cannot reach another item', async () => {
    seed(true); show(); (document.querySelector('[data-testid="action-setClock"]') as HTMLButtonElement).click(); flushSync();
    expect(document.querySelector('[data-testid="action-form"]')).not.toBeNull();
    store.document!.items.push(item({ id: 'other', takeId: 11 }));
    store.playout!.tally.push({ itemId: 'other', takeId: 11, name: 'Other', onAir: [{ channel: '1', layer: 2 }], cued: [] });
    store.playout!.selected = 'other'; flushSync();
    expect(document.querySelector('[data-testid="action-form"]')).toBeNull(); await settle();
  });
});
