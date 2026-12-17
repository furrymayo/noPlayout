import { propertyKinds, type Blend, type Data, type DataValue, type Document, type Easing, type Element, type Mask, type Property, type ScalarSpec, type ScalarValue, type Segment, type Track, type Transform } from '../shared/designed';
import type { Timestamp } from '../host/protocol';
import type { ClockAnchor, DesignedState, PropertyState, TransitionAnchor } from './runtime-contract';

/** All durable time uses action anchors, never accumulated frame deltas (ADR 0144 §4). */
export function elapsedMs(now: Timestamp, then: Timestamp): number {
  return Math.max(0, (now.mono.run === then.mono.run ? now.mono.us - then.mono.us : now.utcUs - then.utcUs) / 1000);
}
/** `a` strictly precedes `b` under the same run/UTC rule as elapsedMs. */
export const before = (a: Timestamp, b: Timestamp): boolean => a.mono.run === b.mono.run ? a.mono.us < b.mono.us : a.utcUs < b.utcUs;
/** Forward only: anchors never move before their action (a negative mono.us is not a valid timestamp). */
export function advance(ts: Timestamp, ms: number): Timestamp {
  if (!(ms >= 0)) throw new Error('Designed anchors only advance');
  return { utcUs: ts.utcUs + ms * 1000, mono: { run: ts.mono.run, us: ts.mono.us + ms * 1000 } };
}
export function validTimestamp(value: unknown): value is Timestamp {
  if (!value || typeof value !== 'object') return false;
  const t = value as Timestamp;
  return Number.isSafeInteger(t.utcUs) && !!t.mono && typeof t.mono.run === 'string' && t.mono.run.length > 0
    && Number.isSafeInteger(t.mono.us) && t.mono.us >= 0;
}
/** Countdown ceilings the displayed unit, count-up floors; exact zero is zero (ADR 0144 §8). */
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
    if (element.properties.valueField) {
      const value = data[element.properties.valueField] as number;
      // D1: a seconds-unit field (a linked Show clock variable, whole seconds) is converted once
      // here, so every ADR 0144 §8 arithmetic downstream stays in milliseconds.
      values.valueMs = element.properties.valueUnit === 's' ? value * 1000 : value;
    }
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
/** Clocks arm at the ORIGINAL load timestamp (ADR 0144 §9), never at receipt. */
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
/**
 * ADR 0144 §5: before the first key HOLD the sampled entry value (a track without a time-zero key
 * does not glide from entry); a key's easing applies from it to the next key; after the last key
 * hold its value; Snap holds the previous value until the next key's time.
 */
function trackValue(track: Track, entry: ScalarValue, timeMs: number): ScalarValue {
  const keys = track.keyframes;
  if (!keys.length || timeMs < keys[0].timeMs) return entry;
  for (let i = 0; i + 1 < keys.length; i++) {
    const from = keys[i], to = keys[i + 1];
    if (timeMs < to.timeMs) return interpolate(from.value, to.value, ease((timeMs - from.timeMs) / (to.timeMs - from.timeMs), from.easing));
  }
  return keys[keys.length - 1].value;
}
function tracks(target: PropertyState, base: PropertyState, list: Track[], timeMs: number): void {
  for (const track of list) (target[track.elementId] as Record<string, ScalarValue>)[track.property] = trackValue(track, base[track.elementId][track.property]!, timeMs);
}
/** A transition anchored with durationMs 0 is an explicit cut: its terminal state applies from its ts (ADR 0152). */
const transitionTime = (anchor: TransitionAnchor, definitionMs: number, now: Timestamp) =>
  anchor.durationMs === 0 ? definitionMs : Math.min(anchor.durationMs, elapsedMs(now, anchor.startTs));
export interface ClockReading { valueMs: number; text: string; running: boolean }
export interface Evaluation { properties: PropertyState; clocks: Record<string, ClockReading>; segmentId?: string; timeMs: number }
/**
 * Internal clock tracks (ADR 0144 §8 plus R's clock-track rule): `running`/`valueMs` keys of the
 * CURRENT segment are timed events at startTs+keyTime (all at startTs for an explicit cut). Events
 * before the clock's anchor are already folded into that anchor by the action that produced it.
 * valueMs keys are discrete sets; easing between them is not a clock. direction/display follow
 * the evaluated properties. Data-source clocks never run: they show the bound value.
 */
function readClock(element: Extract<Element, { kind: 'clock' }>, anchor: ClockAnchor, properties: PropertyState, segment: Segment | undefined, current: DesignedState['currentSegment'], now: Timestamp): ClockReading {
  const p = properties[element.id]; const direction = p.direction!; const display = p.display!;
  if (element.properties.source !== 'internal') return { valueMs: Math.max(0, p.valueMs!), text: formatClock(p.valueMs!, direction, display), running: false };
  const sign = direction === 'up' ? 1 : -1;
  let running = anchor.running, value = anchor.valueAtTs, at = anchor.ts;
  if (segment && current) {
    const events = segment.tracks.filter(t => t.elementId === element.id && (t.property === 'running' || t.property === 'valueMs'))
      .flatMap(t => t.keyframes.map(k => ({ at: advance(current.startTs, current.explicitCut ? 0 : k.timeMs), property: t.property, value: k.value })))
      .sort((a, b) => a.at.mono.us - b.at.mono.us);
    for (const event of events) {
      if (before(event.at, at)) continue; // already folded into the anchor by the action that produced it
      if (before(now, event.at)) break;
      value += running ? sign * elapsedMs(event.at, at) : 0; at = event.at;
      if (event.property === 'running') running = event.value as boolean; else value = event.value as number;
    }
  }
  value = Math.max(0, value + (running ? sign * elapsedMs(now, at) : 0));
  return { valueMs: value, text: formatClock(value, direction, display), running };
}
export function evaluate(document: Document, state: DesignedState, now: Timestamp): Evaluation {
  const properties = structuredClone(state.baseProperties);
  const current = state.currentSegment;
  const segment = document.segments.find(s => s.id === current?.segmentId);
  const timeMs = segment && current ? current.explicitCut ? segment.durationMs : Math.min(segment.durationMs, elapsedMs(now, current.startTs)) : 0;
  if (segment) tracks(properties, state.baseProperties, segment.tracks, timeMs);
  for (const transition of state.activeTransitions) {
    const definition = document.updateTransitions.find(t => t.fieldId === transition.fieldId && t.segmentId === transition.segmentId)!;
    tracks(properties, transition.baseProperties, definition.tracks, transitionTime(transition, definition.durationMs, now));
  }
  const clocks: Evaluation['clocks'] = {};
  for (const element of document.elements) if (element.kind === 'clock') clocks[element.id] = readClock(element, state.clocks[element.id], properties, segment, current, now);
  return { properties, clocks, segmentId: segment?.id, timeMs };
}
/** Entry samples the preceding state at the NEW action's original ts; clocks re-anchor on what they showed then. */
export function enterSegment(document: Document, state: DesignedState, id: string, ts: Timestamp, explicitCut: boolean): DesignedState {
  const segment = document.segments.find(segment => segment.id === id);
  if (!segment) throw new Error('Unknown Designed segment');
  const prior = evaluate(document, state, ts);
  return { ...structuredClone(state), phase: segment.kind === 'out' ? 'ended' : 'playing', baseProperties: prior.properties,
    currentSegment: { segmentId: id, startTs: structuredClone(ts), explicitCut }, activeTransitions: [],
    clocks: Object.fromEntries(Object.entries(prior.clocks).map(([id, c]) => [id, { running: c.running, valueAtTs: c.valueMs, ts: structuredClone(ts) }])) };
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
      const valueChanged = values.valueMs !== old.valueMs, runningChanged = values.running !== old.running;
      // Start/stop/set rebase at the update's original ts; a running clock keeps running without rebasing its value (ADR 0144 §8).
      if (valueChanged || runningChanged) next.clocks[element.id] = { valueAtTs: valueChanged ? values.valueMs as number : prior.clocks[element.id].valueMs,
        running: runningChanged ? values.running as boolean : prior.clocks[element.id].running, ts: structuredClone(ts) };
    }
  }
  for (const transition of document.updateTransitions) if (changed.includes(transition.fieldId) && transition.segmentId === state.currentSegment?.segmentId) {
    next.activeTransitions = next.activeTransitions.filter(t => !(t.fieldId === transition.fieldId && t.segmentId === transition.segmentId));
    next.activeTransitions.push({ fieldId: transition.fieldId, segmentId: transition.segmentId, startTs: structuredClone(ts), durationMs: explicitCut ? 0 : transition.durationMs, baseProperties: prior.properties });
  }
  return next;
}
/**
 * The editor's canonical state for a segment (ADR 0144 §10): enter every segment in document
 * order from a fixed origin, so entry sampling carries from each segment's end into the next,
 * exactly as the runtime's editor seek does. Shared by the runtime and `evaluateTransforms`.
 */
export const EDITOR_ORIGIN: Timestamp = { utcUs: 0, mono: { run: 'designed-editor', us: 0 } };
export function canonicalState(document: Document, documentHash: string, data: unknown, segmentId: string): DesignedState {
  let next = initialState(document, documentHash, data, EDITOR_ORIGIN);
  let cursor = EDITOR_ORIGIN;
  for (const segment of document.segments) {
    next = enterSegment(document, next, segment.id, cursor, false);
    if (segment.id === segmentId) return next;
    cursor = advance(cursor, segment.durationMs);
  }
  throw new Error('unknown editor segment');
}
/** CSS `matrix(a, b, c, d, e, f)`: maps a point (x, y) to (a·x + c·y + e, b·x + d·y + f). */
export type Matrix = readonly [a: number, b: number, c: number, d: number, e: number, f: number];
export type Point = readonly [x: number, y: number];
export interface ElementTransforms {
  /** Group clipping from this same evaluated frame (D9); absent on other elements. */
  mask?: Mask;
  /** Evaluated parent-local transform: exactly the values the DOM projection sets (left/top, width/height,
   * rotate about the anchor, opacity, blend). Width/height are the raw evaluated values; the projection
   * clamps them at 0 and opacity to [0, 1] when painting, which `world` already applies. */
  local: Transform;
  world: {
    /** Maps the element's own box (0..width, 0..height) to raster pixels through every ancestor group. */
    matrix: Matrix;
    /** Painted size (clamped at 0): groups do not scale their children. */
    width: number; height: number;
    /** Raster corners TL, TR, BR, BL of the painted box. */
    corners: readonly [Point, Point, Point, Point];
    /** Anchor point in raster pixels (the rotation centre of this element). */
    anchor: Point;
    /** Rotation accumulated down the chain, degrees. */
    rotation: number;
    /** Product of the clamped opacities down the chain, as CSS composes them. */
    opacity: number;
    blend: Blend;
  };
}
const multiply = (m: Matrix, n: Matrix): Matrix => [
  m[0] * n[0] + m[2] * n[1], m[1] * n[0] + m[3] * n[1],
  m[0] * n[2] + m[2] * n[3], m[1] * n[2] + m[3] * n[3],
  m[0] * n[4] + m[2] * n[5] + m[4], m[1] * n[4] + m[3] * n[5] + m[5],
];
const apply = (m: Matrix, [x, y]: Point): Point => [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
/** The projection's `left/top` + `transform-origin` + `rotate()` as one matrix in the parent's box. */
function localMatrix(t: Transform, width: number, height: number): Matrix {
  const r = (t.rotation * Math.PI) / 180, cos = Math.cos(r), sin = Math.sin(r);
  const ox = t.anchorX * width, oy = t.anchorY * height;
  // T(x, y) · T(ox, oy) · R(r) · T(-ox, -oy)
  return [cos, sin, -sin, cos, t.x + ox - cos * ox + sin * oy, t.y + oy - sin * ox - cos * oy];
}
/** Local transforms of an already evaluated frame: the transform subset of `Evaluation.properties`. */
export function frameTransforms(document: Document, frame: Evaluation): Record<string, ElementTransforms> {
  const out: Record<string, ElementTransforms> = {};
  for (const element of document.elements) {
    const p = frame.properties[element.id];
    const local: Transform = { x: p.x!, y: p.y!, width: p.width!, height: p.height!, opacity: p.opacity!, rotation: p.rotation!, anchorX: p.anchorX!, anchorY: p.anchorY!, blend: p.blend as Blend };
    const width = Math.max(0, local.width), height = Math.max(0, local.height), opacity = Math.max(0, Math.min(1, local.opacity));
    // Elements are flat and parents precede children (a parent must name a Group declared earlier), so the parent is already done.
    const parent = element.parentId ? out[element.parentId].world : undefined;
    const own = localMatrix(local, width, height);
    const matrix = parent ? multiply(parent.matrix, own) : own;
    out[element.id] = { local, ...(element.kind === 'group' ? { mask: p.mask as Mask } : {}), world: {
      matrix, width, height,
      corners: [apply(matrix, [0, 0]), apply(matrix, [width, 0]), apply(matrix, [width, height]), apply(matrix, [0, height])],
      anchor: apply(matrix, [local.anchorX * width, local.anchorY * height]),
      rotation: (parent?.rotation ?? 0) + local.rotation,
      opacity: (parent?.opacity ?? 1) * opacity,
      blend: local.blend,
    } };
  }
  return out;
}
/**
 * D4.1 (franky, 2026-12-13): geometry for the editor canvas's handles with the preview off or
 * unavailable. Pure; the SAME evaluation the runtime paints (canonical editor state for
 * `segmentId`, evaluated at `timeMs` into it, with `data` as the draft's data), projected to the
 * parent-local transform the DOM receives plus its raster-space (world) placement. No wire change
 * and no second evaluator: U1 calls this with the displayed frame's segmentId/timeMs, or the
 * scrub point when no frame is showing.
 */
export function evaluateTransforms(document: Document, data: unknown, segmentId: string, timeMs: number): Record<string, ElementTransforms> {
  if (!Number.isFinite(timeMs) || timeMs < 0) throw new Error('invalid seek time');
  const state = canonicalState(document, '0'.repeat(64), data, segmentId);
  return frameTransforms(document, evaluate(document, state, advance(state.currentSegment!.startTs, timeMs)));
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
    if (!validTimestamp(t.startTs) || !document.updateTransitions.some(d => d.fieldId === t.fieldId && d.segmentId === t.segmentId && (d.durationMs === t.durationMs || t.durationMs === 0))) throw new Error('Invalid Designed transition');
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
