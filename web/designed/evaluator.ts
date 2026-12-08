import { propertyKinds, type Data, type DataValue, type Document, type Easing, type Element, type Property, type ScalarSpec, type ScalarValue, type Track } from '../shared/designed';
import type { Timestamp } from '../host/protocol';
import type { DesignedState, PropertyState } from './runtime-contract';

/** All durable time uses action anchors, never accumulated frame deltas. */
export function elapsedMs(now: Timestamp, then: Timestamp): number {
  return Math.max(0, (now.mono.run === then.mono.run ? now.mono.us - then.mono.us : now.utcUs - then.utcUs) / 1000);
}
export function advance(ts: Timestamp, ms: number): Timestamp {
  return { utcUs: ts.utcUs + ms * 1000, mono: { run: ts.mono.run, us: ts.mono.us + ms * 1000 } };
}
export function validTimestamp(value: unknown): value is Timestamp {
  if (!value || typeof value !== 'object') return false;
  const t = value as Timestamp;
  return Number.isSafeInteger(t.utcUs) && !!t.mono && typeof t.mono.run === 'string' && t.mono.run.length > 0
    && Number.isSafeInteger(t.mono.us) && t.mono.us >= 0;
}
export function formatClock(ms: number, direction: 'up' | 'down', display: 'm:ss' | 'ss.t'): string {
  const unit = display === 'm:ss' ? 1000 : 100;
  const n = Math.max(0, (direction === 'down' ? Math.ceil : Math.floor)(ms / unit));
  return display === 'm:ss' ? `${Math.floor(n / 60)}:${String(n % 60).padStart(2, '0')}` : `${Math.floor(n / 10)}.${n % 10}`;
}
export function assetPath(document: Document, value: string): string {
  const asset = document.assets[value];
  if (!asset) throw new Error('Undeclared Designed image');
  return `assets/${value}.${asset.extension}`;
}
function scalar(document: Document, spec: ScalarSpec, value: unknown): ScalarValue {
  switch (spec.kind) {
    case 'number': if (typeof value === 'number' && Number.isFinite(value) && (spec.min === undefined || value >= spec.min) && (spec.max === undefined || value <= spec.max)) return value; break;
    case 'boolean': if (typeof value === 'boolean') return value; break;
    case 'text': if (typeof value === 'string' && value.length <= 65536) return value; break;
    case 'colour': if (typeof value === 'string' && /^#[0-9a-f]{6}$/.test(value)) return value; break;
    case 'choice': if (typeof value === 'string' && spec.choices.some(c => c.value === value)) return value; break;
    case 'image': if (typeof value === 'string') {
      if (Object.hasOwn(document.assets, value)) return value;
      const hash = Object.keys(document.assets).find(hash => assetPath(document, hash) === value);
      if (hash) return hash;
    } break;
  }
  throw new Error('Invalid Designed field value');
}
/** Merge into a new object only after every supplied field validates; no partial application. */
export function mergeData(document: Document, current: Data, patch: unknown): Data {
  if (!patch || typeof patch !== 'object' || Array.isArray(patch)) throw new Error('Invalid Designed data');
  const entries = Object.entries(patch);
  const fields = new Map(document.fields.map(field => [field.id, field]));
  const next = Object.fromEntries(document.fields.map(field => [field.id, structuredClone(current[field.id] ?? field.default)]));
  for (const [id, value] of entries) {
    const field = fields.get(id);
    if (!field) throw new Error('Unknown Designed field');
    if (field.kind === 'list') {
      if (!Array.isArray(value) || value.length > 65536) throw new Error('Invalid Designed list');
      next[id] = value.map(item => scalar(document, field.items, item));
    } else next[id] = scalar(document, field, value);
  }
  return next;
}
const equal = (a: DataValue, b: DataValue) => Array.isArray(a) && Array.isArray(b)
  ? a.length === b.length && a.every((v, i) => v === b[i]) : a === b;
function bound(document: Document, element: Element, data: Data): Record<string, ScalarValue> {
  const values: Record<string, ScalarValue> = {};
  for (const [property, binding] of Object.entries(element.bindings)) {
    if (!binding) continue;
    const field = document.fields.find(field => field.id === binding.fieldId)!;
    const live = data[field.id];
    values[property] = field.kind === 'list' ? (live as ScalarValue[])[binding.index!] ?? field.default[binding.index!] : live as ScalarValue;
  }
  if (element.kind === 'clock') {
    if (element.properties.valueField) values.valueMs = data[element.properties.valueField] as number;
    if (element.properties.runningField) values.running = data[element.properties.runningField] as boolean;
  }
  return values;
}
export function baseProperties(document: Document, data: Data): PropertyState {
  return Object.fromEntries(document.elements.map(element => {
    let properties: Record<string, ScalarValue> = { ...element.transform };
    switch (element.kind) {
      case 'rectangle': properties = { ...properties, ...(element.properties.fill.kind === 'solid' ? { fillColour: element.properties.fill.colour } : {}), borderColour: element.properties.border.colour, borderWidth: element.properties.border.width, radius: element.properties.radius }; break;
      case 'text': { const { font: _font, ...style } = element.properties.style; properties = { ...properties, ...style, text: element.properties.text }; break; }
      case 'clock': { const { font: _font, ...style } = element.properties.style; properties = { ...properties, ...style, valueMs: element.properties.initialMs, running: element.properties.running, direction: element.properties.direction, display: element.properties.display }; break; }
      case 'image': properties = { ...properties, ...element.properties }; break;
      case 'group': properties = { ...properties, ...element.properties }; break;
    }
    return [element.id, { ...properties, ...bound(document, element, data) }];
  })) as PropertyState;
}
export function initialState(document: Document, documentHash: string, data: unknown, ts: Timestamp): DesignedState {
  const merged = mergeData(document, {}, data);
  const base = baseProperties(document, merged);
  return { version: 1, documentId: document.id, documentHash, data: merged, phase: 'loaded', baseProperties: base, activeTransitions: [],
    clocks: Object.fromEntries(document.elements.filter(e => e.kind === 'clock').map(e => [e.id, { running: base[e.id].running!, valueAtTs: base[e.id].valueMs!, ts: structuredClone(ts) }])) };
}
function bezier(x: number, points: readonly number[]): number {
  const [x1, y1, x2, y2] = points;
  const sample = (t: number, a: number, b: number) => 3 * (1 - t) ** 2 * t * a + 3 * (1 - t) * t ** 2 * b + t ** 3;
  let lo = 0, hi = 1;
  for (let i = 0; i < 48; i++) { const mid = (lo + hi) / 2; if (sample(mid, x1, x2) < x) lo = mid; else hi = mid; }
  return sample((lo + hi) / 2, y1, y2);
}
function ease(x: number, easing: Easing): number {
  switch (easing.kind) {
    case 'linear': return x;
    case 'snap': return x < 1 ? 0 : 1;
    case 'ease-out': return bezier(x, [0, 0, 0.58, 1]);
    case 'ease-in-out': return bezier(x, [0.42, 0, 0.58, 1]);
    case 'cubic-bezier': return bezier(x, easing.controlPoints);
  }
}
function interpolate(a: ScalarValue, b: ScalarValue, t: number): ScalarValue {
  if (typeof a === 'number' && typeof b === 'number') return a + (b - a) * t;
  if (typeof a === 'string' && typeof b === 'string' && /^#[0-9a-f]{6}$/.test(a) && /^#[0-9a-f]{6}$/.test(b)) {
    return '#' + [1, 3, 5].map(offset => Math.max(0, Math.min(255, Math.round(Number.parseInt(a.slice(offset, offset + 2), 16) + (Number.parseInt(b.slice(offset, offset + 2), 16) - Number.parseInt(a.slice(offset, offset + 2), 16)) * t))).toString(16).padStart(2, '0')).join('');
  }
  return t < 1 ? a : b;
}
function trackValue(track: Track, base: ScalarValue, timeMs: number): ScalarValue {
  let prior = { timeMs: 0, value: base, easing: { kind: 'linear' } as Easing };
  for (const key of track.keyframes) {
    if (timeMs < key.timeMs) return interpolate(prior.value, key.value, ease((timeMs - prior.timeMs) / (key.timeMs - prior.timeMs), prior.easing));
    prior = key;
  }
  return prior.value;
}
function tracks(target: PropertyState, base: PropertyState, list: Track[], timeMs: number): void {
  for (const track of list) (target[track.elementId] as Record<string, ScalarValue>)[track.property] = trackValue(track, base[track.elementId][track.property]!, timeMs);
}
export interface Evaluation { properties: PropertyState; clocks: Record<string, { valueMs: number; text: string }>; segmentId?: string; timeMs: number }
export function evaluate(document: Document, state: DesignedState, now: Timestamp): Evaluation {
  const properties = structuredClone(state.baseProperties);
  const current = state.currentSegment;
  const segment = document.segments.find(s => s.id === current?.segmentId);
  const timeMs = segment && current ? current.explicitCut ? segment.durationMs : Math.min(segment.durationMs, elapsedMs(now, current.startTs)) : 0;
  if (segment) tracks(properties, state.baseProperties, segment.tracks, timeMs);
  for (const transition of state.activeTransitions) {
    const definition = document.updateTransitions.find(t => t.fieldId === transition.fieldId && t.segmentId === transition.segmentId)!;
    tracks(properties, transition.baseProperties, definition.tracks, Math.min(transition.durationMs, elapsedMs(now, transition.startTs)));
  }
  const clocks: Evaluation['clocks'] = {};
  for (const element of document.elements) if (element.kind === 'clock') {
    const p = properties[element.id]; const anchor = state.clocks[element.id];
    const direction = p.direction!; const running = anchor.running && element.properties.source === 'internal';
    const valueMs = Math.max(0, anchor.valueAtTs + (running ? elapsedMs(now, anchor.ts) * (direction === 'up' ? 1 : -1) : 0));
    clocks[element.id] = { valueMs, text: formatClock(valueMs, direction, p.display!) };
  }
  return { properties, clocks, segmentId: segment?.id, timeMs };
}
export function enterSegment(document: Document, state: DesignedState, id: string, ts: Timestamp, explicitCut: boolean): DesignedState {
  const segment = document.segments.find(segment => segment.id === id);
  if (!segment) throw new Error('Unknown Designed segment');
  const prior = evaluate(document, state, ts);
  return { ...structuredClone(state), phase: segment.kind === 'out' ? 'ended' : 'playing', baseProperties: prior.properties,
    currentSegment: { segmentId: id, startTs: structuredClone(ts), explicitCut }, activeTransitions: [] };
}
export function updateData(document: Document, state: DesignedState, patch: unknown, ts: Timestamp, explicitCut: boolean): DesignedState {
  const data = mergeData(document, state.data, patch);
  const changed = document.fields.filter(field => !equal(state.data[field.id], data[field.id])).map(field => field.id);
  const next = structuredClone(state); next.data = data;
  if (!changed.length) return next;
  const prior = evaluate(document, state, ts);
  for (const element of document.elements) {
    const old = bound(document, element, state.data), values = bound(document, element, data);
    for (const [property, value] of Object.entries(values)) if (old[property] !== value) (next.baseProperties[element.id] as Record<string, ScalarValue>)[property] = value;
    if (element.kind === 'clock') {
      const oldAnchor = next.clocks[element.id];
      const valueChanged = values.valueMs !== old.valueMs, runningChanged = values.running !== old.running;
      if (valueChanged || runningChanged) next.clocks[element.id] = { valueAtTs: valueChanged ? values.valueMs as number : prior.clocks[element.id].valueMs,
        running: runningChanged ? values.running as boolean : oldAnchor.running, ts: structuredClone(ts) };
    }
  }
  for (const transition of document.updateTransitions) if (changed.includes(transition.fieldId) && transition.segmentId === state.currentSegment?.segmentId) {
    next.activeTransitions = next.activeTransitions.filter(t => !(t.fieldId === transition.fieldId && t.segmentId === transition.segmentId));
    next.activeTransitions.push({ fieldId: transition.fieldId, segmentId: transition.segmentId, startTs: explicitCut ? advance(ts, -transition.durationMs) : structuredClone(ts), durationMs: transition.durationMs, baseProperties: prior.properties });
  }
  return next;
}
/** Restore is an untrusted edge: reject extra ids, invalid property values and malformed anchors. */
export function validateState(document: Document, hash: string, input: unknown): DesignedState {
  if (!input || typeof input !== 'object' || JSON.stringify(input).length > 4 * 1024 * 1024) throw new Error('Invalid Designed checkpoint');
  const state = input as DesignedState;
  if (state.version !== 1 || state.documentId !== document.id || state.documentHash !== hash || !['loaded', 'playing', 'ended'].includes(state.phase)) throw new Error('Mismatched Designed checkpoint');
  const data = mergeData(document, {}, state.data);
  if (JSON.stringify(data) !== JSON.stringify(state.data)) throw new Error('Incomplete Designed checkpoint data');
  const validateProperties = (values: PropertyState) => {
    if (!values || Object.keys(values).length !== document.elements.length) throw new Error('Invalid Designed property state');
    for (const element of document.elements) {
      const p = values[element.id], kinds = propertyKinds(element);
      if (!p || Object.keys(p).length !== Object.keys(baseProperties(document, data)[element.id]).length) throw new Error('Invalid Designed element state');
      for (const [key, value] of Object.entries(p)) {
        const kind = kinds[key as Property];
        const domains: Record<string, readonly string[]> = { blend: ['normal', 'multiply', 'screen', 'overlay', 'darken', 'lighten'], align: ['left', 'center', 'right'], overflow: ['clip', 'ellipsis', 'wrap'], fit: ['contain', 'cover', 'stretch'], mask: ['none', 'rectangle', 'ellipse'], direction: ['up', 'down'], display: ['m:ss', 'ss.t'] };
        if (!kind || (kind === 'number' ? typeof value !== 'number' || !Number.isFinite(value) : kind === 'boolean' ? typeof value !== 'boolean' : kind === 'colour' ? typeof value !== 'string' || !/^#[0-9a-f]{6}$/.test(value) : kind === 'image' ? typeof value !== 'string' || !Object.hasOwn(document.assets, value) : domains[kind] ? !domains[kind].includes(value as string) : typeof value !== 'string' || value.length > 65536)) throw new Error('Invalid Designed property value');
      }
    }
  };
  validateProperties(state.baseProperties);
  const segment = state.currentSegment;
  if (segment && (!document.segments.some(s => s.id === segment.segmentId) || !validTimestamp(segment.startTs) || typeof segment.explicitCut !== 'boolean')) throw new Error('Invalid Designed segment anchor');
  if (!Array.isArray(state.activeTransitions) || state.activeTransitions.length > document.updateTransitions.length) throw new Error('Invalid Designed transitions');
  for (const t of state.activeTransitions) {
    if (!validTimestamp(t.startTs) || !document.updateTransitions.some(d => d.fieldId === t.fieldId && d.segmentId === t.segmentId && d.durationMs === t.durationMs)) throw new Error('Invalid Designed transition');
    validateProperties(t.baseProperties);
  }
  const clocks = document.elements.filter(e => e.kind === 'clock');
  if (!state.clocks || Object.keys(state.clocks).length !== clocks.length) throw new Error('Invalid Designed clocks');
  for (const element of clocks) {
    const c = state.clocks[element.id];
    if (!c || typeof c.running !== 'boolean' || !Number.isFinite(c.valueAtTs) || c.valueAtTs < 0 || !validTimestamp(c.ts)) throw new Error('Invalid Designed clock anchor');
  }
  return structuredClone(state);
}
