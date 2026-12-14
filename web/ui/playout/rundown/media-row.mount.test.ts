// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import Rundown from './Rundown.svelte';
import { rundownRows } from './derive.ts';
import type { Show } from '../../lib/types.ts';
let instance: ReturnType<typeof mount> | null = null;
afterEach(async () => { if (instance) await unmount(instance); instance = null; document.body.innerHTML = ''; });
it.each(['error', 'warn'] as const)('rundown %s image tag uses the cached derivation, without an image or network request', tone => {
  const doc: Show = { schemaVersion: 3, id: 's', name: 'Show', groups: [], dataSources: [], takeIdKeys: [], variables: [], items: [
    { id: 'i', takeId: 10, name: 'Scorebug', groupId: null, graphic: { id: 'g', versionHash: 'v' }, data: {}, target: { channelId: '1', layer: 1 }, liveUpdate: false, mappings: [], pinnedActions: [], links: {}, hiddenActions: [] },
  ] };
  const hover = tone === 'error' ? "Away logo won't show on air: This image is too large." : "Away logo isn't saved for offline. On air it loads from the web.";
  const fetch = vi.spyOn(globalThis, 'fetch');
  const rows = rundownRows({ doc, tally: [], selected: null, channels: {}, channelIds: ['1'], channelName: () => 'Main', libraryIds: null, stepCount: () => undefined, mediaTags: new Map([['i', { tone, hover }]]) });
  instance = mount(Rundown, { target: document.body, props: { rows, empty: false, selectedId: null, onadd() {}, onimport() {}, onrenumber() {}, ontarget() {} } }); flushSync();
  const tag = document.querySelector('[data-testid=row-media]');
  expect(tag?.textContent?.trim()).toBe(tone === 'error' ? '● ! image' : '▲ image');
  expect(tag?.getAttribute('title')).toBe(hover); expect(tag?.getAttribute('data-tone')).toBe(tone);
  expect(document.querySelector('img')).toBeNull(); expect(fetch).not.toHaveBeenCalled(); fetch.mockRestore();
});
