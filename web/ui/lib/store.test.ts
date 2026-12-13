// ADR 0128 (ADR-A): the store applies frames in revision order, replaces the slice on a
// snapshot, applies deltas, drops an older rev, and asks for a refetch only when a frame
// cannot carry the change itself.
import { describe, expect, it } from 'vitest';
import {
  type FrameHooks,
  type Store,
  applyChange,
  applyFrame,
  applyShowDelta,
  channelIds,
  channelName,
  initialStore,
  replacePlayout,
  restorePending,
} from './store.svelte.ts';
import type { EventFrame, PlayoutSnapshot, RundownItem, Show } from './types.ts';

function snapshot(rev: number, extra: Partial<PlayoutSnapshot> = {}): PlayoutSnapshot {
  return {
    rev,
    serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [],
    show: { id: 'show-1', name: 'Home vs Away', revision: 3 },
    selected: null,
    tally: [],
    channels: { '1': { renderer: 'active', onAir: [] } },
    pending: {},
    autosave: { state: 'saved' },
    ...extra,
  };
}

function item(id: string, takeId: number, name = id): RundownItem {
  return {
    id,
    takeId,
    name,
    groupId: null,
    graphic: { id: 'g', versionHash: 'h' },
    data: {},
    target: { channelId: '1', layer: 1 },
    liveUpdate: true,
    mappings: [],
    pinnedActions: [],
    links: {}, hiddenActions: [],
  };
}

function show(items: RundownItem[]): Show {
  return { schemaVersion: 2, variables: [], id: 'show-1', name: 'Home vs Away', groups: [], items, dataSources: [], takeIdKeys: [] };
}

function hooks() {
  const calls: string[] = [];
  const h: FrameHooks = {
    rundownStale: () => calls.push('rundown'),
    playoutStale: () => calls.push('playout'),
    settingsChanged: (rev) => calls.push(`settings:${rev}`),
  };
  return { h, calls };
}

const frame = (rev: number, kind: EventFrame['kind'], payload: unknown): EventFrame => ({ epoch: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', rev, kind, payload });

describe('applyFrame', () => {
  it('a snapshot replaces the playout slice and sets lastRev', () => {
    const s: Store = initialStore();
    const { h, calls } = hooks();
    expect(applyFrame(frame(7, 'snapshot', snapshot(7)), h, s)).toBe('applied');
    expect(s.playout?.rev).toBe(7);
    expect(s.lastRev).toBe(7);
    // No document yet: the session fetches the rundown once.
    expect(calls).toEqual(['rundown']);
  });

  it('a tally delta moves items and the selection', () => {
    const s = initialStore();
    applyFrame(frame(1, 'snapshot', snapshot(1)), undefined, s);
    const items = [{ itemId: 'a', takeId: 10, name: 'Scorebug', onAir: [{ channel: '1', layer: 1 }], cued: [] }];
    expect(applyFrame(frame(2, 'tally', { items, selected: 'a' }), undefined, s)).toBe('applied');
    expect(s.playout?.tally).toEqual(items);
    expect(s.playout?.selected).toBe('a');
  });

  it('a frame with an older rev is dropped', () => {
    const s = initialStore();
    applyFrame(frame(5, 'snapshot', snapshot(5)), undefined, s);
    expect(applyFrame(frame(4, 'tally', { items: [], selected: 'x' }), undefined, s)).toBe('dropped');
    expect(s.playout?.selected).toBeNull();
    expect(s.lastRev).toBe(5);
    // Equal rev (health/settings carry the latest) is applied.
    expect(applyFrame(frame(5, 'health', { engine: { state: 'running' } }), undefined, s)).toBe('applied');
  });

  it('pending / update / discardPending maintain the pending map; other ops ask for the snapshot', () => {
    const s = initialStore();
    const { h, calls } = hooks();
    applyFrame(frame(1, 'snapshot', snapshot(1)), h, s);
    calls.length = 0;
    applyFrame(frame(2, 'playout', { op: 'pending', itemId: 'a', keys: ['home'] }), h, s);
    expect(s.playout?.pending).toEqual({ a: ['home'] });
    applyFrame(frame(3, 'playout', { op: 'pending', itemId: 'a', keys: [] }), h, s);
    expect(s.playout?.pending).toEqual({});
    applyFrame(frame(4, 'playout', { op: 'pending', itemId: 'b', keys: ['x'] }), h, s);
    applyFrame(frame(5, 'playout', { op: 'update', itemId: 'b', keys: ['x'] }), h, s);
    expect(s.playout?.pending).toEqual({});
    expect(calls).toEqual([]);
    applyFrame(frame(6, 'playout', { op: 'take', itemId: 'a', takeId: 10, channel: '1', layer: 1, seq: 9, fromPreload: true }), h, s);
    applyFrame(frame(7, 'playout', { op: 'nextStep', channel: '1', layer: 1, seq: 10 }), h, s);
    expect(calls).toEqual(['playout', 'playout']);
  });

  it('restore and autosave frames update their fields', () => {
    const s = initialStore();
    applyFrame(frame(1, 'snapshot', snapshot(1)), undefined, s);
    const offer = { channels: [{ channel: '1', running: true, instances: [] }] };
    applyFrame(frame(2, 'restore', { offer }), undefined, s);
    expect(restorePending(s)).toBe(true);
    applyFrame(frame(3, 'restore', { answered: true }), undefined, s);
    expect(restorePending(s)).toBe(false);
    applyFrame(frame(4, 'autosave', { state: 'failing', reason: 'disk' }), undefined, s);
    expect(s.playout?.autosave).toEqual({ state: 'failing', reason: 'disk' });
  });

  it('a settings frame stores the status and asks for the document on a new rev', () => {
    const s = initialStore();
    const { h, calls } = hooks();
    const status = { harnessMode: false, loadedFrom: 'settings', rejected: [], migrated: null, newerVersionHeld: false, degraded: [], warnings: [] };
    applyFrame(frame(1, 'settings', { rev: 41, status }), h, s);
    expect(s.settings.status).toEqual(status);
    expect(calls).toEqual(['settings:41']);
    s.settings.rev = 41;
    applyFrame(frame(2, 'settings', { rev: 41, status }), h, s);
    expect(calls).toEqual(['settings:41']);
  });

  it('a show frame without GAP-E3 content asks for the rundown; another show opened too', () => {
    const s = initialStore();
    const { h, calls } = hooks();
    applyFrame(frame(1, 'snapshot', snapshot(1)), h, s);
    s.document = show([item('a', 10)]);
    calls.length = 0;
    applyFrame(frame(2, 'show', { revision: 4, kind: 'edit', affectedItems: ['a'], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [] }), h, s);
    expect(calls).toEqual(['rundown']);
    expect(s.playout?.show.revision).toBe(4);
    applyFrame(frame(3, 'show', { opened: { id: 'show-2', name: 'Other', revision: 1 } }), h, s);
    expect(s.playout?.show.name).toBe('Other');
    expect(calls).toEqual(['rundown', 'rundown', 'playout']);
  });

  it('a show frame with GAP-E3 content is applied in place', () => {
    const s = initialStore();
    const { h, calls } = hooks();
    applyFrame(frame(1, 'snapshot', snapshot(1)), h, s);
    s.document = show([item('a', 10), item('b', 11)]);
    calls.length = 0;
    applyFrame(
      frame(2, 'show', {
        revision: 4,
        kind: 'edit',
        affectedItems: ['b'],
        insertedItems: [],
        removedItems: [],
        orderChanged: false,
        takeIdRemap: [],
        items: [item('b', 11, 'Renamed')],
      }),
      h,
      s,
    );
    expect(calls).toEqual([]);
    expect(s.document?.items.map((i) => i.name)).toEqual(['a', 'Renamed']);
  });
});

describe('applyShowDelta', () => {
  const base = show([item('a', 10), item('b', 11), item('c', 12)]);
  const change = { revision: 2, kind: 'edit' as const, affectedItems: [], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [] as [number, number][] };

  it('removes, replaces and inserts by id, reorders by `order`', () => {
    const next = applyShowDelta(base, {
      ...change,
      affectedItems: ['b', 'd'],
      insertedItems: ['d'],
      removedItems: ['a'],
      orderChanged: true,
      items: [item('b', 11, 'B2'), item('d', 13)],
      order: ['d', 'c', 'b'],
      show: { id: 'show-1', name: 'Renamed show' },
    });
    expect(next?.items.map((i) => `${i.id}:${i.name}`)).toEqual(['d:d', 'c:c', 'b:B2']);
    expect(next?.name).toBe('Renamed show');
  });

  it('needs content for every affected item and an order for an inserted one', () => {
    expect(applyShowDelta(base, { ...change, affectedItems: ['b'] })).toBeNull();
    expect(applyShowDelta(base, { ...change, affectedItems: ['d'], insertedItems: ['d'], items: [item('d', 13)] })).toBeNull();
    expect(applyShowDelta(base, { ...change, orderChanged: true })).toBeNull();
    const removedOnly = applyShowDelta(base, { ...change, removedItems: ['b'], items: [] });
    expect(removedOnly?.items.map((i) => i.id)).toEqual(['a', 'c']);
  });

  it('groups and Take ID keys replace wholesale when present', () => {
    const next = applyShowDelta(base, {
      ...change,
      groups: [{ id: 'g1', name: 'Pregame', collapsed: false }],
      takeIdKeys: [{ key: 'F1', takeId: 10, action: 'cue' }],
    });
    expect(next?.groups).toHaveLength(1);
    expect(next?.takeIdKeys).toHaveLength(1);
  });
});

describe('applyChange and replacePlayout', () => {
  it('an edit response is applied like the show event', () => {
    const s = initialStore();
    const { h, calls } = hooks();
    s.document = show([item('a', 10)]);
    applyChange({ revision: 9, kind: 'edit', affectedItems: ['a'], insertedItems: [], removedItems: [], orderChanged: false, takeIdRemap: [] }, h, s);
    expect(calls).toEqual(['rundown']);
  });

  it('a stale GET /playout never overwrites newer events', () => {
    const s = initialStore();
    applyFrame(frame(10, 'snapshot', snapshot(10)), undefined, s);
    expect(replacePlayout(snapshot(9), s)).toBe(false);
    expect(replacePlayout(snapshot(11), s)).toBe(true);
    expect(s.lastRev).toBe(10); // HTTP does not consume event 11.
  });
});

describe('channel helpers', () => {
  it('names come from settings, then health, then "Channel {id}"', () => {
    const s = initialStore();
    expect(channelName('2', s)).toBe('Channel 2');
    s.health = { engine: { state: 'running', version: '0', pid: 1, uptime_ms: 0 }, renderer: {} as never, output: {} as never, channels: [{ id: '2', name: 'Video Board' } as never] };
    expect(channelName('2', s)).toBe('Video Board');
    s.settings.document = { channels: [{ id: '2', name: 'Board' }] } as never;
    expect(channelName('2', s)).toBe('Board');
    expect(channelIds(s)).toEqual(['2']);
  });

  it('ids fall back to the snapshot keys in slot order', () => {
    const s = initialStore();
    applyFrame(frame(1, 'snapshot', snapshot(1, { channels: { '2': { renderer: 'active', onAir: [] }, '1': { renderer: 'active', onAir: [] } } })), undefined, s);
    expect(channelIds(s)).toEqual(['1', '2']);
  });
});
