import { describe, expect, it } from 'vitest';
import type { Element, Track } from '../../shared/designed';
import { elapsedMs, formatClock, initialState, evaluate, enterSegment, updateData, mergeData } from '../../designed/evaluator';
import { document, ts } from './support';
const hash = 'e'.repeat(64);
describe('Designed timestamp evaluator', () => {
  it('uses monotonic time within a run, UTC across runs, and clamps negative gaps', () => {
    expect(elapsedMs({ ...ts(500), utcUs: -123 }, ts())).toBe(500);
    expect(elapsedMs(ts(500, 'new'), ts(100, 'old'))).toBe(400);
    expect(elapsedMs(ts(10), ts(20))).toBe(0);
  });
  it.each([
    [0, 'down', 'm:ss', '0:00'], [1, 'down', 'm:ss', '0:01'], [1000, 'down', 'm:ss', '0:01'],
    [1001, 'down', 'm:ss', '0:02'], [59999, 'up', 'm:ss', '0:59'], [60000, 'up', 'm:ss', '1:00'],
    [1, 'down', 'ss.t', '0.1'], [100, 'down', 'ss.t', '0.1'], [101, 'down', 'ss.t', '0.2'],
    [199, 'up', 'ss.t', '0.1'], [-1, 'down', 'ss.t', '0.0'], [3600000, 'up', 'm:ss', '60:00'],
  ] as const)('formats %s %s %s without an early zero', (value, direction, display, expected) => {
    expect(formatClock(value, direction, display)).toBe(expected);
  });
  it('arms at original load time; internal clocks run, data clocks hold, bound start/stop/set rebase once', () => {
    const d = document();
    d.elements.push({ ...structuredClone(d.elements[1]), id: 'data', properties: { ...structuredClone((d.elements[1] as Extract<Element, { kind: 'clock' }>).properties), source: 'data' } } as Element);
    let state = initialState(d, hash, {}, ts());
    expect(evaluate(d, state, ts(10000)).clocks).toEqual({ c: { valueMs: 60000, text: '1:00' }, data: { valueMs: 70000, text: '1:10' } });
    state = updateData(d, state, { running: false }, ts(10000), false);
    expect(evaluate(d, state, ts(20000)).clocks.c.valueMs).toBe(60000);
    state = updateData(d, state, { running: true }, ts(20000), false);
    state = updateData(d, state, { running: true }, ts(30000), false);
    expect(evaluate(d, state, ts(40000)).clocks.c.valueMs).toBe(40000);
    state = updateData(d, state, { value: 5000 }, ts(40000), false);
    expect(evaluate(d, state, ts(45001)).clocks.c).toEqual({ valueMs: 0, text: '0:00' });
  });
  it('samples interrupted tracks at ORIGINAL action time, holds terminal values, and preserves explicit cuts', () => {
    const d = document();
    d.segments[1].tracks = [{ elementId: 'r', property: 'x', keyframes: [{ timeMs: 1000, value: 200, easing: { kind: 'linear' } }] }];
    let state = enterSegment(d, initialState(d, hash, {}, ts()), 'in', ts(), false);
    expect(evaluate(d, state, ts(500)).properties.r.x).toBe(50);
    state = enterSegment(d, state, 'step', ts(500), false);
    expect(evaluate(d, state, ts(1000)).properties.r.x).toBe(125);
    expect(evaluate(d, state, ts(5000)).properties.r.x).toBe(200);
    const cut = enterSegment(d, state, 'in', ts(6000), true);
    expect(evaluate(d, cut, ts(6000)).properties.r.x).toBe(100);
  });
  it('interpolates colour, snaps discrete values, respects easing direction and exact key boundaries', () => {
    const d = document();
    d.segments[0].tracks = [
      { elementId: 'r', property: 'fillColour', keyframes: [{ timeMs: 0, value: '#000000', easing: { kind: 'linear' } }, { timeMs: 1000, value: '#ffffff', easing: { kind: 'linear' } }] },
      { elementId: 'r', property: 'blend', keyframes: [{ timeMs: 0, value: 'normal', easing: { kind: 'snap' } }, { timeMs: 1000, value: 'multiply', easing: { kind: 'snap' } }] },
      { elementId: 'r', property: 'x', keyframes: [{ timeMs: 0, value: 0, easing: { kind: 'ease-out' } }, { timeMs: 1000, value: 100, easing: { kind: 'linear' } }] },
    ];
    const s = enterSegment(d, initialState(d, hash, {}, ts()), 'in', ts(), false);
    expect(evaluate(d, s, ts(500)).properties.r).toMatchObject({ fillColour: '#808080', blend: 'normal' });
    expect(evaluate(d, s, ts(500)).properties.r.x).toBeGreaterThan(50);
    expect(evaluate(d, s, ts(1000)).properties.r).toMatchObject({ fillColour: '#ffffff', blend: 'multiply', x: 100 });
  });
  it('validates all seven field kinds transactionally and resolves only declared portable images', () => {
    const d = document(); const image = 'b'.repeat(64);
    d.assets[image] = { mediaType: 'image/png', extension: 'png' };
    d.fields.push({ kind: 'text', id: 'text', label: 'Text', required: false, default: 'safe', multiline: false },
      { kind: 'colour', id: 'colour', label: 'Colour', required: false, default: '#000000' },
      { kind: 'image', id: 'image', label: 'Image', required: false, default: image },
      { kind: 'choice', id: 'choice', label: 'Choice', required: false, default: 'one', choices: [{ value: 'one', label: 'One' }] },
      { kind: 'list', id: 'list', label: 'List', required: false, default: [1, 2], items: { kind: 'number', min: 0, max: 5 } });
    const base = mergeData(d, {}, {});
    expect(mergeData(d, base, { image: `assets/${image}.png`, list: [] })).toMatchObject({ image, list: [], text: 'safe' });
    for (const bad of [{ unknown: 1 }, { value: -1 }, { value: NaN }, { running: 1 }, { text: {} }, { colour: '#FFFfff' }, { image: 'https://invalid/image' }, { image: `../assets/${image}.png` }, { choice: 'two' }, { list: [6] }]) {
      expect(() => mergeData(d, base, bad)).toThrow(); expect(base.text).toBe('safe');
    }
  });
  it('falls back to the same default list index, not its first item or stringified JSON', () => {
    const d = document(); d.fields.push({ kind: 'list', id: 'xs', label: 'Xs', required: false, items: { kind: 'number' }, default: [10, 20] });
    d.elements[0].bindings.x = { fieldId: 'xs', index: 1 };
    const state = initialState(d, hash, { xs: [99] }, ts());
    expect(evaluate(d, state, ts()).properties.r.x).toBe(20);
  });
  it('arms transitions only on actual changed values in the current segment; interruption samples previous output', () => {
    const d = document(); d.elements[0].bindings.x = { fieldId: 'value' };
    const track: Track = { elementId: 'r', property: 'x', keyframes: [{ timeMs: 1000, value: 200, easing: { kind: 'linear' } }] };
    d.segments[0].tracks = []; d.updateTransitions = [{ fieldId: 'value', segmentId: 'in', durationMs: 1000, tracks: [track] }];
    let s = enterSegment(d, initialState(d, hash, { value: 0 }, ts()), 'in', ts(), false);
    s = updateData(d, s, { value: 100 }, ts(100), false);
    expect(evaluate(d, s, ts(600)).properties.r.x).toBe(100);
    const same = updateData(d, s, { value: 100 }, ts(600), false);
    expect(same.activeTransitions).toEqual(s.activeTransitions);
    s = updateData(d, s, { value: 50 }, ts(600), false);
    expect(evaluate(d, s, ts(1100)).properties.r.x).toBe(150);
    s = enterSegment(d, s, 'step', ts(1100), false);
    s = updateData(d, s, { value: 80 }, ts(1200), false);
    expect(s.activeTransitions).toEqual([]);
  });
});
