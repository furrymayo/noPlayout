// Adopted from review-ui-u0web-events P1a/P1b/P1c (D1).
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { EventsClient, type SocketLike } from './events.ts';
import { applyFrame, resetStore, store } from './store.svelte.ts';
import type { EventFrame, PlayoutSnapshot } from './types.ts';
const epoch = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
class Socket implements SocketLike {
  onopen: SocketLike['onopen'] = null; onmessage: SocketLike['onmessage'] = null;
  onclose: SocketLike['onclose'] = null; onerror: SocketLike['onerror'] = null;
  send() {} close() {}
  constructor(readonly url: string) {}
  frame(rev: number, kind: EventFrame['kind'], payload: unknown = {}) { this.onmessage?.({ data: JSON.stringify({ epoch, rev, kind, payload }) }); }
}
let client: EventsClient;
let sockets: Socket[];
let got: number[];
beforeEach(() => {
  vi.useFakeTimers(); resetStore(); sockets = []; got = [];
  client = new EventsClient({ url: since => `ws://e/ws/events?since=${since}`,
    connect: url => { const s = new Socket(url); sockets.push(s); return s; },
    onFrame: f => { if (f.kind !== 'heartbeat') got.push(f.rev); }, onLink: () => {} });
  client.start(); sockets[0]!.onopen?.(); sockets[0]!.frame(5, 'snapshot');
});
afterEach(() => { client.stop(); vi.useRealTimers(); });
it('P1a heartbeat ahead of queued frames never drops the queued operations', () => {
  sockets[0]!.frame(7, 'heartbeat'); sockets[0]!.frame(6, 'playout'); sockets[0]!.frame(7, 'channels');
  expect(got).toEqual([5, 6, 7]);
});
it('P1b reconnect since is the last consumed non-heartbeat revision', () => {
  sockets[0]!.frame(9, 'heartbeat'); sockets[0]!.onclose?.(); vi.advanceTimersByTime(1000);
  expect(sockets[1]!.url).toBe('ws://e/ws/events?since=5');
});
it('P1c heartbeat leaves all store revision floors and wanted reads unchanged', () => {
  const snap: PlayoutSnapshot = { rev: 5, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 's', name: 'S', revision: 1 }, selected: null, tally: [], channels: { '1': { renderer: 'active', onAir: [] } }, pending: {}, autosave: { state: 'saved' } };
  applyFrame({ epoch, rev: 5, kind: 'snapshot', payload: snap });
  const floors = JSON.stringify([store.revisions, store.wanted]);
  applyFrame({ epoch, rev: 9, kind: 'heartbeat', payload: {} });
  expect(store.lastRev).toBe(5); expect(JSON.stringify([store.revisions, store.wanted])).toBe(floors);
  expect(applyFrame({ epoch, rev: 6, kind: 'channels', payload: { channels: {} } })).toBe('applied');
  expect(store.playout!.channels).toEqual({});
});
it('a heartbeat still checks epoch without adopting its revision', () => {
  sockets[0]!.onmessage?.({ data: JSON.stringify({ epoch: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb', rev: 99, kind: 'heartbeat', payload: {} }) });
  expect(client.lastRev).toBeNull();
});
