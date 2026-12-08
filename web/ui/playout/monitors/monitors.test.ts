import { describe, expect, it } from 'vitest';
import type { ChannelHealthView, CuedEntry, OnAirEntry, PlayoutSnapshot, Show } from '../../lib/types.ts';
import { activeChannel, onAirByLayer, previewFooter, previewHeader, selectedChannel, tabsFor, whileVisible } from './monitors.ts';

const entry = (layer: number, label: string, instanceId = `i${layer}`): OnAirEntry => ({
  takeSeq: 1,
  layer,
  instanceId,
  generation: 1,
  label,
  graphicName: label,
  phase: 'loaded',
  step: 1,
  stepCount: 1,
  atEnd: false,
  journalLen: 0,
});

describe('activeChannel (UI.md §2.2: tabs follow the selected item)', () => {
  const ids = ['1', '2'];
  it('follows the selected item; a click holds until the selection moves', () => {
    expect(activeChannel(ids, 'a', '2', { chosen: null, forSelected: null })).toBe('2');
    expect(activeChannel(ids, 'a', '2', { chosen: '1', forSelected: 'a' })).toBe('1');
    expect(activeChannel(ids, 'b', '2', { chosen: '1', forSelected: 'a' })).toBe('2');
  });
  it('nothing selected: the last click, else the first channel', () => {
    expect(activeChannel(ids, null, null, { chosen: null, forSelected: null })).toBe('1');
    expect(activeChannel(ids, null, null, { chosen: '2', forSelected: 'x' })).toBe('2');
    expect(activeChannel(ids, null, null, { chosen: '9', forSelected: null })).toBe('1');
    expect(activeChannel([], 'a', '1', { chosen: null, forSelected: null })).toBeNull();
  });
  it('selectedChannel reads the item target from the document', () => {
    const doc = { items: [{ id: 'a', target: { channelId: '2', layer: 3 } }] } as unknown as Show;
    expect(selectedChannel(doc, 'a')).toBe('2');
    expect(selectedChannel(doc, 'z')).toBeNull();
    expect(selectedChannel(null, 'a')).toBeNull();
  });
});

describe('tabsFor: red dot, amber ▲, ● !', () => {
  const playout = {
    channels: { '1': { renderer: 'active', onAir: [entry(1, '10 Scorebug')] }, '2': { renderer: 'active', onAir: [] } },
  } as unknown as PlayoutSnapshot;
  const health = [
    { id: '1', name: 'Main', recovery: { standby: { state: 'ready', eligibility: 'exact', launchFailures: 0 }, instances: [], pages: [] } },
    { id: '2', name: 'Video Board', recovery: { standby: { state: 'rebuilding', eligibility: 'not-ready', launchFailures: 0 }, instances: [], pages: [] } },
  ] as unknown as ChannelHealthView[];
  it('derives every mark', () => {
    const tabs = tabsFor({
      ids: ['1', '2'],
      name: (id) => (id === '1' ? 'Main' : 'Video Board'),
      active: '1',
      playout,
      channels: health,
      degraded: [{ channelId: '2', step: 'Video Board, starting the NDI sender', error: 'x', undoError: '' }],
      now: new Date(),
    });
    expect(tabs).toEqual([
      { id: '1', name: 'Main', active: true, onAir: true, warn: false, degraded: false },
      { id: '2', name: 'Video Board', active: false, onAir: false, warn: true, degraded: true },
    ]);
  });
});

describe('preview header and footer (§2.2 Δ10)', () => {
  const cued: CuedEntry = { itemId: 'x', takeId: 12, name: 'L3 · #11 Carter', layer: 3, phase: 'loaded' };
  it('names the cued item with its Take ID', () => {
    expect(previewHeader(cued)).toEqual({ takeId: 12, name: 'L3 · #11 Carter' });
    expect(previewHeader(undefined)).toBeNull();
  });
  it('says what the take replaces', () => {
    expect(previewFooter(cued, [])).toBe('Takes to Layer 3');
    expect(previewFooter(cued, [entry(3, '11 L3 · #23 Mitchell')])).toBe('Takes to Layer 3 · replaces 11 L3 · #23 Mitchell on air');
    expect(previewFooter(undefined, [])).toBeNull();
  });
  it('strip order is by layer', () => {
    expect(onAirByLayer({ renderer: 'active', onAir: [entry(5, 'b'), entry(1, 'a')] }).map((e) => e.layer)).toEqual([1, 5]);
  });
});

describe('whileVisible (ADR-G: hidden tiles close their socket)', () => {
  it('starts when visible, stops when hidden, restarts when back', () => {
    const listeners: (() => void)[] = [];
    let hidden = false;
    const doc = {
      get hidden() {
        return hidden;
      },
      addEventListener: (_: string, f: () => void) => listeners.push(f),
      removeEventListener: () => listeners.splice(0),
    } as unknown as Document;
    const log: string[] = [];
    const off = whileVisible(() => {
      log.push('start');
      return () => log.push('stop');
    }, doc);
    hidden = true;
    listeners.forEach((f) => f());
    hidden = false;
    listeners.forEach((f) => f());
    off();
    expect(log).toEqual(['start', 'stop', 'start', 'stop']);
  });
});
