// ADR 0128 (ADR-A): the events client with a fake socket: snapshot then deltas in order, an
// old rev dropped, reconnect with `?since=<lastRev>`, stale after 10 s with no frame, a ping
// every 5 s, 503 on connect → "still starting" and a retry after 1 s.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  EventsClient,
  type LinkReason,
  PING_INTERVAL_MS,
  RETRY_MS,
  STALE_AFTER_MS,
  type SocketLike,
  parseFrame,
} from './events.ts';
import type { EventFrame } from './types.ts';
import type { LinkState } from './store.svelte.ts';

class FakeSocket implements SocketLike {
  sent: string[] = [];
  closed = false;
  onopen: ((ev?: unknown) => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onclose: ((ev?: unknown) => void) | null = null;
  onerror: ((ev?: unknown) => void) | null = null;
  constructor(readonly url: string) {}
  send(data: string) {
    this.sent.push(data);
  }
  close() {
    this.closed = true;
  }
  open() {
    this.onopen?.();
  }
  frame(f: EventFrame) {
    this.onmessage?.({ data: JSON.stringify(f) });
  }
  serverClose() {
    this.onclose?.();
  }
}

function rig(probe?: () => Promise<'ok' | 'starting' | 'down'>) {
  const sockets: FakeSocket[] = [];
  const frames: EventFrame[] = [];
  const links: [LinkState, LinkReason][] = [];
  const client = new EventsClient({
    url: (since) => `ws://e/ws/events?${since === null ? '' : `since=${since}&`}token=t`,
    connect: (url) => {
      const s = new FakeSocket(url);
      sockets.push(s);
      return s;
    },
    onFrame: (f) => frames.push(f),
    onLink: (s, r) => links.push([s, r]),
    probe,
  });
  return { client, sockets, frames, links, last: () => sockets[sockets.length - 1] as FakeSocket };
}

const snap = (rev: number): EventFrame => ({ rev, kind: 'snapshot', payload: { rev } });
const tally = (rev: number): EventFrame => ({ rev, kind: 'tally', payload: { items: [], selected: null } });

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('EventsClient', () => {
  it('delivers the snapshot and deltas in order and drops an old rev', () => {
    const r = rig();
    r.client.start();
    expect(r.links).toEqual([['connecting', 'ok']]);
    r.last().open();
    expect(r.links.at(-1)).toEqual(['live', 'ok']);
    r.last().frame(snap(5));
    r.last().frame(tally(6));
    r.last().frame(tally(4));
    r.last().frame(tally(7));
    expect(r.frames.map((f) => f.rev)).toEqual([5, 6, 7]);
    expect(r.client.dropped).toBe(1);
    expect(r.client.lastRev).toBe(7);
  });

  it('pings every 5 s while open', () => {
    const r = rig();
    r.client.start();
    const s = r.last();
    s.open();
    vi.advanceTimersByTime(PING_INTERVAL_MS + 10);
    expect(s.sent).toEqual(['ping']);
    s.frame(snap(1));
    vi.advanceTimersByTime(PING_INTERVAL_MS);
    expect(s.sent).toEqual(['ping', 'ping']);
    expect(r.sockets).toHaveLength(1);
  });

  it('with no frame for 10 s it goes stale, closes and reconnects with since=<lastRev>', () => {
    const r = rig();
    r.client.start();
    r.last().open();
    r.last().frame(snap(9));
    const first = r.last();
    vi.advanceTimersByTime(STALE_AFTER_MS - 1);
    expect(r.sockets).toHaveLength(1);
    vi.advanceTimersByTime(2);
    expect(first.closed).toBe(true);
    expect(r.links.at(-2)).toEqual(['stale', 'stale']);
    expect(r.sockets).toHaveLength(2);
    expect(r.last().url).toBe('ws://e/ws/events?since=9&token=t');
    // Frames keep arriving within the window: no stale.
    r.last().open();
    for (let i = 0; i < 5; i++) {
      vi.advanceTimersByTime(STALE_AFTER_MS / 2);
      r.last().frame(tally(10 + i));
    }
    expect(r.sockets).toHaveLength(2);
    expect(r.links.at(-1)).toEqual(['live', 'ok']);
  });

  it('the first connect has no since; a server close after open reconnects after 1 s', () => {
    const r = rig();
    r.client.start();
    expect(r.last().url).toBe('ws://e/ws/events?token=t');
    r.last().open();
    r.last().frame(snap(3));
    r.last().serverClose();
    expect(r.links.at(-1)).toEqual(['connecting', 'closed']);
    expect(r.sockets).toHaveLength(1);
    vi.advanceTimersByTime(RETRY_MS);
    expect(r.sockets).toHaveLength(2);
    expect(r.last().url).toContain('since=3');
  });

  it('a 503 on connect reads as "still starting" and retries after 1 s', async () => {
    const r = rig(() => Promise.resolve('starting'));
    r.client.start();
    r.last().serverClose();
    await vi.advanceTimersByTimeAsync(0);
    expect(r.links.at(-1)).toEqual(['connecting', 'starting']);
    await vi.advanceTimersByTimeAsync(RETRY_MS);
    expect(r.sockets).toHaveLength(2);
  });

  it('no answer at all reads as unreachable', async () => {
    const r = rig(() => Promise.resolve('down'));
    r.client.start();
    r.last().serverClose();
    await vi.advanceTimersByTimeAsync(0);
    expect(r.links.at(-1)).toEqual(['connecting', 'unreachable']);
  });

  it('stop closes the socket, reports stopped and ignores late events', () => {
    const r = rig();
    r.client.start();
    r.last().open();
    const s = r.last();
    r.client.stop();
    expect(s.closed).toBe(true);
    expect(r.links.at(-1)).toEqual(['stopped', 'stopped']);
    vi.advanceTimersByTime(STALE_AFTER_MS * 2);
    expect(r.sockets).toHaveLength(1);
  });

  it('waits for a URL while the engine has no origin yet', () => {
    const sockets: FakeSocket[] = [];
    let origin: string | null = null;
    const links: [LinkState, LinkReason][] = [];
    const client = new EventsClient({
      url: () => origin,
      connect: (url) => {
        const s = new FakeSocket(url);
        sockets.push(s);
        return s;
      },
      onFrame: () => {},
      onLink: (s, r) => links.push([s, r]),
    });
    client.start();
    expect(links).toEqual([['connecting', 'noUrl']]);
    expect(sockets).toHaveLength(0);
    origin = 'ws://e/ws/events';
    vi.advanceTimersByTime(RETRY_MS);
    expect(sockets).toHaveLength(1);
  });
});

describe('parseFrame', () => {
  it('accepts only text frames with a numeric rev and a known kind', () => {
    expect(parseFrame('{"rev":1,"kind":"tally","payload":{}}')).toEqual({ rev: 1, kind: 'tally', payload: {} });
    expect(parseFrame('{"rev":"1","kind":"tally"}')).toBeNull();
    expect(parseFrame('{"rev":1,"kind":"nope"}')).toBeNull();
    expect(parseFrame('not json')).toBeNull();
    expect(parseFrame(new ArrayBuffer(2))).toBeNull();
  });
});
