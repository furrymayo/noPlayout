import { describe, expect, it } from 'vitest';
import type { ChannelPlayout, OgrafManifest, OnAirEntry, RecoveryHealth, Show } from '../../lib/types.ts';
import { actionNameFor, chipsFor, hasPayload, pinnedFor } from './strip.ts';

const entry = (over: Partial<OnAirEntry> = {}): OnAirEntry => ({
  takeSeq: 1,
  layer: 1,
  instanceId: 'i-scorebug',
  generation: 1,
  label: '10 Scorebug',
  graphicName: 'Basketball – Scorebug',
  itemId: 'item-10',
  takeId: 10,
  phase: 'loaded',
  step: 1,
  stepCount: 1,
  atEnd: false,
  journalLen: 12,
  ...over,
});

const manifest: OgrafManifest = {
  id: 'bball-scorebug',
  name: 'Basketball – Scorebug',
  customActions: [
    { id: 'startClock', name: 'Start clock' },
    { id: 'stopClock', name: 'Stop clock' },
    { id: 'setClock', name: 'Set clock', schema: { type: 'object', properties: { gameClock: { type: 'string' } } } },
    { id: 'showMessage', name: 'Show message', schema: { type: 'object', properties: { text: { type: 'string' } } } },
    { id: 'noName', name: '' },
  ],
};

const doc = {
  items: [
    { id: 'item-10', takeId: 10, name: 'Scorebug', graphic: { id: 'g1', versionHash: 'h' }, pinnedActions: ['startClock', 'stopClock', 'setClock', 'gone'] },
  ],
} as unknown as Show;

const ctx = { channelName: 'Main', now: new Date(), actionName: (id: string) => id };
const manifestFor = (id: string) => (id === 'g1' ? manifest : null);

describe('pinned actions (UI.md §2.10 a)', () => {
  it('keeps the item order, drops unknown ids, marks a payload with …', () => {
    expect(pinnedFor(entry(), doc, manifestFor).map((p) => p.label)).toEqual(['Start clock', 'Stop clock', 'Set clock…']);
    expect(pinnedFor(entry(), doc, manifestFor)[2]?.schema).toEqual({ type: 'object', properties: { gameClock: { type: 'string' } } });
  });
  it('an API instance or a manifest not yet loaded has none', () => {
    expect(pinnedFor(entry({ itemId: undefined }), doc, manifestFor)).toEqual([]);
    expect(pinnedFor(entry(), doc, () => null)).toEqual([]);
    expect(hasPayload({ id: 'x', name: 'X', schema: { type: 'object', properties: {} } })).toBe(false);
  });
});

describe('chipsFor', () => {
  const channel: ChannelPlayout = {
    renderer: 'active',
    onAir: [entry({ layer: 5, instanceId: 'i-ticker', label: '14 Ticker', takeId: 14, itemId: 'item-14', step: 2, stepCount: 3 }), entry()],
  };
  it('one chip per instance by layer, with text, step and notes', () => {
    const recovery: RecoveryHealth = {
      standby: { state: 'ready', eligibility: 'exact', launchFailures: 0 },
      pages: [],
      instances: [
        {
          instanceId: 'i-ticker',
          generation: 1,
          layer: 5,
          cued: false,
          journalLen: 1,
          copyOnAir: { fidelity: 'replayedTimed', timers: [{ label: 'item', kind: 'timer', declared: true }] },
        },
      ],
    };
    const chips = chipsFor({ channel, recovery, document: doc, manifestFor, ctx });
    expect(chips.map((c) => c.text)).toEqual(['L1 · 10 Scorebug', 'L5 · 14 Ticker']);
    expect(chips[0]).toMatchObject({ step: null, phase: null, notes: [], tags: { first: '', more: null } });
    expect(chips[0]!.pinned.map((p) => p.id)).toEqual(['startClock', 'stopClock', 'setClock']);
    expect(chips[1]).toMatchObject({ step: '2/3', tags: { first: '▲ item may differ', more: null }, pinned: [] });
  });
  it('chip quarantine uses that graphic’s action label, not a raw action id', () => {
    const recovery: RecoveryHealth = { standby: { state: 'ready', eligibility: 'exact', launchFailures: 0 }, pages: [],
      instances: [{ instanceId: 'i-scorebug', generation: 1, layer: 1, cued: false, journalLen: 1, quarantined: { actionId: 'showMessage', atUtcMs: 1 } }] };
    const [chip] = chipsFor({ channel: { renderer: 'active', onAir: [entry()] }, recovery, document: doc, manifestFor, ctx });
    expect(chip!.notes[0]!.tag).toBe('▲ "Show message" froze this graphic and was skipped');
  });
  it('phase words and an empty channel', () => {
    const c = chipsFor({ channel: { renderer: 'active', onAir: [entry({ phase: 'loading' })] }, recovery: undefined, document: null, manifestFor, ctx });
    expect(c[0]!.phase).toBe('loading…');
    expect(chipsFor({ channel: undefined, recovery: undefined, document: null, manifestFor, ctx })).toEqual([]);
  });
  it('actionNameFor resolves a quarantined id through the manifest', () => {
    expect(actionNameFor(entry(), doc, manifestFor)('showMessage')).toBe('Show message');
    expect(actionNameFor(entry(), doc, manifestFor)('noName')).toBe('noName');
    expect(actionNameFor(undefined, doc, manifestFor)('x')).toBe('x');
  });
});
