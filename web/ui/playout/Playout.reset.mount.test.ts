// @vitest-environment happy-dom
// F1 adopted from review-r3/i6-probes/zz-f-showmenu.mount.test.ts, with exact wire assertions.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { shellActions } from '../lib/actions.svelte.ts';
import { configureApi, resetApi } from '../lib/api.ts';
import { resetStore, store } from '../lib/store.svelte.ts';
import type { PlayoutSnapshot, Show } from '../lib/types.ts';
import { resetUi, ui } from '../lib/ui.svelte.ts';
import ShowMenu from '../shell/ShowMenu.svelte';
import { resetTransport } from './actions.ts';
import { resetLibrary } from './library/library.svelte.ts';
import Playout from './Playout.svelte';
import { resetView } from './view.svelte.ts';

const item = (id: string, takeId: number) => ({
  id, takeId, name: id, groupId: null, graphic: { id: 'g', versionHash: 'h' }, data: {},
  target: { channelId: '1', layer: takeId }, liveUpdate: true, mappings: [], pinnedActions: [], links: {}, hiddenActions: [],
});
const doc: Show = { schemaVersion: 2, variables: [], id: 's', name: 'Show', groups: [],
  items: [item('bug', 10), item('card', 12)], dataSources: [], takeIdKeys: [] };
const snapshot = (): PlayoutSnapshot => ({ rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 's', name: 'Show', revision: 1 },
  selected: 'bug', tally: [], channels: { '1': { renderer: 'active', onAir: [{ takeSeq: 1,
    layer: 10, instanceId: 'air', generation: 1, label: '10 bug', graphicName: 'Graphic',
    itemId: 'bug', takeId: 10, phase: 'loaded', step: 0, stepCount: 2, atEnd: false, journalLen: 0 }] } },
  pending: {}, autosave: { state: 'saved' } });
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
const instances: ReturnType<typeof mount>[] = [];
const requests: { route: string; at: number }[] = [];
let cueAnswer: (response: Response) => void;
let start: number;
const settle = async () => { await vi.advanceTimersByTimeAsync(0); flushSync(); };
const key = (resolved: Parameters<NonNullable<typeof shellActions.key>>[0]) => { shellActions.key?.(resolved, new KeyboardEvent('keydown')); flushSync(); };

beforeEach(() => {
  document.body.innerHTML = ''; resetStore(); resetUi(); resetView(); resetLibrary();
  store.epoch = 'engine'; store.document = structuredClone(doc); store.playout = snapshot();
  requests.length = 0; vi.useFakeTimers(); start = Date.now();
  let opens = 0;
  configureApi({ origin: () => 'http://localhost', fetch: async (url, init) => {
    const route = String(url).split('/').at(-1)!;
    if (init?.method === 'POST') requests.push({ route, at: Date.now() - start });
    if (route === 'library') return json({ graphics: [{ id: 'g', name: 'Graphic', current: 'h', thumbnails: [] }] });
    if (route === 'g') return json({ manifest: { id: 'g', name: 'Graphic', stepCount: 2 } });
    if (route === 'restore') return json({ offer: null });
    if (route === 'shows') return json({ shows: [{ id: 'other', name: 'Other' }] });
    if (route === 'open' && ++opens === 1) return json({ kind: 'conflict', title: 'Clear before opening.' }, 409);
    if (route === 'cue') return new Promise<Response>((resolve) => { cueAnswer = resolve; });
    return json({});
  } });
  instances.push(mount(Playout, { target: document.body }), mount(ShowMenu, { target: document.body }));
  flushSync();
});
afterEach(async () => {
  for (const instance of instances.splice(0)) await unmount(instance);
  resetTransport(); resetApi(); resetUi(); vi.useRealTimers(); vi.restoreAllMocks();
});

it('a same-show document replacement preserves the pending cue and its queued TAKE', async () => {
  await settle(); requests.length = 0;
  key({ kind: 'digit', digit: 1 }); key({ kind: 'digit', digit: 2 }); key({ kind: 'enter' });
  key({ kind: 'action', action: 'take', source: 'binding' });
  store.document = { ...store.document!, name: 'Renamed' }; flushSync();
  expect(document.querySelector('[data-testid="takeid-status"]')?.textContent?.trim()).toBe('cueing 12…');
  await vi.advanceTimersByTimeAsync(100);
  cueAnswer(json({})); await settle();
  expect(requests.filter((r) => r.route === 'take')).toEqual([{ route: 'take', at: 100 }]);
});

it.each(['show menu', 'CLEAR ALL', 'reset all', 'show change'])('F1 %s retires a hung cue and queued TAKE; the press at 100 ms sends exactly once', async (path) => {
  await settle(); requests.length = 0;
  key({ kind: 'digit', digit: 1 }); key({ kind: 'digit', digit: 2 }); key({ kind: 'enter' });
  key({ kind: 'action', action: 'take', source: 'binding' });
  expect(requests).toEqual([{ route: 'cue', at: 0 }]);
  if (path === 'show menu') {
    (document.querySelector('[data-testid="show-menu-button"]') as HTMLButtonElement).click(); await settle();
    (document.querySelector('.show-row') as HTMLButtonElement).click(); await settle();
    ui.dialogs[0]!.resolve({ button: 'clear' }); await settle();
  } else if (path === 'CLEAR ALL') {
    (document.querySelector('[data-testid="key-clear-all"]') as HTMLButtonElement).click(); flushSync();
  } else if (path === 'reset all') {
    resetTransport(); flushSync();
  } else {
    store.document = { ...store.document!, id: 'other' }; flushSync();
  }
  await vi.advanceTimersByTimeAsync(100); flushSync();
  key({ kind: 'action', action: 'take', source: 'binding' }); await settle();
  expect(requests.filter((r) => r.route === 'take')).toEqual([{ route: 'take', at: 100 }]);
  expect(document.querySelector('[data-testid="takeid-status"]')?.textContent?.trim()).toBe('Type a number');
  // A late old cue answer cannot resurrect the cancelled slot or cue display.
  cueAnswer(json({})); await settle();
  await vi.advanceTimersByTimeAsync(2000); flushSync();
  expect(requests.filter((r) => r.route === 'take')).toEqual([{ route: 'take', at: 100 }]);
  expect(document.querySelector('[data-testid="takeid-status"]')?.textContent?.trim()).toBe('Type a number');
  expect(ui.toasts).toEqual([]);
  if (path === 'show menu' || path === 'CLEAR ALL') expect(requests.filter((r) => r.route === 'clear-all')).toEqual([{ route: 'clear-all', at: 25 }]);
});
