// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from './api.ts';
import { parseFrame, type SocketLike } from './events.ts';
import { startSession } from './session.svelte.ts';
import { refreshWebImage } from './media.svelte.ts';
import { resetStore, store } from './store.svelte.ts';
import { resetUi } from './ui.svelte.ts';
import type { MediaEntry, PlayoutSnapshot } from './types.ts';
vi.mock('./app.ts', () => ({ engineStatus: async () => ({ mode: 'spawned', port: 8686, token: null, error: null, health: null }) }));
const epoch = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
const snap: PlayoutSnapshot = { rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 'show', name: 'Show', revision: 1 }, selected: null, tally: [], channels: {}, pending: {}, autosave: { state: 'saved' } };
let sockets: FakeSocket[] = [];
class FakeSocket implements SocketLike {
  onopen: SocketLike['onopen'] = null; onmessage: SocketLike['onmessage'] = null; onclose: SocketLike['onclose'] = null; onerror: SocketLike['onerror'] = null;
  send = vi.fn(); close = vi.fn();
  constructor() { sockets.push(this); }
  frame(rev: number, kind: string, payload: unknown) { this.onmessage?.({ data: JSON.stringify({ rev, epoch, kind, payload }) }); }
}
let stop: (() => void) | undefined;
const settle = async () => { for (let i = 0; i < 50; i++) await Promise.resolve(); };
const image = (url = 'https://example.test/image.png'): MediaEntry => ({ url, state: 'notSaved', category: null, copy: null, checkedAt: null, previous: null, approvalHost: null, blanked: false, changedAtOpen: false, large: false, pinLimit: false, fields: [], items: [] });
beforeEach(() => { vi.useFakeTimers(); resetStore(); resetApi(); resetUi(); sockets = []; vi.stubGlobal('WebSocket', FakeSocket); });
afterEach(() => { stop?.(); stop = undefined; vi.unstubAllGlobals(); vi.useRealTimers(); resetStore(); resetApi(); resetUi(); });
it('media is accepted by the real frame parser', () => {
  expect(parseFrame(JSON.stringify({ epoch, rev: 1, kind: 'media', payload: { url: 'a' } }))?.kind).toBe('media');
});
it('session reads media at snapshot/show change, coalesces media events, and rejects an old-show response', async () => {
  let reads = 0;
  let finish: ((response: Response) => void) | null = null;
  let hold = false;
  configureApi({ fetch: vi.fn(async url => {
    const path = new URL(String(url)).pathname;
    if (path.endsWith('/rundown/media')) {
      reads++;
      if (hold) { hold = false; return new Promise<Response>(resolve => { finish = resolve; }); }
      return Response.json({ media: [image()], notSaved: 1 });
    }
    if (path.endsWith('/media/refresh')) return Response.json({ queued: [image().url] });
    if (path.endsWith('/settings')) return Response.json({ document: { channels: [] }, rev: 1, status: { warnings: [], degraded: [] } });
    if (path.endsWith('/playout')) return Response.json({ ...snap, show: store.playout?.show ?? snap.show });
    return Response.json({ schemaVersion: 3, variables: [], id: store.playout?.show.id ?? 'show', name: 'Show', groups: [], items: [], dataSources: [], takeIdKeys: [] });
  }) });
  stop = startSession(); await settle(); const ws = sockets.at(-1)!; ws.onopen?.(); ws.frame(1, 'snapshot', snap); await settle();
  expect(reads).toBe(1); expect(store.media?.media[0]?.url).toBe('https://example.test/image.png');
  hold = true;
  ws.frame(2, 'media', { url: 'a' }); ws.frame(3, 'media', { url: 'b' }); await settle();
  expect(reads).toBe(2);
  ws.frame(4, 'show', { opened: { id: 'next', name: 'Next', revision: 1 } }); await settle();
  expect(store.media).toBeNull();
  const release = finish as unknown as (response: Response) => void;
  release(Response.json({ media: [image('https://old.test/stale.png')], notSaved: 1 })); await settle();
  expect(reads).toBe(3); expect(store.media?.media[0]?.url).toBe('https://example.test/image.png');
  const channels = { '1': { renderer: 'active', onAir: [{ instanceId: 'air', generation: 1, takeSeq: 1 }] } };
  ws.frame(5, 'channels', { channels }); await settle();
  expect(reads).toBe(4); // fields[].onAir must follow a fresh TAKE, even without a fetch.
  ws.frame(6, 'channels', { channels }); await settle();
  expect(reads).toBe(4); // Identical transport frames do not turn into repeated list reads.
  ws.frame(7, 'channels', { channels: { '1': { renderer: 'active', onAir: [] } } }); await settle();
  expect(reads).toBe(5);
  await refreshWebImage(store.media!.media[0]!, 'Away logo', 'item'); await settle();
  expect(reads).toBe(6); // Refresh's response must prompt a read even if the engine emits no start event.
  const variable = { id: 'url-variable', type: 'text', name: 'Logo', subLabel: null, remoteName: 'logo', inPlayout: true, start: '', value: 'https://example.test/new.png', quickValues: [], display: '' };
  ws.frame(8, 'variableChanged', { id: variable.id, variable, serverNow: snap.serverNow }); await settle();
  expect(reads).toBe(7); // A new URL can already have a saved copy, so no fetch completion need arrive.
  ws.frame(9, 'variableChanged', { id: 'clock', variable: { id: 'clock', type: 'clock', valueMs: 1000 }, serverNow: snap.serverNow }); await settle();
  expect(reads).toBe(7); // Clock ticks never refetch the media list.
  ws.frame(10, 'variableChanged', { id: variable.id, variable: { ...variable, value: '' }, serverNow: snap.serverNow }); await settle();
  expect(reads).toBe(8); // Removing the old URL changes the field association too.
  ws.frame(11, 'variableChanged', { id: variable.id, variable, serverNow: snap.serverNow }); await settle();
  ws.frame(12, 'variableDeleted', { id: variable.id, unlinked: [] }); await settle();
  expect(reads).toBe(10);
  ws.frame(13, 'variables', { variables: [variable], serverNow: snap.serverNow }); await settle();
  expect(reads).toBe(11);
  ws.frame(14, 'variables', { variables: [], serverNow: snap.serverNow }); await settle();
  expect(reads).toBe(12);
});
