import { describe, expect, it } from 'vitest';
import type { ChannelPlayout, OnAirEntry, RundownItem, Show, TallyItem } from '../../lib/types.ts';
import {
  initials,
  neighbour,
  nextItem,
  positionAfter,
  rundownRows,
  stepMeta,
  takeIdIndex,
  visibleItemIds,
} from './derive.ts';

const item = (id: string, takeId: number, name: string, groupId: string | null, over: Partial<RundownItem> = {}): RundownItem => ({
  id,
  takeId,
  name,
  groupId,
  graphic: { id: `g-${id}`, versionHash: 'h' },
  data: {},
  target: { channelId: '1', layer: 1 },
  liveUpdate: true,
  mappings: [],
  pinnedActions: [],
  links: {}, hiddenActions: [],
  ...over,
});

const doc: Show = {
  schemaVersion: 2, variables: [],
  id: 'show',
  name: 'Home vs Away',
  groups: [
    { id: 'pre', name: 'Pregame', collapsed: false },
    { id: 'h1', name: '1st Half', collapsed: false },
    { id: 'h2', name: '2nd Half', collapsed: true },
    { id: 'empty', name: 'Postgame', collapsed: false },
  ],
  items: [
    item('a', 1, 'Sponsor bug', 'pre'),
    item('b', 2, 'Matchup', 'pre'),
    item('c', 10, 'Scorebug', 'h1'),
    item('d', 15, 'Board · Timeout', 'h1', { target: { channelId: '2', layer: 1 } }),
    item('e', 20, 'Halftime stats', 'h2'),
    item('f', 21, 'Shooting splits', 'h2'),
  ],
  dataSources: [],
  takeIdKeys: [],
};

const onAir = (over: Partial<OnAirEntry>): OnAirEntry => ({
  takeSeq: 1,
  layer: 1,
  instanceId: 'i',
  generation: 1,
  label: '10 Scorebug',
  graphicName: 'Scorebug',
  phase: 'loaded',
  step: 0,
  stepCount: 1,
  atEnd: false,
  journalLen: 0,
  ...over,
});

const channels: Record<string, ChannelPlayout> = {
  '1': { renderer: 'active', onAir: [onAir({ itemId: 'c', takeId: 10 })] },
  '2': { renderer: 'active', onAir: [] },
};

const tally: TallyItem[] = [
  { itemId: 'c', takeId: 10, name: 'Scorebug', onAir: [{ channel: '1', layer: 1 }], cued: [] },
  { itemId: 'b', takeId: 2, name: 'Matchup', onAir: [], cued: ['1'] },
];

const base = {
  doc,
  tally,
  selected: 'b',
  channels,
  channelIds: ['1', '2'],
  channelName: (id: string) => (id === '1' ? 'Main' : 'Video Board'),
  libraryIds: new Set(['g-a', 'g-b', 'g-c', 'g-d', 'g-e']),
  stepCount: (g: string) => (g === 'g-b' ? 2 : g === 'g-f' ? 3 : 1),
};

describe('rundownRows', () => {
  const rows = rundownRows(base);

  it('interleaves group headers and rows, hides collapsed items, keeps empty groups last', () => {
    expect(rows.map((r) => (r.kind === 'group' ? `[${r.name}${r.collapsed ? ' ▸' : ''}]` : r.takeId))).toEqual([
      '[Pregame]',
      1,
      2,
      '[1st Half]',
      10,
      15,
      '[2nd Half ▸]',
      '[Postgame]',
    ]);
    const h2 = rows.find((r) => r.kind === 'group' && r.id === 'h2');
    expect(h2).toMatchObject({ count: 2 });
  });

  it('tags: ON AIR beats PVW; the selected row is cued', () => {
    const by = Object.fromEntries(rows.filter((r) => r.kind === 'item').map((r) => [r.id, r]));
    expect(by.c).toMatchObject({ tag: 'on', selected: false });
    expect(by.b).toMatchObject({ tag: 'pvw', selected: true });
    expect(by.a).toMatchObject({ tag: null });
  });

  it('steps: "0/2" shape on air, "2 steps" idle, nothing for 1-step', () => {
    const by = Object.fromEntries(rows.filter((r) => r.kind === 'item').map((r) => [r.id, r]));
    expect(by.b.meta).toBe('2 steps');
    expect(by.a.meta).toBeNull();
    const twoStepOnAir = { ...channels, '1': { renderer: 'active' as const, onAir: [onAir({ itemId: 'c', step: 1, stepCount: 2 })] } };
    expect(stepMeta(doc.items[2]!, twoStepOnAir, base.stepCount)).toBe('1/2');
    expect(stepMeta(doc.items[2]!, channels, base.stepCount)).toBeNull();
  });

  it('cued multi-step item shows 0/count rather than idle step count', () => {
    const cue = { itemId: 'b', takeId: 2, name: 'Matchup', layer: 1, phase: 'loaded' as const };
    expect(stepMeta(doc.items[1]!, { ...channels, '1': { ...channels['1']!, cued: cue } }, base.stepCount)).toBe('0/2');
  });

  it('channel chip only with more than one channel and not on the first', () => {
    const by = Object.fromEntries(rows.filter((r) => r.kind === 'item').map((r) => [r.id, r]));
    expect(by.d.chip).toBe('VB');
    expect(by.c.chip).toBeNull();
    const one = rundownRows({ ...base, channelIds: ['1'] });
    expect(one.filter((r) => r.kind === 'item').every((r) => r.chip === null)).toBe(true);
  });

  it('missing graphic: "!" only once the library is known', () => {
    const by = Object.fromEntries(rows.filter((r) => r.kind === 'item').map((r) => [r.id, r]));
    expect(by.d.missing).toBe(false);
    const gone = rundownRows({ ...base, libraryIds: new Set(['g-a']) });
    expect(gone.find((r) => r.kind === 'item' && r.id === 'b')).toMatchObject({ missing: true });
    const unknown = rundownRows({ ...base, libraryIds: null });
    expect(unknown.filter((r) => r.kind === 'item').every((r) => !r.missing)).toBe(true);
  });

  it('an item whose group id is unknown renders ungrouped', () => {
    const odd = { ...doc, items: [item('z', 99, 'Stray', 'nope'), ...doc.items] };
    const r = rundownRows({ ...base, doc: odd });
    expect(r[0]).toMatchObject({ kind: 'item', takeId: 99, groupId: null });
  });
});

describe('navigation helpers', () => {
  const rows = rundownRows(base);

  it('visible ids skip collapsed groups', () => {
    expect(visibleItemIds(rows)).toEqual(['a', 'b', 'c', 'd']);
  });

  it('neighbour walks visible rows and stops at the ends', () => {
    expect(neighbour(rows, 'b', 'down')).toBe('c');
    expect(neighbour(rows, 'b', 'up')).toBe('a');
    expect(neighbour(rows, 'a', 'up')).toBe('a');
    expect(neighbour(rows, 'd', 'down')).toBe('d');
    expect(neighbour(rows, null, 'down')).toBe('a');
    expect(neighbour(rows, null, 'up')).toBe('d');
    expect(neighbour([], null, 'down')).toBeNull();
  });

  it('nextItem follows document order into collapsed groups (TAKE & ADVANCE opens them)', () => {
    expect(nextItem(doc, 'd')?.id).toBe('e');
    expect(nextItem(doc, 'f')).toBeNull();
    expect(nextItem(doc, null)).toBeNull();
  });

  it('takeIdIndex and positionAfter', () => {
    expect(takeIdIndex(doc).get(15)?.name).toBe('Board · Timeout');
    expect(takeIdIndex(null).size).toBe(0);
    expect(positionAfter(doc, 'c')).toEqual({ groupId: 'h1', after: 'c' });
    expect(positionAfter(doc, null)).toEqual({ groupId: 'h2', after: 'f' });
    expect(positionAfter({ ...doc, items: [] }, null)).toEqual({ groupId: null, after: null });
  });
});

describe('initials', () => {
  it.each([
    ['Video Board', 'VB'],
    ['Main', 'M'],
    ['Big Screen North End', 'BSN'],
    ['', ''],
  ])('%s → %s', (name, out) => {
    expect(initials(name)).toBe(out);
  });
});
