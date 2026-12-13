// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { shellActions } from '../lib/actions.svelte.ts';
import { configureApi, resetApi } from '../lib/api.ts';
import { DEFAULT_BINDINGS, install, isFieldElement } from '../lib/hotkeys.ts';
import { applyFrame, resetStore, store } from '../lib/store.svelte.ts';
import type { PlayoutSnapshot, Show } from '../lib/types.ts';
import { modalOpen, resetUi, ui } from '../lib/ui.svelte.ts';
import { dispatchKey } from '../shell/keys.ts';
import { resetLibrary } from './library/library.svelte.ts';
import { resetTransport } from './actions.ts';
import Playout from './Playout.svelte';
import PlayoutWorkspace from './PlayoutWorkspace.svelte';
import { keyHooks, resetView, showChannel, view } from './view.svelte.ts';

const item = (id: string, takeId: number, channelId = '1') => ({
  id, takeId, name: id, groupId: null, graphic: { id: 'g', versionHash: 'h' }, data: {},
  target: { channelId, layer: 3 }, liveUpdate: true, mappings: [], pinnedActions: [], links: {}, hiddenActions: [],
});
const doc: Show = { schemaVersion: 2, variables: [], id: 's', name: 'Show', groups: [],
  items: [item('old', 1), item('new', 12, '2')], dataSources: [], takeIdKeys: [] };
const snapshot = (): PlayoutSnapshot => ({ rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 's', name: 'Show', revision: 1 },
  selected: 'old', tally: [], channels: { '1': { renderer: 'active', onAir: [] }, '2': { renderer: 'active', onAir: [] } },
  pending: {}, autosave: { state: 'saved' } });
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
let instance: ReturnType<typeof mount> | null;
let uninstall: (() => void) | undefined;
const requests: string[] = [];
let responder: (url: string, init?: RequestInit) => Promise<Response>;
const settle = async () => { await new Promise((r) => setTimeout(r, 0)); flushSync(); };
function show(integrated = false) {
  instance = mount(integrated ? PlayoutWorkspace : Playout, { target: document.body });
  flushSync();
  uninstall = install(window, {
    bindings: DEFAULT_BINDINGS, layout: 'standard', get takeIdKeys() { return store.document?.takeIdKeys ?? []; },
    context: () => ({ screen: 'playout', dialogOpen: modalOpen(), fieldFocused: isFieldElement(document.activeElement) }),
    onKey: (resolved, event) => dispatchKey(resolved, event, {
      actions: shellActions, topDialog: () => ui.dialogs[0] ?? null,
      closeDialog: () => {}, blurActive: () => (document.activeElement as HTMLElement)?.blur(),
    }),
  });
}
function key(code: string, key = code, extra: KeyboardEventInit = {}) {
  (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { code, key, bubbles: true, cancelable: true, ...extra }));
  flushSync();
}
beforeEach(() => {
  document.body.innerHTML = '';
  resetStore(); resetUi(); resetView(); resetLibrary(); requests.length = 0;
  store.document = structuredClone(doc); store.playout = snapshot();
  responder = async (url) => {
    if (url.endsWith('/library')) return json({ graphics: [{ id: 'g', name: 'Graphic', current: 'h', thumbnails: [] }] });
    if (url.endsWith('/library/g')) return json({ manifest: { id: 'g', name: 'Graphic', stepCount: 2 } });
    if (url.endsWith('/restore')) return json({ offer: null });
    return json({});
  };
  configureApi({ origin: () => 'http://localhost', fetch: vi.fn(async (url, init) => {
    requests.push(String(url)); return responder(String(url), init);
  }) });
});
afterEach(async () => {
  uninstall?.(); if (instance) await unmount(instance); instance = null;
  keyHooks.sendPending = undefined; resetTransport(); resetApi(); resetUi();
});

describe('Playout integration', () => {
  it('D7 remote takeSeq changes OUT and NEXT STEP immediately and identical frames never flip them', async () => {
    const older = { takeSeq: 1, layer: 1, instanceId: 'older', generation: 1, label: 'Older', graphicName: 'Graphic', itemId: 'old', phase: 'loaded' as const, step: 0, stepCount: 2, atEnd: false, journalLen: 0 };
    const remote = { ...older, takeSeq: 2, layer: 3, instanceId: 'remote', label: 'Remote', itemId: undefined };
    store.epoch = 'engine'; store.playout!.selected = 'new';
    store.playout!.channels['1']!.onAir = [older];
    const sent: unknown[] = [], normal = responder;
    responder = async (url, init) => {
      if (url.endsWith('/out') || url.endsWith('/next-step')) sent.push(JSON.parse(String(init?.body)));
      return normal(url, init);
    };
    show(); await settle(); showChannel('1'); flushSync();
    for (const rev of [2, 3]) {
      const channels = snapshot().channels; channels['1']!.onAir = [older, remote];
      applyFrame({ epoch: 'engine', rev, kind: 'channels', payload: { channels } }); flushSync();
      for (const id of ['out', 'next-step']) {
        const button = document.querySelector(`[data-testid="key-${id}"]`) as HTMLButtonElement;
        expect(button.textContent).toContain('Remote'); button.click(); await settle();
        expect(sent.at(-1)).toEqual({ selector: { by: 'layer', channel: '1', layer: 3 } });
      }
    }
    expect(sent).toHaveLength(4);
  });
  it('composes all panels, shares tab selection with the grid and dispatches Ctrl+Enter to the real data panel', async () => {
    show(true); await settle();
    expect(document.querySelector('[data-testid="monitors"]')).not.toBeNull();
    expect(document.querySelector('[data-testid="on-air-strip"]')).not.toBeNull();
    expect(shellActions.sendPending).toBeTypeOf('function');
    const send = vi.spyOn(shellActions, 'sendPending');
    const field = document.createElement('input'); document.body.append(field); field.focus();
    key('Enter', 'Enter', { ctrlKey: true }); await settle();
    expect(send).toHaveBeenCalledTimes(1);
    (document.querySelector('[data-testid="tab-2"]') as HTMLButtonElement).click(); flushSync();
    expect(view.channel).toBe('2');
    expect(document.querySelector('[data-testid="monitors"]')?.getAttribute('data-channel')).toBe('2');
    expect(document.querySelector('[data-testid="on-air-strip"]')?.getAttribute('data-channel')).toBe('2');
    store.playout!.selected = 'new'; flushSync();
    store.playout!.selected = 'old'; flushSync();
    expect(view.channel).toBe('1');
    expect(document.querySelector('[data-testid="monitors"]')?.getAttribute('data-channel')).toBe('1');
    send.mockRestore();
  });
  it('does not say cued before the request and authoritative selection; preserves a successful cue across channels', async () => {
    let resolve!: (r: Response) => void;
    const normal = responder;
    responder = async (url, init) => url.includes('/takeid/12/cue') ? new Promise((r) => { resolve = r; }) : normal(url, init);
    show(); await settle(); key('Digit1', '1'); key('Digit2', '2'); key('Enter', 'Enter');
    expect(document.body.textContent).not.toContain('✓ 12 cued');
    resolve(json({ itemId: 'new', takeId: 12, channel: '2', layer: 3, preloaded: true })); await settle();
    expect(document.body.textContent).not.toContain('✓ 12 cued');
    store.playout!.selected = 'new'; flushSync();
    expect(document.body.textContent).toContain('✓ 12 cued'); expect(view.channel).toBe('2');
  });
  it('an unknown Take ID key turns the zone red without sending any request', async () => {
    store.document!.takeIdKeys = [{ key: 'F1', takeId: 47, action: 'cueAndTake' }];
    show(); await settle(); requests.length = 0; key('F1'); await settle();
    expect(document.body.textContent).toContain('No item 47'); expect(requests).toEqual([]);
  });
  it('a failed restore stays available and can be retried', async () => {
    store.playout!.restoreOffer = { channels: [] };
    const normal = responder;
    let posts = 0;
    responder = async (url, init) => {
      if (url.endsWith('/restore') && init?.method === 'POST') {
        posts += 1;
        return json({ title: 'Try again.', kind: 'failed' }, 500);
      }
      return normal(url, init);
    };
    show(); await settle();
    (document.querySelector('[data-testid="restore-accept"]') as HTMLButtonElement).click(); await settle();
    expect(document.querySelector('[data-testid="restore-prompt"]')).not.toBeNull();
    (document.querySelector('[data-testid="restore-accept"]') as HTMLButtonElement).click(); await settle();
    expect(posts).toBe(2);
  });
  it('channel tab pin survives a rename and falls back when its channel disappears', async () => {
    show(); await settle(); showChannel('2');
    store.document = { ...structuredClone(doc), items: [{ ...doc.items[0]!, name: 'Renamed' }, doc.items[1]!] }; flushSync(); expect(view.channel).toBe('2');
    delete store.playout!.channels['2']; flushSync(); expect(view.channel).toBe('1');
  });
  it('cueing into a collapsed group expands the view without inventing document state or undo entries', async () => {
    store.document!.groups = [{ id: 'half', name: '2nd Half', collapsed: true }];
    store.document!.items[1]!.groupId = 'half';
    const edits: unknown[] = [];
    const normal = responder;
    responder = async (url, init) => {
      if (url.endsWith('/edits')) {
        edits.push(JSON.parse(String(init?.body)));
        return json({ revision: 2, kind: 'noop', affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [] });
      }
      return normal(url, init);
    };
    show(); await settle(); store.playout!.selected = 'new'; flushSync(); await settle();
    expect(edits).toEqual([]);
    expect(document.querySelector('[data-item-id="new"]')).not.toBeNull();
    expect(store.document!.groups[0]!.collapsed).toBe(true);
  });
  it('consumes committed channels frames and drops view state at an engine restart', async () => {
    store.epoch = 'engine';
    show(); await settle(); key('Digit1', '1');
    const next = snapshot().channels;
    next['1']!.onAir = [{ takeSeq: 1, layer: 3, instanceId: 'committed', generation: 1, label: '1 old', graphicName: 'Graphic', itemId: 'old', takeId: 1, phase: 'loaded', step: 0, stepCount: 2, atEnd: false, journalLen: 0 }];
    applyFrame({ epoch: 'engine', rev: 2, kind: 'channels', payload: { channels: next } }); flushSync();
    expect((document.querySelector('[data-testid="key-next-step"]') as HTMLButtonElement).disabled).toBe(false);
    showChannel('2');
    store.generation += 1; flushSync(); await settle();
    expect(document.body.textContent).not.toContain('Typed 1'); expect(view.channelPinned).toBe(false);
  });
  it('Ctrl+D duplicates the selected item even when Take ID keys left focus on the page', async () => {
    const edits: unknown[] = [];
    const normal = responder;
    responder = async (url, init) => {
      if (url.endsWith('/edits')) {
        edits.push(JSON.parse(String(init?.body)));
        return json({ revision: 2, kind: 'noop', affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [] });
      }
      return normal(url, init);
    };
    show(); await settle(); (document.activeElement as HTMLElement)?.blur();
    key('KeyD', 'd', { ctrlKey: true }); await settle();
    expect(edits).toEqual([{ op: 'duplicate', itemId: 'old' }]);
    (document.querySelector('[data-testid="rundown-add"]') as HTMLButtonElement).click(); flushSync(); await settle();
    key('KeyD', 'd', { ctrlKey: true }); await settle(); expect(edits).toHaveLength(1);
  });
  it('Escape in an inline Take ID editor cancels rather than committing on blur', async () => {
    show(); await settle();
    (document.querySelector('[data-testid="row-takeid"]') as HTMLElement).dispatchEvent(new MouseEvent('dblclick', { bubbles: true })); flushSync();
    const input = document.querySelector('[data-testid="takeid-edit"]') as HTMLInputElement;
    input.value = '99'; input.dispatchEvent(new Event('input', { bubbles: true }));
    key('Escape', 'Escape'); await settle();
    expect(document.querySelector('[data-testid="takeid-edit"]')).toBeNull();
    expect(requests.some((x) => x.endsWith('/edits'))).toBe(false);
  });
  it('Ctrl+Enter reaches the pending-data hook inside a field, but an open modal blocks it', async () => {
    const send = vi.fn(); keyHooks.sendPending = send;
    show(); await settle();
    const field = document.createElement('input'); document.body.append(field); field.focus();
    key('Enter', 'Enter', { ctrlKey: true }); expect(send).toHaveBeenCalledTimes(1);
    (document.querySelector('[data-testid="rundown-add"]') as HTMLButtonElement).click(); flushSync(); await settle();
    key('Enter', 'Enter', { ctrlKey: true }); expect(send).toHaveBeenCalledTimes(1);
  });
  it('a custom modal takes two Esc presses from a field: blur, then close, never OUT', async () => {
    show(); await settle();
    (document.querySelector('[data-testid="rundown-add"]') as HTMLButtonElement).click(); flushSync(); await settle();
    expect(document.activeElement?.tagName).toBe('INPUT');
    key('Escape', 'Escape'); await settle(); expect(document.querySelector('[data-testid="library-picker"]')).not.toBeNull();
    key('Escape', 'Escape'); await settle(); expect(document.querySelector('[data-testid="library-picker"]')).toBeNull();
    expect(requests.some((x) => x.endsWith('/out'))).toBe(false);
  });
  it('Escape closes a rundown menu without OUT; transport actions never ask for confirmation', async () => {
    store.playout!.channels['1']!.onAir = [{ takeSeq: 1, layer: 3, instanceId: 'air', generation: 1, label: '1 old', graphicName: 'Graphic', itemId: 'old', takeId: 1, phase: 'loaded', step: 0, stepCount: 2, atEnd: false, journalLen: 0 }];
    show(); await settle();
    (document.querySelector('[data-testid="row-menu"]') as HTMLButtonElement).click(); flushSync();
    key('Escape', 'Escape'); await settle();
    expect(document.querySelector('[data-testid="menu"]')).toBeNull();
    expect(requests.some((x) => x.endsWith('/out'))).toBe(false);
    for (const id of ['take', 'out', 'clear-layer', 'clear-all']) {
      const button = document.querySelector(`[data-testid="key-${id}"]`) as HTMLButtonElement;
      expect(button.disabled).toBe(false); button.click(); await settle(); expect(ui.dialogs).toEqual([]);
    }
    expect(requests.some((x) => x.endsWith('/clear-all'))).toBe(true);
  });
});
