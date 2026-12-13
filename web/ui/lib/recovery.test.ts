import { afterEach, describe, expect, it, vi } from 'vitest';
import { EventsClient, type SocketLike } from './events.ts';
import { applyChange, applyFrame, initialStore, replaceDocument, replacePlayout, type FrameHooks } from './store.svelte.ts';
import type { Change, EventFrame, PlayoutSnapshot, Show } from './types.ts';
const snap = (rev: number, revision = 1): PlayoutSnapshot => ({ rev, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 'show', name: 'Original', revision }, selected: null, tally: [], channels: { '1': { renderer: 'active', onAir: [] } }, pending: {}, autosave: { state: 'saved' } });
const doc = (): Show => ({ schemaVersion: 2, variables: [], id: 'show', name: 'Original', groups: [], items: [], dataSources: [], takeIdKeys: [] });
const change = (revision: number): Change => ({ revision, kind: 'edit', affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [] });
const frame = (rev: number, kind: EventFrame['kind'], payload: unknown, epoch = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'): EventFrame => ({ epoch, rev, kind, payload });
function rig() {
  const s = initialStore();
  const h: FrameHooks = { rundownStale: vi.fn(), playoutStale: vi.fn(), settingsChanged: vi.fn() };
  applyFrame(frame(5, 'snapshot', snap(5)), h, s);
  s.document = doc(); s.documentRevision = 1;
  vi.mocked(h.rundownStale).mockClear();
  return { s, h };
}
afterEach(() => vi.useRealTimers());
describe('recovery revision contracts', () => {
  it('P1 same-show recovery fetches the missed document revision', () => {
    const { s, h } = rig();
    applyFrame(frame(20, 'snapshot', snap(20, 2)), h, s);
    expect(h.rundownStale).toHaveBeenCalledOnce();
    expect(s.documentRevision).toBe(1);
  });
  it.each(['rename', 'group', 'takeIdKey', 'empty metadata transaction'])('P2 incomplete %s delta refetches the document', () => {
    const { s, h } = rig();
    applyFrame(frame(6, 'show', change(2)), h, s);
    expect(h.rundownStale).toHaveBeenCalledOnce();
  });
  it('P3 HTTP state does not advance the event cursor or lose an unseen show event', () => {
    const { s, h } = rig();
    replacePlayout(snap(8, 2), s);
    applyFrame(frame(7, 'show', { ...change(2), show: { id: 'show', name: 'Renamed' } }), h, s);
    expect(s.lastRev).toBe(7);
    expect(s.document?.name).toBe('Renamed');
    expect(s.playout?.show.name).toBe('Renamed');
  });
  it('P4 late edit responses cannot regress the show revision', () => {
    const { s, h } = rig();
    replacePlayout(snap(20, 10), s);
    applyChange(change(9), h, s);
    expect(s.playout?.show.revision).toBe(10);
    expect(h.rundownStale).not.toHaveBeenCalled();
  });
  it('P5 authoritative channels frame removes disposed OUT instances without a GET', () => {
    const { s, h } = rig();
    s.playout!.channels['1']!.cued = { itemId: 'a', takeId: 10, name: 'A', layer: 1, phase: 'loaded' };
    applyFrame(frame(6, 'channels', { channels: snap(6).channels }), h, s);
    expect(s.playout?.channels['1']?.cued).toBeUndefined();
    expect(h.playoutStale).not.toHaveBeenCalled();
    // A transport-time GET cannot overwrite the later result.
    const early = snap(5); early.channels['1']!.cued = { itemId: 'a', takeId: 10, name: 'A', layer: 1, phase: 'loaded' };
    replacePlayout(early, s);
    expect(s.playout?.channels['1']?.cued).toBeUndefined();
  });
  it('P6 new epoch resets every slice and revision floor before the low-rev snapshot', () => {
    const { s, h } = rig();
    s.settings.rev = 900; s.settings.document = {} as never; s.health = {} as never;
    applyFrame(frame(1, 'snapshot', snap(1), 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'), h, s);
    expect(s.lastRev).toBe(1);
    expect(s.playout?.rev).toBe(1);
    expect(s.document).toBeNull();
    expect(s.documentRevision).toBeNull();
    expect(s.health).toBeNull();
    expect(s.settings).toEqual({ document: null, rev: null, status: null });
    expect(s.revisions.channels).toBe(1);
  });
  it('show replacement refetches channels as well as rundown', () => {
    const { s, h } = rig();
    applyFrame(frame(6, 'show', { opened: { id: 'other', name: 'Other', revision: 1 } }), h, s);
    expect(h.rundownStale).toHaveBeenCalledOnce();
    expect(h.playoutStale).toHaveBeenCalledOnce();
    expect(s.document).toBeNull();
  });
  it('equal-rev health/settings continue delivering without lowering document revision', () => {
    const { s, h } = rig();
    applyFrame(frame(5, 'health', { engine: { state: 'running' } }), h, s);
    applyFrame(frame(5, 'settings', { rev: 4, status: { warnings: [] } }), h, s);
    expect(s.health?.engine.state).toBe('running');
    expect(s.settings.status?.warnings).toEqual([]);
  });
  it('a fetched document synchronizes the displayed show name', () => {
    const { s } = rig();
    replaceDocument({ ...doc(), name: 'Renamed' }, s);
    expect(s.playout?.show.name).toBe('Renamed');
  });
});
class Socket implements SocketLike {
  onopen: SocketLike['onopen'] = null; onmessage: SocketLike['onmessage'] = null;
  onclose: SocketLike['onclose'] = null; onerror: SocketLike['onerror'] = null;
  send = vi.fn(); close = vi.fn();
}
it('P6 socket accepts new-epoch rev 1 and ignores an old socket callback', () => {
  vi.useFakeTimers(); const sockets: Socket[] = []; const delivered: EventFrame[] = [];
  const client = new EventsClient({ url: () => 'ws://engine/events', connect: () => { const s = new Socket(); sockets.push(s); return s; }, onLink: () => {}, onFrame: f => delivered.push(f) });
  client.start(); sockets[0]!.onopen?.();
  const late = sockets[0]!.onmessage!;
  late({ data: JSON.stringify(frame(100, 'snapshot', snap(100))) });
  client.reconnect(); sockets[1]!.onopen?.();
  sockets[1]!.onmessage?.({ data: JSON.stringify(frame(1, 'snapshot', snap(1), 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb')) });
  late({ data: JSON.stringify(frame(101, 'snapshot', snap(101))) });
  expect(delivered.map(f => f.rev)).toEqual([100, 1]);
  client.stop();
});
