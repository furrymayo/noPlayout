import { propertyKinds, type Binding, type CustomAction, type DataValue, type Document, type Element, type Field, type Property, type PropertyKind, type ScalarSpec, type ScalarValue } from '../../../shared/designed';
import { panels as W } from '../../wording/edit-panels';
import { copyJson as structuredClone } from '../../lib/clone';

export const enumValues = {
  blend: ['normal', 'multiply', 'screen', 'overlay', 'darken', 'lighten'], align: ['left', 'center', 'right'],
  overflow: ['clip', 'ellipsis', 'wrap'], fit: ['contain', 'cover', 'stretch'], mask: ['none', 'rectangle', 'ellipse'],
  direction: ['up', 'down'], display: ['m:ss', 'ss.t'],
} as const;
export function insist(condition: unknown): asserts condition { if (!condition) throw new Error(W.invalid); }
export function finite(raw: string): number { insist(raw.trim() !== '' && Number.isFinite(Number(raw))); return Number(raw); }
export function freshId(prefix: string): string { return `${prefix}-${crypto.randomUUID()}`; }
export function fieldSpec(field: Field): ScalarSpec { return field.kind === 'list' ? field.items : field; }
export function scalarDefault(spec: ScalarSpec, d: Document): ScalarValue {
  switch (spec.kind) {
    case 'number': return spec.min ?? 0;
    case 'boolean': return false;
    case 'colour': return '#ffffff';
    case 'choice': return spec.choices[0]?.value ?? '';
    case 'image': return Object.keys(d.assets).find(h => d.assets[h].mediaType.startsWith('image/')) ?? '';
    case 'text': return '';
  }
}
export function makeSpec(kind: ScalarSpec['kind']): ScalarSpec {
  if (kind === 'text') return { kind, multiline: false };
  if (kind === 'choice') return { kind, choices: [{ value: 'option1', label: '1' }] };
  return { kind };
}
function scalarValid(spec: ScalarSpec, value: unknown, d: Document): value is ScalarValue {
  switch (spec.kind) {
    case 'text': return typeof value === 'string' && value.length <= 65536;
    case 'number': return typeof value === 'number' && Number.isFinite(value) && (spec.min === undefined || value >= spec.min) && (spec.max === undefined || value <= spec.max);
    case 'boolean': return typeof value === 'boolean';
    case 'colour': return typeof value === 'string' && /^#[0-9a-f]{6}$/.test(value);
    case 'image': return typeof value === 'string' && /^[0-9a-f]{64}$/.test(value) && !!d.assets[value]?.mediaType.startsWith('image/');
    case 'choice': return typeof value === 'string' && spec.choices.some(c => c.value === value);
  }
}
export function validateValue(field: Field, value: unknown, d: Document): value is DataValue {
  return field.kind === 'list' ? Array.isArray(value) && value.length <= 4096 && value.every(v => scalarValid(field.items, v, d)) : scalarValid(field, value, d);
}
export function fieldValid(field: Field, d: Document): boolean {
  const s = fieldSpec(field);
  return field.id.length > 0 && field.id.length <= 128 && field.label.trim().length > 0 && field.label.length <= 256
    && (s.kind !== 'number' || ((s.min === undefined || Number.isFinite(s.min)) && (s.max === undefined || Number.isFinite(s.max)) && (s.min === undefined || s.max === undefined || s.min <= s.max)))
    && (s.kind !== 'choice' || (s.choices.length > 0 && s.choices.every(c => c.value.length > 0 && c.label.length > 0) && new Set(s.choices.map(c => c.value)).size === s.choices.length))
    && validateValue(field, field.default, d);
}
export function propertyValid(element: Element, property: Property, value: unknown, d: Document): boolean {
  const kind = propertyKinds(element)[property];
  if (!kind) return false;
  if (kind in enumValues) return typeof value === 'string' && (enumValues[kind as keyof typeof enumValues] as readonly string[]).includes(value);
  const spec: ScalarSpec = kind === 'text' ? { kind: 'text', multiline: true } : { kind: kind as 'number' | 'boolean' | 'colour' | 'image' };
  if (!scalarValid(spec, value, d)) return false;
  if (typeof value !== 'number') return true;
  if (['width', 'height', 'borderWidth', 'radius', 'valueMs'].includes(property)) return value >= 0;
  if (['opacity', 'anchorX', 'anchorY'].includes(property)) return value >= 0 && value <= 1;
  if (property === 'fontSize') return value > 0;
  if (property === 'fontWeight') return value >= 1 && value <= 1000 && Number.isInteger(value);
  return true;
}
function compatible(spec: ScalarSpec, kind: PropertyKind): boolean {
  if (kind in enumValues) return spec.kind === 'choice' && spec.choices.length > 0 && spec.choices.every(c => (enumValues[kind as keyof typeof enumValues] as readonly string[]).includes(c.value));
  return kind === 'text' ? spec.kind === 'text' || spec.kind === 'choice' : kind === spec.kind;
}
export function compatibleFields(d: Document, elementId: string, property: Property): string[] {
  const e = d.elements.find(e => e.id === elementId), kind = e && propertyKinds(e)[property];
  return !kind ? [] : d.fields.filter(f => compatible(fieldSpec(f), kind)).map(f => f.id);
}
function bindingValid(d: Document, e: Element, p: Property, b: Binding): boolean {
  const f = d.fields.find(f => f.id === b.fieldId);
  if (!f || !compatibleFields(d, e.id, p).includes(f.id)) return false;
  if (f.kind === 'list') return b.index !== undefined && Number.isInteger(b.index) && b.index >= 0 && b.index < f.default.length && propertyValid(e, p, f.default[b.index], d);
  return b.index === undefined && propertyValid(e, p, f.default, d);
}
export function bindField(d: Document, elementId: string, property: Property, fieldId?: string, index?: number): Document {
  const next = structuredClone(d), e = next.elements.find(e => e.id === elementId);
  insist(e && propertyKinds(e)[property]);
  const bindings = e.bindings as Partial<Record<Property, Binding>>;
  const field = fieldId ? next.fields.find(f => f.id === fieldId) : undefined;
  const binding = fieldId ? { fieldId, ...(index !== undefined ? { index } : {}) } : undefined;
  if (binding) insist(bindingValid(next, e, property, binding));
  if (e.kind === 'clock' && (property === 'valueMs' || property === 'running')) {
    // A scalar clock source has one dedicated reference. Explicit List selectors
    // remain ordinary bindings (in ms); never retain a scalar unit alongside them.
    delete bindings[property];
    if (property === 'valueMs') {
      if (field?.kind === 'number') e.properties.valueField = field.id;
      else { delete e.properties.valueField; delete e.properties.valueUnit; }
    } else {
      if (field?.kind === 'boolean') e.properties.runningField = field.id;
      else delete e.properties.runningField;
    }
    if (field?.kind === 'list' && binding) bindings[property] = binding;
  } else if (binding) bindings[property] = binding;
  else delete bindings[property];
  return next;
}
export function addField(d: Document, label: string, kind: Field['kind']): Document {
  insist(d.fields.length < 256);
  const words = label.replace(/[^\p{L}\p{N} ]/gu, ' ').trim().split(/\s+/);
  const base = (words[0]?.toLowerCase() || 'field') + words.slice(1).map(w => w[0].toUpperCase() + w.slice(1).toLowerCase()).join('');
  let id = base.slice(0, 120), i = 2;
  while (d.fields.some(f => f.id === id)) id = `${base.slice(0, 120)}${i++}`;
  const spec = makeSpec(kind === 'list' ? 'text' : kind);
  const f = { id, label, required: false, ...(kind === 'list' ? { kind, items: spec, default: [scalarDefault(spec, d)] } : { ...spec, default: scalarDefault(spec, d) }) } as Field;
  insist(fieldValid(f, d));
  return { ...structuredClone(d), fields: [...structuredClone(d.fields), f] };
}
export function changeField(d: Document, id: string, field: Field): Document {
  insist(d.fields.some(f => f.id === id) && !d.fields.some(f => f.id === field.id && f.id !== id) && fieldValid(field, d));
  const next = structuredClone(d);
  next.fields = next.fields.map(f => f.id === id ? structuredClone(field) : f);
  for (const e of next.elements) {
    for (const [p, b] of Object.entries(e.bindings) as [Property, Binding][]) {
      if (b.fieldId === id) b.fieldId = field.id;
      insist(bindingValid(next, e, p, b));
    }
    if (e.kind === 'clock') {
      if (e.properties.valueField === id) { insist(field.kind === 'number' && field.default >= 0); e.properties.valueField = field.id; }
      if (e.properties.runningField === id) { insist(field.kind === 'boolean'); e.properties.runningField = field.id; }
    }
  }
  for (const u of next.updateTransitions) if (u.fieldId === id) u.fieldId = field.id;
  for (const a of next.actions) if (a.kind === 'setField' && a.fieldId === id) { insist(validateValue(field, a.value, next)); a.fieldId = field.id; }
  return next;
}
export function removeField(d: Document, id: string): Document {
  insist(!d.elements.some(e => Object.values(e.bindings).some(b => b?.fieldId === id) || (e.kind === 'clock' && [e.properties.valueField, e.properties.runningField].includes(id))) && !d.actions.some(a => a.kind === 'setField' && a.fieldId === id) && !d.updateTransitions.some(u => u.fieldId === id));
  return { ...structuredClone(d), fields: d.fields.filter(f => f.id !== id) };
}
export function setAction(d: Document, action: CustomAction, oldId?: string): Document {
  insist(action.id.length > 0 && action.id.length <= 128 && !action.id.startsWith('v_noplayout_') && action.name.trim().length > 0 && action.name.length <= 256);
  insist(!d.actions.some(a => a.id === action.id && a.id !== oldId));
  if (action.kind === 'jumpToSegment') insist(d.segments.some(s => s.id === action.segmentId));
  else { const f = d.fields.find(f => f.id === action.fieldId); insist(f && validateValue(f, action.value, d)); }
  const next = structuredClone(d);
  if (oldId) next.actions = next.actions.filter(a => a.id !== oldId);
  insist(next.actions.length < 256); next.actions.push(structuredClone(action)); return next;
}
