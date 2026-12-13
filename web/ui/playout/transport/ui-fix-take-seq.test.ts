// D7 / R2 P3a/b/c: target is a pure function of engine takeSeq and the current channel.
import { expect, it } from 'vitest';
import { DEFAULT_BINDINGS } from '../../lib/hotkeys.ts';
import type { OnAirEntry, PlayoutSnapshot } from '../../lib/types.ts';
import { actTargetOf, type TransportInput } from './derive.ts';
const entry = (instanceId: string, layer: number, takeSeq: number): OnAirEntry => ({ takeSeq, instanceId, layer, generation: 1, label: instanceId, graphicName: 'g', phase: 'loaded', itemId: instanceId, step: 0, stepCount: 2, atEnd: false, journalLen: 0 });
const older = entry('older', 1, 11), remote = entry('remote', 3, 12);
function input(onAir = [older, remote], selected: string | null = null): TransportInput {
  return { doc: null, playout: { rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 's', name: 'S', revision: 1 }, selected, tally: [], channels: { '1': { renderer: 'active', onAir }, '2': { renderer: 'active', onAir: [entry('other-channel', 4, 99)] } }, pending: {}, autosave: { state: 'saved' } } as PlayoutSnapshot,
    channel: '1', channelName: id => id, bindings: DEFAULT_BINDINGS, missing: () => false,
    // Legacy local history must have no effect on the engine's authoritative ordering.
    arrival: () => 0, lastTaken: { channel: '1', instanceId: 'older' },
  } as TransportInput;
}
it('P3a/b newest remote take wins immediately, never a local Infinity override', () => {
  expect(actTargetOf(input())?.entry.instanceId).toBe('remote');
});
it('P3c identical/reordered frames and a new client choose the same engine target', () => {
  for (const entries of [[older, remote], [older, remote], [remote, older]])
    expect(actTargetOf(input(entries))?.entry.instanceId).toBe('remote');
});
it('selected on-air item wins over newer entries on the current channel', () => {
  expect(actTargetOf(input(undefined, 'older'))).toMatchObject({ channel: '1', layer: 1, selectedItem: true });
});
it('fallback remains on current channel even when another channel was taken later', () => {
  const i = input(); Object.assign(i, { lastTaken: null });
  expect(actTargetOf(i)).toMatchObject({ channel: '1', layer: 3 });
});
it('no instances on current channel means no target on another channel', () => {
  expect(actTargetOf(input([]))).toBeNull();
});
