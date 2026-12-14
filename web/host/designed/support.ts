import type { Document } from '../../shared/designed';
import type { Timestamp } from '../protocol';
export const ts = (ms = 0, run = 'run'): Timestamp => ({ utcUs: 1_000_000 + ms * 1000, mono: { run, us: ms * 1000 } });
export const transform = { x: 0, y: 0, width: 200, height: 100, opacity: 1, rotation: 0, anchorX: 0.5, anchorY: 0.5, blend: 'normal' as const };
export const style = { font: { hash: 'a'.repeat(64), family: 'Test' }, fontSize: 48, fontWeight: 600, tracking: 0, align: 'left' as const, shrinkToFit: false, overflow: 'clip' as const, colour: '#ffffff' };
export function document(): Document {
  return { formatVersion: 1, id: 'test', name: 'Test', raster: { width: 1920, height: 1080, frameRate: { numerator: 60000, denominator: 1001 } },
    elements: [{ kind: 'rectangle', id: 'r', name: 'Rect', transform, bindings: {}, properties: { fill: { kind: 'solid', colour: '#000000' }, border: { colour: '#ffffff', width: 0 }, radius: 0 } },
      { kind: 'clock', id: 'c', name: 'Clock', transform, bindings: {}, properties: { style, direction: 'down', display: 'm:ss', source: 'internal', initialMs: 70000, running: true, valueField: 'value', runningField: 'running' } }],
    fields: [{ id: 'value', label: 'Value', kind: 'number', required: false, default: 70000, min: 0 }, { id: 'running', label: 'Running', kind: 'boolean', required: false, default: true }],
    segments: [{ id: 'in', kind: 'in', durationMs: 1000, tracks: [{ elementId: 'r', property: 'x', keyframes: [{ timeMs: 0, value: 0, easing: { kind: 'linear' } }, { timeMs: 1000, value: 100, easing: { kind: 'linear' } }] }] },
      { id: 'step', kind: 'step', durationMs: 1000, tracks: [] }, { id: 'out', kind: 'out', durationMs: 1000, tracks: [] }],
    updateTransitions: [], actions: [], assets: {}, fonts: [] };
}
export const format = { resolution: { width: 1920, height: 1080 }, frameRate: 60000 / 1001 };
export const load = (time = 0, replay = false) => ({ data: {}, renderType: 'realtime' as const, renderCharacteristics: format,
  v_noplayout: { ts: ts(time), replay, serverNow: () => ts(time) } });
