import type { Binding, Document, Element, Field, Property, ScalarSpec, ScalarValue, TextStyle } from '../../../shared/designed';
import { propertyKinds } from '../../../shared/designed';
import type { DocumentChange } from '../../../shared/editor-ui';
import { apply, editorFlag, inverse, localMatrix, multiply, worldMatrix } from '../canvas/geometry';

export class DraftHistory {
  document: Document; revision: number; editSequence = 0;
  private saved: string; private past: Document[] = []; private future: Document[] = []; private transaction?: string;
  constructor(document: Document, revision: number, private readonly limit = 100) {
    this.document = structuredClone(document); this.revision = revision; this.saved = JSON.stringify(document);
  }
  get dirty() { return JSON.stringify(this.document) !== this.saved; }
  get canUndo() { return this.past.length > 0; }
  get canRedo() { return this.future.length > 0; }
  change(next: Document, change: DocumentChange): void {
    if (next.id !== this.document.id) throw new Error('Draft identity changed');
    if (JSON.stringify(next) === JSON.stringify(this.document)) return;
    if (!(change.coalesce && this.transaction === change.transactionId)) {
      this.past.push(this.document); if (this.past.length > this.limit) this.past.shift();
    }
    this.document = structuredClone(next); this.transaction = change.coalesce ? change.transactionId : undefined;
    this.future = []; this.editSequence++;
  }
  undo(): boolean {
    const d = this.past.pop(); if (!d) return false;
    this.future.push(this.document); this.document = d; this.transaction = undefined; this.editSequence++; return true;
  }
  redo(): boolean {
    const d = this.future.pop(); if (!d) return false;
    this.past.push(this.document); this.document = d; this.transaction = undefined; this.editSequence++; return true;
  }
  /** Save acknowledges its submitted snapshot, not any newer local gestures. */
  markSaved(submitted: Document, revision: number): void { this.saved = JSON.stringify(submitted); this.revision = revision; this.transaction = undefined; this.editSequence++; }
}
export const DOMAINS = {
  blend: ['normal', 'multiply', 'screen', 'overlay', 'darken', 'lighten'], align: ['left', 'center', 'right'],
  overflow: ['clip', 'ellipsis', 'wrap'], fit: ['contain', 'cover', 'stretch'], mask: ['none', 'rectangle', 'ellipse'],
  direction: ['up', 'down'], display: ['m:ss', 'ss.t'],
} as const;
export function propertyValue(e: Element, p: Property): ScalarValue | undefined {
  if (p in e.transform) return e.transform[p as keyof typeof e.transform];
  const props = e.properties;
  if ('style' in props && p in props.style) return props.style[p as Exclude<keyof TextStyle, 'font'>];
  if (e.kind === 'rectangle') {
    if (p === 'fillColour') return e.properties.fill.kind === 'solid' ? e.properties.fill.colour : undefined;
    if (p === 'borderColour') return e.properties.border.colour;
    if (p === 'borderWidth') return e.properties.border.width;
  }
  if (e.kind === 'clock' && p === 'valueMs') return e.properties.initialMs;
  if (p in props) return (props as unknown as Record<string, ScalarValue>)[p];
}
function writable(d: Document, id: string): Element {
  const e = d.elements.find(e => e.id === id);
  if (!e || editorFlag(d, id, 'locked')) throw new Error('Element is missing or locked');
  return e;
}
export function validateValue(e: Element, p: Property, value: ScalarValue): void {
  const kind = propertyKinds(e)[p]; if (!kind) throw new Error('Property not supported');
  if (kind === 'number') {
    if (typeof value !== 'number' || !Number.isFinite(value)) throw new Error('Finite number required');
    if (['width','height','borderWidth','radius','valueMs'].includes(p) && value < 0) throw new Error('Negative size or time');
    if (['opacity','anchorX','anchorY'].includes(p) && (value < 0 || value > 1)) throw new Error('Value outside unit interval');
    if (p === 'fontSize' && value <= 0) throw new Error('Font size must be positive');
    if (p === 'fontWeight' && (!Number.isInteger(value) || value < 1 || value > 1000)) throw new Error('Invalid font weight');
  } else if (kind === 'boolean') { if (typeof value !== 'boolean') throw new Error('Boolean required'); }
  else if (typeof value !== 'string' || value.length > 65536) throw new Error('Text required');
  else if (kind === 'colour' && !/^#[0-9a-f]{6}$/.test(value)) throw new Error('Colour required');
  else if (kind === 'image' && !/^[0-9a-f]{64}$/.test(value)) throw new Error('Asset required');
  else if (kind in DOMAINS && !(DOMAINS[kind as keyof typeof DOMAINS] as readonly string[]).includes(value)) throw new Error('Unsupported choice');
}
export function changeProperty(d: Document, id: string, p: Property, value: ScalarValue): Document {
  const result = structuredClone(d), e = writable(result, id); validateValue(e, p, value);
  if (p === 'assetHash' && (typeof value !== 'string' || !result.assets[value])) throw new Error('Undeclared asset');
  if (p in e.transform) (e.transform as unknown as Record<string, ScalarValue>)[p] = value;
  else if ('style' in e.properties && p in e.properties.style) (e.properties.style as unknown as Record<string, ScalarValue>)[p] = value;
  else if (e.kind === 'rectangle' && p === 'fillColour' && e.properties.fill.kind === 'solid') e.properties.fill.colour = value as string;
  else if (e.kind === 'rectangle' && p === 'borderColour') e.properties.border.colour = value as string;
  else if (e.kind === 'rectangle' && p === 'borderWidth') e.properties.border.width = value as number;
  else if (e.kind === 'clock' && p === 'valueMs') e.properties.initialMs = value as number;
  else (e.properties as unknown as Record<string, ScalarValue>)[p] = value;
  return result;
}
export function compatible(e: Element, p: Property, field: Field): boolean {
  const spec: ScalarSpec = field.kind === 'list' ? field.items : field;
  const kind = propertyKinds(e)[p];
  if (kind === 'text') return spec.kind === 'text' || spec.kind === 'choice';
  if (kind === 'image' || kind === 'colour' || kind === 'number' || kind === 'boolean') return spec.kind === kind;
  return !!kind && kind in DOMAINS && spec.kind === 'choice' && spec.choices.length > 0 &&
    spec.choices.every(c => (DOMAINS[kind as keyof typeof DOMAINS] as readonly string[]).includes(c.value));
}
export function propertyBinding(e: Element, p: Property): Binding | undefined {
  const binding = (e.bindings as Partial<Record<Property, Binding>>)[p];
  if (binding || e.kind !== 'clock') return binding;
  const fieldId = p === 'valueMs' ? e.properties.valueField : p === 'running' ? e.properties.runningField : undefined;
  return fieldId ? { fieldId } : undefined;
}
export function bindProperty(d: Document, id: string, p: Property, binding?: Binding): Document {
  const next = structuredClone(d), e = writable(next, id);
  if (binding) {
    const f = d.fields.find(f => f.id === binding.fieldId);
    if (!f || !compatible(e, p, f) || (f.kind === 'list' ? !Number.isSafeInteger(binding.index) || binding.index! < 0 || binding.index! >= f.default.length : binding.index !== undefined)) throw new Error('Incompatible binding');
    if (e.kind === 'clock' && p === 'valueMs' && f.kind === 'number') {
      validateValue(e,p,f.default);
      delete e.bindings.valueMs; e.properties.valueField = f.id;
      return next;
    }
    // Clock's legacy dedicated references may not duplicate the ordinary binding.
    if (e.kind === 'clock' && p === 'valueMs') { delete e.properties.valueField; delete e.properties.valueUnit; }
    if (e.kind === 'clock' && p === 'running') delete e.properties.runningField;
    (e.bindings as Partial<Record<Property, Binding>>)[p] = binding;
  } else {
    delete (e.bindings as Partial<Record<Property, Binding>>)[p];
    if (e.kind === 'clock' && p === 'valueMs') { delete e.properties.valueField; delete e.properties.valueUnit; e.properties.source = 'internal'; }
    if (e.kind === 'clock' && p === 'running') delete e.properties.runningField;
  }
  return next;
}
/** D1 unit applies only to the dedicated Number Value field, never initialMs. */
export function changeClockValueUnit(d: Document, id: string, value: string): Document {
  const next = structuredClone(d), e = writable(next,id);
  if (e.kind !== 'clock' || !e.properties.valueField || (value !== 'ms' && value !== 's')) throw new Error('Clock Value field and supported unit required');
  const field = next.fields.find(f => f.id === e.properties.valueField);
  if (field?.kind !== 'number') throw new Error('Clock Number field required');
  e.properties.valueUnit = value;
  return next;
}
export function setEditorFlag(d: Document, id: string, flag: 'hidden' | 'locked', value: boolean): Document {
  if (!d.elements.some(e => e.id === id)) throw new Error('Unknown element');
  const next = structuredClone(d); next.editor ??= { elements: {} };
  const flags = next.editor.elements[id] ??= { hidden: false, locked: false }; flags[flag] = value; return next;
}
export function addElement(d: Document, kind: Element['kind'], id: string): Document {
  if (d.elements.length >= 1024 || d.elements.some(e => e.id === id)) throw new Error('Element limit or duplicate id');
  const next = structuredClone(d);
  const base = { id, name: ({ rectangle: 'Rectangle', text: 'Text', image: 'Image', clock: 'Clock', group: 'Group' })[kind],
    transform: { x: 100, y: 100, width: 400, height: 100, opacity: 1, rotation: 0, anchorX: 0.5, anchorY: 0.5, blend: 'normal' as const }, bindings: {} };
  const style = (): TextStyle => {
    const font = d.fonts.find(f => f.embedding.verdict === 'allowed'); if (!font) throw new Error('No project font');
    return { font: { hash: font.hash, family: font.family }, fontSize: 48, fontWeight: font.weight, tracking: 0, align: 'left', shrinkToFit: true, overflow: 'clip', colour: '#ffffff' };
  };
  let e: Element;
  switch (kind) {
    case 'rectangle': e = { ...base, kind, properties: { fill: { kind: 'solid', colour: '#ffffff' }, border: { colour: '#000000', width: 0 }, radius: 0 } }; break;
    case 'text': e = { ...base, kind, properties: { text: 'Player Name', style: style() } }; break;
    case 'image': { const hash = Object.keys(d.assets).find(h => d.assets[h].mediaType.startsWith('image/')); if (!hash) throw new Error('No project image'); e = { ...base, kind, properties: { assetHash: hash, fit: 'contain' } }; break; }
    case 'clock': e = { ...base, kind, properties: { style: style(), direction: 'down', display: 'm:ss', source: 'internal', initialMs: 60000, running: false } }; break;
    case 'group': e = { ...base, kind, properties: { mask: 'none' } }; break;
  }
  next.elements.push(e); return next;
}
export function reparent(d: Document, id: string, parentId?: string, beforeId?: string): Document {
  const next = structuredClone(d), e = writable(next, id), parent = parentId ? writable(next, parentId) : undefined;
  if (parentId && parent?.kind !== 'group') throw new Error('Parent must be a group');
  let p = parent; while (p) { if (p.id === id) throw new Error('Parent cycle'); p = next.elements.find(n => n.id === p!.parentId); }
  const m = multiply(inverse(worldMatrix(d, parentId)), worldMatrix(d, id));
  e.transform.rotation = Math.atan2(m[1], m[0])*180/Math.PI;
  const t = localMatrix({ ...e.transform, x: 0, y: 0 }); e.transform.x = m[4]-t[4]; e.transform.y = m[5]-t[5];
  if (parentId) e.parentId = parentId; else delete e.parentId;
  next.elements = next.elements.filter(n => n.id !== id);
  const at = beforeId ? next.elements.findIndex(n => n.id === beforeId && n.parentId === parentId) : -1;
  next.elements.splice(at < 0 ? next.elements.length : at, 0, e); return next;
}
/** Drag deltas are transformed through the parent, not the element's rotation. */
export function translate(d: Document, id: string, dx: number, dy: number): Document {
  const e = writable(d, id), m = inverse(worldMatrix(d, e.parentId)), origin = apply(m, { x: 0, y: 0 }), delta = apply(m, { x: dx, y: dy });
  return changeProperty(changeProperty(d, id, 'x', e.transform.x+delta.x-origin.x), id, 'y', e.transform.y+delta.y-origin.y);
}
