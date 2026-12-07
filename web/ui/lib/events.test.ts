// Events v2: ordered consumption/reconnect, server heartbeat liveness and upgrade retry.
// Browser APIs deliberately do not classify a failed handshake via GET health.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  EventsClient,
  type LinkReason,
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

function rig() {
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
  });
  return { client, sockets, frames, links, last: () => sockets[sockets.length - 1] as FakeSocket };
}

const snap = (rev: number): EventFrame => ({ epoch: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', rev, kind: 'snapshot', payload: { rev } });
const tally = (rev: number): EventFrame => ({ epoch: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', rev, kind: 'tally', payload: { items: [], selected: null } });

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

  it('heartbeat frames keep an idle engine live without unanswered text pings', () => {
    const r = rig(); r.client.start(); const s = r.last(); s.open();
    for (let i = 0; i < 12; i++) {
      vi.advanceTimersByTime(5000);
      s.frame({ ...tally(1), kind: 'heartbeat', payload: {} });
    }
    expect(s.sent).toEqual([]);
    expect(r.sockets).toHaveLength(1);
    r.client.stop();
  });

  it('with no frame for 15 s it goes stale, closes and reconnects with since=<lastRev>', () => {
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

  it('an initial refused upgrade stays starting and retries after 1 s (503 is opaque to browsers)', async () => {
    const r = rig();
    r.client.start();
    r.last().serverClose();
    await vi.advanceTimersByTimeAsync(0);
    expect(r.links.at(-1)).toEqual(['connecting', 'starting']);
    await vi.advanceTimersByTimeAsync(RETRY_MS);
    expect(r.sockets).toHaveLength(2);
  });

  it('an upgrade failure after previous live contact reads as unreachable', async () => {
    const r = rig();
    r.client.start();
    r.last().open();
    r.client.reconnect();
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
    expect(parseFrame(JSON.stringify(tally(1)))).toEqual(tally(1));
    expect(parseFrame('{"rev":1,"kind":"tally","payload":{}}')).toBeNull();
    expect(parseFrame('{"rev":"1","kind":"tally"}')).toBeNull();
    expect(parseFrame('{"rev":1,"kind":"nope"}')).toBeNull();
    expect(parseFrame('not json')).toBeNull();
    expect(parseFrame(new ArrayBuffer(2))).toBeNull();
  });
});
