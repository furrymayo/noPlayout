// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import type { Show } from '../../lib/types.ts';
import { resetUi } from '../../lib/ui.svelte.ts';
import RenumberDialog from './RenumberDialog.svelte';
const doc: Show = { schemaVersion: 2, variables: [], id: 's', name: 'Show', groups: [], dataSources: [], takeIdKeys: [], items: [
  { id: 'i', takeId: 12, name: 'Player', groupId: null, graphic: { id: 'g', versionHash: 'h' }, data: {}, target: { channelId: '1', layer: 3 }, liveUpdate: true, mappings: [], pinnedActions: [], links: {}, hiddenActions: [] },
] };
let instance: ReturnType<typeof mount> | null;
const settle = async () => { await new Promise((r) => setTimeout(r, 0)); flushSync(); };
afterEach(async () => { if (instance) await unmount(instance); instance = null; document.body.innerHTML = ''; resetApi(); resetUi(); });
describe('Renumber engine preview', () => {
  it('hides old preview while checking a new range and shows collisions inline', async () => {
    let finish!: (r: Response) => void;
    let reads = 0;
    configureApi({ origin: () => 'http://localhost', fetch: vi.fn(async () => {
      reads += 1;
      return reads === 1 ? new Response(JSON.stringify({ assignments: [{ itemId: 'i', from: 12, to: 12 }], range: { from: 12, to: 12 }, message: 'New Take IDs: 12–12' }), { headers: { 'content-type': 'application/json' } }) : new Promise<Response>((r) => { finish = r; });
    }) });
    instance = mount(RenumberDialog, { target: document.body, props: { scope: 'show', doc, onclose() {} } }); flushSync(); await settle();
    expect(document.body.textContent).toContain('New Take IDs: 12–12');
    const start = document.querySelector('[data-testid="renumber-start"]') as HTMLInputElement;
    start.value = '10'; start.dispatchEvent(new Event('input', { bubbles: true })); flushSync();
    expect(document.body.textContent).not.toContain('New Take IDs: 12–12');
    expect((document.querySelector('[data-testid="renumber-go"]') as HTMLButtonElement).disabled).toBe(true);
    finish(new Response(JSON.stringify({ title: '10 is already Scorebug.', kind: 'conflict' }), { status: 409, headers: { 'content-type': 'application/json' } })); await settle();
    expect(document.body.textContent).toContain('10 is already Scorebug.');
    expect((document.querySelector('[data-testid="renumber-go"]') as HTMLButtonElement).disabled).toBe(true);
  });
});
