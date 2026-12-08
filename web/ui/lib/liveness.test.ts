// Exact events-v2 liveness boundaries, replayed against e9f9e06 before current code.
import { afterEach, expect, it, vi } from 'vitest';
import { EventsClient } from './events.ts';
import type { SocketLike } from './events.ts';
class Socket implements SocketLike {
  onopen: SocketLike['onopen'] = null; onmessage: SocketLike['onmessage'] = null;
  onclose: SocketLike['onclose'] = null; onerror: SocketLike['onerror'] = null;
  constructor(readonly url: string) {}
  send = vi.fn(); close = vi.fn();
  frame(kind: string) { this.onmessage?.({ data: JSON.stringify({ epoch: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', rev: 7, kind, payload: {} }) }); }
}
function rig() {
  vi.useFakeTimers(); const sockets: Socket[] = [];
  const client = new EventsClient({ url: since => `ws://engine/events?since=${since ?? ''}`, onLink: () => {}, onFrame: () => {}, connect: url => { const s = new Socket(url); sockets.push(s); return s; } });
  client.start(); sockets[0]!.onopen?.(); sockets[0]!.frame('snapshot');
  return { client, sockets, socket: sockets[0]! };
}
afterEach(() => vi.useRealTimers());
it('15 seconds of silence, not 10, reconnects with the consumed revision', () => {
  const { client, socket, sockets } = rig();
  try {
    vi.advanceTimersByTime(14999); expect(socket.close).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1); expect(socket.close).toHaveBeenCalledOnce();
    expect(sockets).toHaveLength(2); expect(client.lastRev).toBe(7);
    expect(sockets[1]?.url).toBe('ws://engine/events?since=7');
  } finally { client.stop(); }
});
it('5-second server heartbeats keep an idle socket open without sending text pings', () => {
  const { client, socket, sockets } = rig();
  try {
    for (let i = 0; i < 12; i++) { vi.advanceTimersByTime(5000); socket.frame('heartbeat'); }
    expect(socket.send).not.toHaveBeenCalled();
    expect(socket.close).not.toHaveBeenCalled(); expect(sockets).toHaveLength(1);
  } finally { client.stop(); }
});
