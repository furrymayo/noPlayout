// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import { resetStore, store } from '../../lib/store.svelte.ts';
import { resetUi, ui } from '../../lib/ui.svelte.ts';
import type { Show } from '../../lib/types.ts';
import { rundownRows } from './derive.ts';
import { resetTransport } from '../actions.ts';
import Rundown from './Rundown.svelte';

let instance: ReturnType<typeof mount> | null = null;
const doc: Show = { schemaVersion: 2, variables: [], id: 's', name: 'Show', groups: [], dataSources: [], takeIdKeys: [], items: [
  { id: 'i', takeId: 12, name: 'Player', groupId: null, graphic: { id: 'g', versionHash: 'h' }, data: {}, target: { channelId: '1', layer: 3 }, liveUpdate: true, mappings: [], pinnedActions: [], links: {}, hiddenActions: [] },
] };
const settle = async () => { await new Promise((r) => setTimeout(r, 5)); flushSync(); };
function show(fetch: typeof globalThis.fetch) {
  resetStore(); resetUi(); store.document = structuredClone(doc);
  configureApi({ origin: () => 'http://localhost', fetch });
  const rows = rundownRows({ doc, tally: [], selected: 'i', channels: {}, channelIds: ['1'], channelName: () => 'Main', libraryIds: new Set(), stepCount: () => 2 });
  instance = mount(Rundown, { target: document.body, props: { rows, empty: false, selectedId: 'i', onadd() {}, onimport() {}, onrenumber() {}, ontarget() {} } }); flushSync();
}
function editId() {
  (document.querySelector('[data-testid="row-takeid"]') as HTMLElement).dispatchEvent(new MouseEvent('dblclick', { bubbles: true })); flushSync();
  const input = document.querySelector('[data-testid="takeid-edit"]') as HTMLInputElement;
  input.value = '10'; input.dispatchEvent(new Event('input', { bubbles: true }));
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
}
afterEach(async () => { if (instance) await unmount(instance); instance = null; document.body.innerHTML = ''; resetTransport(); resetApi(); resetUi(); });
describe('Rundown row operations', () => {
  it.each(['use-next-free', 'swap'])('keeps duplicate-number refusal inline and sends the %s operation', async (choice) => {
    const bodies: unknown[] = [];
    const fetch = vi.fn(async (_url, init) => {
      const body = init?.body ? JSON.parse(String(init.body)) : null;
      if (body) bodies.push(body);
      return body?.op === 'setTakeId' && body.takeId === 10
        ? new Response(JSON.stringify({ title: '10 is already Scorebug.', kind: 'conflict', nextFree: 16, holderItemId: 'sb', holderName: 'Scorebug' }), { status: 409, headers: { 'content-type': 'application/json' } })
        : new Response(JSON.stringify(body ? { revision: 2, kind: 'edit', affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [] } : {}), { headers: { 'content-type': 'application/json' } });
    }) as typeof globalThis.fetch;
    show(fetch); editId(); await settle();
    expect(document.querySelector('[data-testid="takeid-conflict"]')?.textContent).toContain('10 is already Scorebug.');
    expect((document.querySelector('[data-testid="takeid-edit"]') as HTMLInputElement).value).toBe('10');
    expect(store.document!.items[0]!.takeId).toBe(12); expect(ui.dialogs).toEqual([]);
    (document.querySelector(`[data-testid="${choice}"]`) as HTMLButtonElement).click(); await settle();
    expect(bodies).toEqual([{ op: 'setTakeId', itemId: 'i', takeId: 10 }, choice === 'swap' ? { op: 'swapTakeIds', a: 'i', b: 'sb' } : { op: 'setTakeId', itemId: 'i', takeId: 16 }]);
  });
});
