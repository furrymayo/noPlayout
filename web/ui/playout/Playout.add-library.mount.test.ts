// @vitest-environment happy-dom
import { readFileSync } from 'node:fs';
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError, configureApi, resetApi } from '../lib/api.ts';
import { resetStore, store } from '../lib/store.svelte.ts';
import type { Edit, GraphicEntry, OgrafManifest, ShowDelta } from '../lib/types.ts';
import { resetUi, ui } from '../lib/ui.svelte.ts';
import * as library from './library/library.svelte.ts';
import * as actions from './actions.ts';
import { resetTransport } from './actions.ts';
import Playout from './Playout.svelte';
import { resetView } from './view.svelte.ts';

const ids = ['bball-scorebug', 'bball-lower-third', 'bball-matchup', 'bball-ticker', 'bball-stat-card', 'bball-sponsor-bug'];
const fixtures: Record<string, OgrafManifest> = Object.fromEntries(ids.map(id => [id,
  JSON.parse(readFileSync(`${process.cwd()}/../fixtures/basketball-ograf-package/${id}/${id}.ograf.json`, 'utf8')),
]));
const graphics: GraphicEntry[] = ids.map(id => ({ id, manifestId: id, name: fixtures[id]!.name,
  current: 'fixture-hash', thumbnails: [], manifestUrl: `/ograf/v1/graphics/${id}/manifest`, versions: [],
}));
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), {
  status, headers: { 'content-type': status >= 400 ? 'application/problem+json' : 'application/json' },
});
let instance: ReturnType<typeof mount> | null = null;
let edits: Extract<Edit, { op: 'add' }>[];
let cues: string[];
let answerEdit: (edit: Extract<Edit, { op: 'add' }>) => Response;
const settle = async () => { await new Promise(resolve => setTimeout(resolve, 0)); flushSync(); };
function click(testid: string) {
  const element = document.querySelector(`[data-testid="${testid}"]`) as HTMLElement;
  expect(element, testid).not.toBeNull(); element.click(); flushSync();
}
async function pick(id: string) {
  click('rundown-add'); await settle();
  const cards = [...document.querySelectorAll<HTMLElement>('[data-testid="picker-card"]')];
  expect(cards).toHaveLength(6);
  const card = cards.find(card => card.textContent?.includes(fixtures[id]!.name));
  expect(card).toBeDefined(); card!.click(); flushSync();
  click('picker-add'); await settle();
}

beforeEach(() => {
  document.body.innerHTML = '';
  resetStore(); resetUi(); resetView(); library.resetLibrary(); resetApi(); resetTransport();
  edits = []; cues = [];
  store.document = { schemaVersion: 2, variables: [], id: 'show', name: 'Show', groups: [], items: [], dataSources: [], takeIdKeys: [] };
  store.documentRevision = 1;
  store.playout = { rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 'show', name: 'Show', revision: 1 }, selected: null,
    tally: [], channels: { '1': { renderer: 'active', onAir: [] } }, pending: {}, autosave: { state: 'saved' } };
  answerEdit = edit => {
    const item = { ...edit.items[0]!, id: `item-${edits.length}`, takeId: edits.length, groupId: null, links: {}, hiddenActions: [] };
    const change: ShowDelta = { revision: edits.length + 1, kind: 'edit', affectedItems: [item.id], insertedItems: [item.id],
      removedItems: [], orderChanged: false, takeIdRemap: [], items: [item], order: [...store.document!.items.map(i => i.id), item.id] };
    return json(change);
  };
  configureApi({ origin: () => 'http://localhost', fetch: vi.fn(async (url, init) => {
    const path = new URL(String(url)).pathname;
    if (path === '/api/v1/library') return json({ graphics });
    if (path.startsWith('/api/v1/library/')) return json({ manifest: fixtures[path.split('/').at(-1)!] });
    if (path === '/api/v1/restore') return json({ offer: null });
    if (path === '/api/v1/rundown/edits' && init?.method === 'POST') {
      const edit = JSON.parse(String(init.body)) as Extract<Edit, { op: 'add' }>;
      edits.push(edit); return answerEdit(edit);
    }
    if (path.endsWith('/cue') && init?.method === 'POST') { cues.push(path); return json({ preloaded: true }); }
    throw new Error(`Unexpected request: ${init?.method} ${path}`);
  }) });
  instance = mount(Playout, { target: document.body }); flushSync();
});
afterEach(async () => {
  if (instance) await unmount(instance); instance = null;
  vi.restoreAllMocks(); resetTransport(); resetApi(); resetUi(); library.resetLibrary();
});

describe('rundown + Add from the Basketball library', () => {
  it.each(ids)('posts every full default for %s and renders the inserted item', async id => {
    await settle(); await pick(id);
    expect(edits).toHaveLength(1);
    const defaults = Object.fromEntries(Object.entries(fixtures[id]!.schema!.properties as Record<string, { default?: unknown }>)
      .filter(([, p]) => p.default !== undefined).map(([key, p]) => [key, p.default]));
    expect(edits[0]).toEqual({ op: 'add', items: [{ name: fixtures[id]!.name,
      graphic: { id, versionHash: 'fixture-hash' }, data: defaults,
      target: { channelId: '1', layer: 1 }, liveUpdate: true, mappings: [], pinnedActions: [],
    }], position: { groupId: null, after: null }, rule: 'nextFreeAfterAbove' });
    expect(store.document!.items).toHaveLength(1);
    expect(document.querySelector('[data-item-id="item-1"]')?.textContent).toContain(fixtures[id]!.name);
    expect(cues).toEqual(['/api/v1/rundown/items/item-1/cue']);
    expect(ui.toasts).toHaveLength(0);
  });

  it('shows an engine 422 title and detail once, adds nothing, and releases the layer for retry', async () => {
    answerEdit = () => json({ title: 'Cannot add this graphic.', detail: 'The show is full.', kind: 'invalid' }, 422);
    await settle(); await pick('bball-scorebug');
    expect(ui.toasts.map(t => ({ text: t.text, tone: t.tone, lines: t.lines }))).toEqual([
      { text: 'Cannot add this graphic.', tone: 'error', lines: ['The show is full.'] },
    ]);
    expect(store.document!.items).toHaveLength(0); expect(cues).toHaveLength(0);
    await pick('bball-scorebug');
    expect(edits.map(e => e.items[0]!.target.layer)).toEqual([1, 1]);
  });

  it('shows ADD_FAILED for an unexpected client error before a request', async () => {
    // fetch TypeErrors become ApiErrors in call(); inject at the actual client-only draft seam.
    vi.spyOn(library, 'draftFor').mockImplementationOnce(() => { throw new TypeError('Draft failed unexpectedly'); });
    await settle(); await pick('bball-scorebug');
    expect(ui.toasts.map(t => ({ text: t.text, tone: t.tone, lines: t.lines }))).toEqual([
      { text: `Couldn't add ${fixtures['bball-scorebug']!.name} to the rundown`, tone: 'error', lines: ['Draft failed unexpectedly'] },
    ]);
    expect(edits).toHaveLength(0); expect(store.document!.items).toHaveLength(0);
    await pick('bball-scorebug');
    expect(edits[0]!.items[0]!.target.layer).toBe(1);
    expect(store.document!.items).toHaveLength(1);
  });

  it('releases the reserved layer after an unexpected edit exception', async () => {
    vi.spyOn(actions, 'edit').mockRejectedValueOnce(new TypeError('Edit failed unexpectedly'));
    await settle(); await pick('bball-scorebug');
    expect(ui.toasts.map(t => ({ text: t.text, tone: t.tone, lines: t.lines }))).toEqual([
      { text: `Couldn't add ${fixtures['bball-scorebug']!.name} to the rundown`, tone: 'error', lines: ['Edit failed unexpectedly'] },
    ]);
    expect(store.document!.items).toHaveLength(0);
    await pick('bball-scorebug');
    expect(edits[0]!.items[0]!.target.layer).toBe(1);
    expect(store.document!.items).toHaveLength(1);
  });

  it('reports an escaping ApiError once without an ADD_FAILED toast', async () => {
    vi.spyOn(library, 'draftFor').mockImplementationOnce(() => { throw new ApiError({ route: 'rundownEdit', status: 422,
      kind: 'invalid', title: 'Draft refused.', detail: 'Engine detail.' }); });
    await settle(); await pick('bball-scorebug');
    expect(ui.toasts.map(t => ({ text: t.text, lines: t.lines }))).toEqual([{ text: 'Draft refused.', lines: ['Engine detail.'] }]);
    expect(edits).toHaveLength(0); expect(store.document!.items).toHaveLength(0);
  });
});
