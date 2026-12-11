import { describe, expect, it } from 'vitest';
import type { PlayoutSnapshot, RundownItem, Show } from '../../lib/types.ts';
import { panelFor, resetBody, resetNeedsConfirm, resetToast } from './data.ts';

const item = (over: Partial<RundownItem> = {}): RundownItem => ({
  id: 'a',
  takeId: 12,
  name: 'L3 · #11 Carter',
  groupId: null,
  graphic: { id: 'g', versionHash: 'h' },
  data: { firstName: 'ALEX' },
  target: { channelId: '1', layer: 3 },
  liveUpdate: true,
  mappings: [],
  pinnedActions: [],
  links: {}, hiddenActions: [],
  ...over,
});
const doc = (i: RundownItem): Show => ({ schemaVersion: 2, variables: [], id: 's', name: 'Show', groups: [], items: [i], dataSources: [], takeIdKeys: [] });
const snap = (over: Partial<PlayoutSnapshot> = {}): PlayoutSnapshot => ({
  rev: 1,
  serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [],
  show: { id: 's', name: 'Show', revision: 1 },
  selected: 'a',
  tally: [{ itemId: 'a', takeId: 12, name: 'L3 · #11 Carter', onAir: [], cued: ['1'] }],
  channels: {},
  pending: {},
  autosave: { state: 'saved' },
  ...over,
});
const names = (id: string) => (id === '1' ? 'Main' : 'Video Board');

describe('panelFor (UI.md §2.2 title states, §2.5)', () => {
  it.each([0, 1, 2].flatMap(linked => [false, true].map(liveUpdate => ({ linked, liveUpdate }))))(
    'Reset wording with $linked linked fields and liveUpdate=$liveUpdate', ({ linked, liveUpdate }) => {
      const links: RundownItem['links'] = {};
      if (linked >= 1) links.firstName = { variableId: 'home', format: 'as-is' };
      if (linked >= 2) links.number = { variableId: 'score', format: 'identity' };
      const s = snap({ tally: [{ itemId: 'a', takeId: 12, name: 'Matchup', onAir: [{ channel: '1', layer: 3 }, { channel: '2', layer: 1 }], cued: [] }] });
      const m = panelFor(doc(item({ name: 'Matchup', links, liveUpdate })), s, names)!;
      expect.soft(resetToast(m)).toBe(`Matchup reset to the graphic's defaults${linked ? ' · linked fields unchanged' : ''}${liveUpdate ? ' · Ctrl+Z undoes' : ''}`);
      expect(resetBody(m)).toBe(linked
        ? "Matchup is on air on Main and Video Board. Its typed fields go to air with their default values at once, and this can't be undone. Linked fields keep their show variables."
        : "Matchup is on air on Main and Video Board. The default values go to air at once, and this can't be undone.");
      expect(resetNeedsConfirm(m)).toBe(liveUpdate);
    },
  );
  it('cued, not on air: CUED chip, "Not on air yet", actions wait', () => {
    const m = panelFor(doc(item()), snap(), names)!;
    expect(m.title).toEqual({ takeId: 12, name: 'L3 · #11 Carter', chip: 'cued', chipText: 'CUED', sub: 'Not on air yet', frozen: false });
    expect(m.actionsEnabled).toBe(false);
    expect(m.actionsHint).toBe('Actions work once L3 · #11 Carter is on air.');
    expect(m.pendingText).toBeNull();
  });
  it('on air with live updates: ON AIR chip, "changes go live", actions work', () => {
    const s = snap({ tally: [{ itemId: 'a', takeId: 12, name: 'x', onAir: [{ channel: '1', layer: 3 }], cued: ['1'] }] });
    const m = panelFor(doc(item()), s, names)!;
    expect(m.title.chip).toBe('onAir');
    expect(m.title.sub).toBe('changes go live');
    expect(m.actionsEnabled).toBe(true);
    expect(m.onAirChannels).toEqual(['Main']);
    expect(resetNeedsConfirm(m)).toBe(true);
    expect(resetBody(m)).toBe("L3 · #11 Carter is on air on Main. The default values go to air at once, and this can't be undone.");
    expect(resetToast(m)).toBe("L3 · #11 Carter reset to the graphic's defaults · Ctrl+Z undoes");
  });
  it('frozen: ❄ chip, pending footer counts, reset needs no confirm and the toast drops Undo', () => {
    const s = snap({
      tally: [{ itemId: 'a', takeId: 12, name: 'x', onAir: [{ channel: '1', layer: 3 }, { channel: '2', layer: 1 }], cued: [] }],
      pending: { a: ['firstName', 'number'] },
    });
    const m = panelFor(doc(item({ liveUpdate: false })), s, names)!;
    expect(m.title.frozen).toBe(true);
    expect(m.title.sub).toBeNull();
    expect(m.pendingText).toBe('2 changes not sent');
    expect(resetNeedsConfirm(m)).toBe(false);
    expect(resetToast(m)).toBe("L3 · #11 Carter reset to the graphic's defaults");
    expect(m.onAirChannels).toEqual(['Main', 'Video Board']);
    expect(panelFor(doc(item({ liveUpdate: false })), snap({ pending: { a: ['x'] } }), names)!.pendingText).toBe('1 change not sent');
  });
  it('nothing selected or no document: null; no chip when neither cued nor on air', () => {
    expect(panelFor(doc(item()), snap({ selected: null }), names)).toBeNull();
    expect(panelFor(null, snap(), names)).toBeNull();
    const m = panelFor(doc(item()), snap({ tally: [] }), names)!;
    expect(m.title.chip).toBeNull();
    expect(m.title.sub).toBeNull();
  });
});
