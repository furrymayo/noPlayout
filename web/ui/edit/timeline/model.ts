import { propertyKinds, type Document, type Element, type Keyframe, type Property, type ScalarValue, type Track, type UpdateTransition } from '../../../shared/designed';
import { freshId, insist, propertyValid } from '../fields/model';
import { copyJson as structuredClone } from '../../lib/clone';
export function segmentName(kind: 'in' | 'step' | 'out', index: number): string { return kind === 'in' ? 'In' : kind === 'out' ? 'Out' : `Step ${index}`; }
export function addStep(d: Document): Document {
  insist(d.segments.length < 128);
  const next = structuredClone(d); next.segments.splice(next.segments.length - 1, 0, { kind: 'step', id: freshId('step'), durationMs: 1000, tracks: [] }); return next;
}
export function removeSegment(d: Document, id: string): Document {
  insist(d.segments.find(s => s.id === id)?.kind === 'step' && !d.actions.some(a => a.kind === 'jumpToSegment' && a.segmentId === id) && !d.updateTransitions.some(u => u.segmentId === id));
  return { ...structuredClone(d), segments: d.segments.filter(s => s.id !== id) };
}
export function setDuration(d: Document, id: string, durationMs: number): Document {
  const s = d.segments.find(s => s.id === id); insist(s && Number.isFinite(durationMs) && durationMs >= 0 && durationMs <= 86400000 && s.tracks.every(t => t.keyframes.every(k => k.timeMs <= durationMs)));
  const next = structuredClone(d); next.segments.find(s => s.id === id)!.durationMs = durationMs; return next;
}
export function trackValue(e: Element, p: Property): ScalarValue {
  if (p in e.transform) return e.transform[p as keyof typeof e.transform];
  if (e.kind === 'rectangle') {
    if (p === 'fillColour' && e.properties.fill.kind === 'solid') return e.properties.fill.colour;
    if (p === 'borderColour') return e.properties.border.colour;
    if (p === 'borderWidth') return e.properties.border.width;
    if (p === 'radius') return e.properties.radius;
  }
  if (e.kind === 'text' || e.kind === 'clock') {
    if (p in e.properties.style) return e.properties.style[p as Exclude<keyof typeof e.properties.style, 'font'>];
    if (p === 'text' && e.kind === 'text') return e.properties.text;
    if (e.kind === 'clock') {
      if (p === 'valueMs') return e.properties.initialMs;
      if (p === 'running') return e.properties.running;
      if (p === 'direction') return e.properties.direction;
      if (p === 'display') return e.properties.display;
    }
  }
  if (e.kind === 'image') { if (p === 'assetHash') return e.properties.assetHash; if (p === 'fit') return e.properties.fit; }
  if (e.kind === 'group' && p === 'mask') return e.properties.mask;
  throw new Error('Property unavailable');
}
export function putKeyframe(d: Document, track: Track, durationMs: number, key: Keyframe, oldTime?: number): Track {
  const e = d.elements.find(e => e.id === track.elementId), kind = e && propertyKinds(e)[track.property];
  insist(e && kind && Number.isFinite(key.timeMs) && key.timeMs >= 0 && key.timeMs <= durationMs && propertyValid(e, track.property, key.value, d));
  const curve = key.easing;
  if (curve.kind === 'cubic-bezier') insist(curve.controlPoints.length === 4 && curve.controlPoints.every(Number.isFinite) && curve.controlPoints[0] >= 0 && curve.controlPoints[0] <= 1 && curve.controlPoints[2] >= 0 && curve.controlPoints[2] <= 1);
  if (kind !== 'number' && kind !== 'colour') insist(curve.kind === 'snap');
  const keys = track.keyframes.filter(k => k.timeMs !== (oldTime ?? key.timeMs));
  insist(!keys.some(k => k.timeMs === key.timeMs) && keys.length < 4096);
  keys.push(structuredClone(key)); keys.sort((a, b) => a.timeMs - b.timeMs);
  // Correlation of property/value was checked above, not widened in the shared contract.
  return { ...track, keyframes: keys } as Track;
}
export function setUpdate(d: Document, update: UpdateTransition, old?: { fieldId: string; segmentId: string }): Document {
  insist(d.fields.some(f => f.id === update.fieldId) && d.segments.some(s => s.id === update.segmentId));
  insist(Number.isFinite(update.durationMs) && update.durationMs >= 0 && update.durationMs <= 86400000 && update.tracks.every(t => t.keyframes.every(k => k.timeMs <= update.durationMs)));
  const next = structuredClone(d);
  next.updateTransitions = next.updateTransitions.filter(u => !(u.fieldId === (old?.fieldId ?? update.fieldId) && u.segmentId === (old?.segmentId ?? update.segmentId)));
  next.updateTransitions.push(structuredClone(update)); return next;
}
