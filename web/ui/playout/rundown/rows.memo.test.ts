import { expect, it } from 'vitest';
import { rundownRows, type Row, type RowsInput } from './derive.ts';
import type { OnAirEntry } from '../../lib/types.ts';
const input = (): RowsInput => ({
  doc: { schemaVersion: 2, variables: [], id: 'show', name: 'Show', groups: [], items: Array.from({ length: 300 }, (_, i) => ({
    id: `i${i}`, takeId: i + 1, name: `Item ${i}`, groupId: null, graphic: { id: 'g', versionHash: 'h' }, data: {}, target: { channelId: '1', layer: 1 }, liveUpdate: true, mappings: [], pinnedActions: [], links: {}, hiddenActions: [],
  })), dataSources: [], takeIdKeys: [] },
  tally: [], selected: 'i150', channels: { '1': { renderer: 'active', onAir: [] } }, channelIds: ['1'], channelName: () => 'Main', libraryIds: new Set(['g']), stepCount: () => 2,
});
it('D18 only the changed item gets a new row across full channels/tally replacements', () => {
  const base = input(); const cache = new Map<string, Row>();
  const first = rundownRows(base, cache);
  const entry: OnAirEntry = { ...{ takeSeq: 1 }, layer: 1, instanceId: 'air', generation: 1, label: '1 Item', graphicName: 'Graphic', itemId: 'i0', phase: 'loaded', step: 1, stepCount: 2, atEnd: false, journalLen: 0 };
  const frame = { ...base, channels: { '1': { renderer: 'active' as const, onAir: [entry] } }, tally: [{ itemId: 'i0', takeId: 1, name: 'Item 0', onAir: [{ channel: '1', layer: 1 }], cued: [] }] };
  const next = rundownRows(frame, cache);
  expect(next[0]).not.toBe(first[0]);
  for (let i = 1; i < 300; i++) expect(next[i]).toBe(first[i]);
  const identical = rundownRows({ ...frame, channels: structuredClone(frame.channels), tally: structuredClone(frame.tally) }, cache);
  for (let i = 0; i < 300; i++) expect(identical[i]).toBe(next[i]);
  const edited = { ...base.doc, items: base.doc.items.map((item) => item.id === 'i3' ? { ...item, name: 'Renamed' } : item) };
  const renamed = rundownRows({ ...frame, doc: edited }, cache);
  expect(renamed[3]).not.toBe(next[3]); expect(renamed[2]).toBe(next[2]);
  rundownRows({ ...base, doc: { ...base.doc, items: [] } }, cache); expect(cache.size).toBe(0);
});
