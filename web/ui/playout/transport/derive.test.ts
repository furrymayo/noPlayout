import { describe, expect, it } from 'vitest';
import { DEFAULT_BINDINGS } from '../../lib/hotkeys.ts';
import type { OnAirEntry, PlayoutSnapshot, RundownItem, Show } from '../../lib/types.ts';
import { type TransportInput, actTargetOf, keyCap, transportModel } from './derive.ts';

const item = (id: string, takeId: number, name: string, layer = 1, channelId = '1'): RundownItem => ({
  id,
  takeId,
  name,
  groupId: null,
  graphic: { id: `g-${id}`, versionHash: 'h' },
  data: {},
  target: { channelId, layer },
  liveUpdate: true,
  mappings: [],
  pinnedActions: [],
  links: {}, hiddenActions: [],
});

const doc: Show = {
  schemaVersion: 2, variables: [],
  id: 's',
  name: 'Home vs Away',
  groups: [],
  items: [item('sb', 10, 'Scorebug', 1), item('c', 12, 'L3 · #11 Carter', 3), item('stat', 13, 'Stat card', 4), item('t', 14, 'Ticker', 5)],
  dataSources: [],
  takeIdKeys: [],
};

const onAir = (over: Partial<OnAirEntry>): OnAirEntry => ({
  takeSeq: over.instanceId === 'i-t' ? 2 : 1,
  layer: 1,
  instanceId: 'i-sb',
  generation: 1,
  label: '10 Scorebug',
  graphicName: 'Scorebug',
  phase: 'loaded',
  step: 0,
  stepCount: 1,
  atEnd: false,
  journalLen: 0,
  itemId: 'sb',
  takeId: 10,
  ...over,
});

function snapshot(over: Partial<PlayoutSnapshot> = {}, entries: OnAirEntry[] = []): PlayoutSnapshot {
  return {
    rev: 1,
    serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [],
    show: { id: 's', name: 'Home vs Away', revision: 1 },
    selected: 'c',
    tally: [],
    channels: {
      '1': { renderer: 'active', cued: { itemId: 'c', takeId: 12, name: 'L3 · #11 Carter', layer: 3, phase: 'loaded' }, onAir: entries },
      '2': { renderer: 'active', onAir: [] },
    },
    pending: {},
    autosave: { state: 'saved' },
    ...over,
  };
}

function input(over: Partial<TransportInput> = {}): TransportInput {
  return {
    doc,
    playout: snapshot(),
    channelName: (id) => (id === '1' ? 'Main' : 'Video Board'),
    bindings: DEFAULT_BINDINGS,
    channel: '1',
    missing: () => false,
    ...over,
  };
}

describe('mockup p.6: Scorebug + Ticker on air, 12 cued', () => {
  const entries = [onAir({}), onAir({ layer: 5, instanceId: 'i-t', label: '14 Ticker', itemId: 't', takeId: 14 })];
  const m = transportModel(input({ playout: snapshot({}, entries) }));

  it('TAKE names the cued item', () => {
    expect(m.take).toEqual({ label: 'TAKE', key: 'Space', sub: 'Cued · 12 L3 · #11 Carter', disabled: false });
  });
  it('NEXT STEP is disabled: 1-step graphics on air', () => {
    expect(m.nextStep).toEqual({ label: 'NEXT STEP', key: '→', sub: '1-step graphics on air', disabled: true });
  });
  it('TAKE & ADVANCE names the next item', () => {
    expect(m.takeAndAdvance).toEqual({ label: 'TAKE & ADVANCE', key: '⇧Space', sub: 'then cues 13 Stat card ↓', disabled: false });
  });
  it('OUT acts on the most recently taken instance (the Ticker)', () => {
    expect(m.out).toEqual({ label: 'OUT', key: 'Esc', sub: '14 Ticker · animated', disabled: false });
    expect(m.actTarget).toMatchObject({ channel: '1', layer: 5, selectedItem: false });
  });
  it('target readout: layer 3 is empty', () => {
    expect(m.target).toEqual({ line1: '12 L3 · #11 Carter → Main · Layer 3', line2: 'Layer 3 is empty: nothing will be replaced' });
  });
  it('CLEAR LAYER / CLEAR ALL sub-lines', () => {
    expect(m.clearLayer).toEqual({ label: 'CLEAR LAYER', key: null, sub: 'Layer 3 · cut', disabled: false });
    expect(m.clearAll).toEqual({ label: 'CLEAR ALL', key: '⇧Esc', sub: 'all layers · cut', disabled: false });
  });
});

describe('enable / disable rows', () => {
  it('nothing selected: TAKE, TAKE & ADVANCE, CLEAR LAYER disabled; OUT and NEXT STEP disabled with nothing on air', () => {
    const m = transportModel(input({ playout: snapshot({ selected: null }) }));
    expect(m.take).toMatchObject({ sub: 'Nothing cued', disabled: true });
    expect(m.takeAndAdvance).toMatchObject({ disabled: true });
    expect(m.out).toMatchObject({ sub: 'nothing on air', disabled: true });
    expect(m.nextStep).toMatchObject({ sub: 'nothing on air', disabled: true });
    expect(m.clearLayer).toMatchObject({ disabled: true });
    expect(m.clearAll.disabled).toBe(false);
    expect(m.target).toEqual({ line1: 'Nothing cued', line2: 'Select an item or type its Take ID' });
  });

  it('last item: TAKE & ADVANCE disabled with the m4-wording sub-line', () => {
    const m = transportModel(input({ playout: snapshot({ selected: 't' }) }));
    expect(m.takeAndAdvance).toMatchObject({ sub: 'last item · nothing to cue next', disabled: true });
  });

  it('missing graphic: TAKE disabled for that row only', () => {
    const m = transportModel(input({ missing: (g) => g === 'g-c' }));
    expect(m.take.disabled).toBe(true);
    expect(m.takeAndAdvance.disabled).toBe(true);
  });

  it('a 2-step graphic on air that is the selected item: NEXT STEP enabled, step readout', () => {
    const entries = [onAir({ layer: 3, instanceId: 'i-x', label: '12 L3 · #11 Carter', itemId: 'c', takeId: 12, step: 0, stepCount: 2 })];
    const m = transportModel(input({ playout: snapshot({}, entries) }));
    expect(m.nextStep).toMatchObject({ sub: '12 L3 · #11 Carter · step 0/2', disabled: false });
    expect(m.actTarget).toMatchObject({ layer: 3, selectedItem: true });
    expect(m.target.line2).toBe('Replaces 12 L3 · #11 Carter on air');
  });

  it('at the last step: disabled', () => {
    const entries = [onAir({ layer: 3, instanceId: 'i-x', itemId: 'c', step: 1, stepCount: 2, atEnd: true, label: '12 L3 · #11 Carter' })];
    const m = transportModel(input({ playout: snapshot({}, entries) }));
    expect(m.nextStep).toMatchObject({ sub: '12 L3 · #11 Carter · last step', disabled: true });
  });

  it('a graphic with no declared step count (-1) can still step', () => {
    const entries = [onAir({ layer: 3, instanceId: 'i-x', itemId: 'c', step: 4, stepCount: -1, label: '12 L3 · #11 Carter' })];
    const m = transportModel(input({ playout: snapshot({}, entries) }));
    expect(m.nextStep).toMatchObject({ sub: '12 L3 · #11 Carter · step 4', disabled: false });
  });

  it('replaces: the occupant of the target layer is named', () => {
    const entries = [onAir({ layer: 3, instanceId: 'i-m', label: '11 L3 · #23 Mitchell', itemId: 'm', takeId: 11 })];
    const m = transportModel(input({ playout: snapshot({}, entries) }));
    expect(m.target.line2).toBe('Replaces 11 L3 · #23 Mitchell on air');
  });
});

describe('actTargetOf: selected on air wins, then engine takeSeq on current channel', () => {
  const entries = [onAir({}), onAir({ layer: 5, instanceId: 'i-t', label: '14 Ticker', itemId: 't' })];
  it('selected item on air', () => {
    expect(actTargetOf(input({ playout: snapshot({ selected: 'sb' }, entries) }))).toMatchObject({ layer: 1, selectedItem: true });
  });
  it('latest committed take wins independently of client history', () => {
    const latest = [onAir({ takeSeq: 3 }), entries[1]!];
    expect(actTargetOf(input({ playout: snapshot({}, latest) }))).toMatchObject({ layer: 1 });
  });
  it('newest engine sequence (an API take this window only observed)', () => {
    expect(actTargetOf(input({ playout: snapshot({}, entries) }))).toMatchObject({ layer: 5 });
  });
  it('an API instance without an item is a layer target', () => {
    const api = [onAir({ layer: 7, instanceId: 'i-x', label: 'API: Basketball – Scorebug', itemId: undefined, takeId: undefined })];
    expect(actTargetOf(input({ playout: snapshot({}, api) }))).toMatchObject({ layer: 7, selectedItem: false });
  });
  it('no snapshot: nothing', () => {
    expect(actTargetOf(input({ playout: null }))).toBeNull();
  });
});

describe('keyCap', () => {
  it.each([
    ['Space', 'Space'],
    ['Shift+Space', '⇧Space'],
    ['ArrowRight', '→'],
    ['Escape', 'Esc'],
    ['Shift+Escape', '⇧Esc'],
    ['Ctrl+Enter', 'Ctrl+Enter'],
    [undefined, null],
  ])('%s → %s', (chord, out) => {
    expect(keyCap(chord)).toBe(out);
  });
});
