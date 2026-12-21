// The schema-generated data form's model (ADR 0140 / ADR-F): the OGraf GDD subset the
// Basketball package and the EBU examples use, turned into field models the form renders;
// validation of type, required, min/max, length, pattern and enum on every change (the UI is
// the only guard for item data: the engine writes what it gets); the manifest defaults for
// "Reset to the graphic's defaults"; and the filled-keys-only payload of a custom action
// ("Empty fields are left unchanged"). Pure, so every GDD type is table-tested without a DOM.

import { copyJson } from '../../../lib/clone.ts';
import { data as W } from '../../../wording/data.ts';

/** A GDD property (JSON-schema subset, `third_party/ograf/v1/specification/json-schemas/gdd`). */
export interface GddProperty {
  type?: string | string[];
  gddType?: string;
  gddOptions?: { labels?: Record<string, string>; [k: string]: unknown };
  label?: string;
  title?: string;
  description?: string;
  default?: unknown;
  enum?: unknown[];
  minimum?: number;
  maximum?: number;
  exclusiveMinimum?: number;
  exclusiveMaximum?: number;
  multipleOf?: number;
  minLength?: number;
  maxLength?: number;
  pattern?: string;
  items?: GddProperty;
  properties?: Record<string, GddProperty>;
  required?: string[];
  order?: number;
  hidden?: boolean;
  [k: string]: unknown;
}

export type FieldKind =
  | 'text'
  | 'multiline'
  | 'color'
  | 'path'
  | 'select'
  | 'integer'
  | 'number'
  | 'boolean'
  | 'array'
  | 'object'
  | 'unsupported';

export interface SelectOption {
  value: unknown;
  label: string;
}

export interface FieldModel {
  key: string;
  label: string;
  description?: string;
  kind: FieldKind;
  /** ADR 0177 §1.1; only a top-level panel field is given an itemId by its caller. */
  image?: boolean;
  required: boolean;
  default?: unknown;
  options?: SelectOption[];
  min?: number;
  max?: number;
  exclusiveMin?: boolean;
  exclusiveMax?: boolean;
  step?: number;
  minLength?: number;
  maxLength?: number;
  pattern?: string;
  /** `array`: the model of one row (a `text`/`number`/… field, or an `object` with `fields`). */
  item?: FieldModel;
  /** `object` (and an array's object row): its fields, one level deep. */
  fields?: FieldModel[];
}

/** "homeScore" → "Home score"; "_Value 1" → "Value 1"; "away_logo" → "Away logo". */
export function humanize(key: string): string {
  const spaced = key
    .replace(/^_+/, '')
    .replace(/[_-]+/g, ' ')
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .replace(/\s+/g, ' ')
    .trim();
  if (!spaced) return key;
  return spaced.charAt(0).toUpperCase() + spaced.slice(1).toLowerCase().replace(/\b(\d+)\b/g, '$1');
}

/** GDD `label`, then JSON-schema `title`, then the key split on camelCase (ADR 0140). */
export function labelOf(key: string, p: GddProperty): string {
  if (typeof p.label === 'string' && p.label.trim()) return p.label.trim();
  if (typeof p.title === 'string' && p.title.trim()) return p.title.trim();
  return humanize(key);
}

/** The basic type, ignoring a `"null"` alternative (`["string","null"]` is an optional string). */
export function baseType(p: GddProperty): string | null {
  const t = p.type;
  if (typeof t === 'string') return t;
  if (Array.isArray(t)) return (t.find((x) => x !== 'null') as string | undefined) ?? null;
  return null;
}

function gddHead(p: GddProperty): string {
  return (p.gddType ?? '').split('/')[0] ?? '';
}

/**
 * The kind the form renders for a property; `depth` = nesting level (0 = top). An object is
 * rendered at the top level and as an array's row (`row`), never deeper (ADR 0140: one level).
 */
export function kindOf(p: GddProperty, depth = 0, row = false): FieldKind {
  const t = baseType(p);
  if (Array.isArray(p.enum) && (t === 'string' || t === 'integer' || t === 'number' || t === null)) return 'select';
  switch (t) {
    case 'string': {
      const head = gddHead(p);
      if (head === 'multi-line') return 'multiline';
      if (head === 'color-rrggbb') return 'color';
      if (head === 'file-path') return 'path';
      if (head === 'select') return Array.isArray(p.enum) ? 'select' : 'text';
      return 'text';
    }
    case 'integer':
      return 'integer';
    case 'number':
      return 'number';
    case 'boolean':
      return 'boolean';
    case 'array': {
      if (depth > 0 || !p.items) return 'unsupported';
      const items = kindOf(p.items, depth + 1, true);
      return items === 'unsupported' || items === 'array' ? 'unsupported' : 'array';
    }
    case 'object':
      return (depth > 0 && !row) || !p.properties ? 'unsupported' : 'object';
    default:
      return 'unsupported';
  }
}

function optionsOf(p: GddProperty): SelectOption[] {
  const labels = p.gddOptions?.labels ?? {};
  return (p.enum ?? []).map((value) => ({ value, label: labels[String(value)] ?? String(value) }));
}

function fieldOf(key: string, p: GddProperty, required: boolean, depth: number, row = false): FieldModel {
  const kind = kindOf(p, depth, row);
  const f: FieldModel = { key, label: labelOf(key, p), kind, required };
  if (baseType(p) === 'string' && gddHead(p) === 'file-path' && p.gddType?.endsWith('image-path')) f.image = true;
  if (typeof p.description === 'string' && p.description) f.description = p.description;
  if (p.default !== undefined) f.default = p.default;
  if (kind === 'select') f.options = optionsOf(p);
  if (kind === 'integer' || kind === 'number') {
    if (typeof p.minimum === 'number') f.min = p.minimum;
    if (typeof p.exclusiveMinimum === 'number') {
      f.min = p.exclusiveMinimum;
      f.exclusiveMin = true;
    }
    if (typeof p.maximum === 'number') f.max = p.maximum;
    if (typeof p.exclusiveMaximum === 'number') {
      f.max = p.exclusiveMaximum;
      f.exclusiveMax = true;
    }
    if (typeof p.multipleOf === 'number') f.step = p.multipleOf;
  }
  if (kind === 'text' || kind === 'multiline' || kind === 'path' || kind === 'color') {
    if (typeof p.minLength === 'number') f.minLength = p.minLength;
    if (typeof p.maxLength === 'number') f.maxLength = p.maxLength;
    if (typeof p.pattern === 'string') f.pattern = p.pattern;
  }
  if (kind === 'array' && p.items) {
    f.item = fieldOf('', p.items, false, depth + 1, true);
  }
  if (kind === 'object' && p.properties) f.fields = fieldsOf(p, depth + 1);
  return f;
}

/** The fields of a schema (`properties`), ordered by `order` (stable), `hidden` ones left out. */
export function fieldsOf(schema: GddProperty | undefined | null, depth = 0): FieldModel[] {
  const props = schema?.properties;
  if (!props || typeof props !== 'object') return [];
  const required = new Set(Array.isArray(schema.required) ? schema.required : []);
  const entries = Object.entries(props).filter(([, p]) => p && typeof p === 'object' && p.hidden !== true);
  const ordered = entries
    .map(([key, p], i) => ({ key, p, i, order: typeof p.order === 'number' ? p.order : Number.POSITIVE_INFINITY }))
    .sort((a, b) => a.order - b.order || a.i - b.i);
  return ordered.map(({ key, p }) => fieldOf(key, p, required.has(key), depth));
}

/** The manifest's defaults, one level deep (seeds new items; "Reset to the graphic's defaults"). */
export function defaultsOf(schema: GddProperty | undefined | null): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [key, p] of Object.entries(schema?.properties ?? {})) {
    if (p.default !== undefined) out[key] = copyJson(p.default);
    else if (baseType(p) === 'object' && p.properties) {
      const inner = defaultsOf(p);
      if (Object.keys(inner).length) out[key] = inner;
    }
  }
  return out;
}

const HEX = /^#[0-9a-fA-F]{6}$/;

/** The value a text field shows for a raw value (numbers and strings as typed, else empty). */
export function textOf(value: unknown): string {
  if (value === undefined || value === null) return '';
  if (typeof value === 'string') return value;
  if (typeof value === 'number' || typeof value === 'boolean') return String(value);
  return '';
}

/**
 * Parse a number field's raw text: `{ value }` when it parses, `{ empty: true }` for blank,
 * `{ error }` otherwise. The raw string is kept by the field until it parses (ADR 0140).
 */
export function parseNumber(raw: string, kind: 'integer' | 'number'): { value?: number; empty?: boolean; error?: string } {
  const s = raw.trim();
  if (s === '') return { empty: true };
  if (!/^[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?$/.test(s)) return { error: kind === 'integer' ? W.WHOLE_NUMBER : W.NUMBER };
  const n = Number(s);
  if (!Number.isFinite(n)) return { error: W.NUMBER };
  if (kind === 'integer' && !Number.isInteger(n)) return { error: W.WHOLE_NUMBER };
  return { value: n };
}

/** The validation message for a field's value, or `null` when it is acceptable. */
export function validate(f: FieldModel, value: unknown): string | null {
  const empty = value === undefined || value === null || (typeof value === 'string' && value === '');
  if (empty) return f.required ? W.REQUIRED : null;
  switch (f.kind) {
    case 'integer':
    case 'number': {
      if (typeof value !== 'number' || !Number.isFinite(value)) return f.kind === 'integer' ? W.WHOLE_NUMBER : W.NUMBER;
      if (f.kind === 'integer' && !Number.isInteger(value)) return W.WHOLE_NUMBER;
      const below = f.min !== undefined && (f.exclusiveMin ? value <= f.min : value < f.min);
      const above = f.max !== undefined && (f.exclusiveMax ? value >= f.max : value > f.max);
      if (below || above) {
        if (f.min !== undefined && f.max !== undefined) return W.RANGE(f.min, f.max);
        if (f.min !== undefined) return W.MIN(f.min);
        if (f.max !== undefined) return W.MAX(f.max);
      }
      return null;
    }
    case 'select':
      return f.options?.some((o) => o.value === value) ? null : W.ENUM;
    case 'boolean':
      return typeof value === 'boolean' ? null : W.ENUM;
    case 'text':
    case 'multiline':
    case 'path':
    case 'color': {
      if (typeof value !== 'string') return W.PATTERN;
      if (f.maxLength !== undefined && value.length > f.maxLength) return W.MAX_LENGTH(f.maxLength);
      if (f.minLength !== undefined && value.length < f.minLength) return W.REQUIRED;
      if (f.kind === 'color' && !HEX.test(value)) return W.PATTERN;
      if (f.pattern) {
        try {
          if (!new RegExp(f.pattern, 'u').test(value)) return W.PATTERN;
        } catch {
          // A pattern the browser cannot compile is not the operator's problem.
        }
      }
      return null;
    }
    case 'array': {
      if (!Array.isArray(value)) return W.PATTERN;
      for (const row of value) {
        const err = f.item ? validate(f.item, row) : null;
        if (err) return err;
      }
      return null;
    }
    case 'object': {
      if (!value || typeof value !== 'object') return W.PATTERN;
      for (const inner of f.fields ?? []) {
        const err = validate(inner, (value as Record<string, unknown>)[inner.key]);
        if (err) return err;
      }
      return null;
    }
    default:
      return null;
  }
}

/** Every field's error by key (empty when the data is acceptable). */
export function validateAll(fields: FieldModel[], values: Record<string, unknown>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const f of fields) {
    if (f.kind === 'unsupported') continue;
    const err = validate(f, values[f.key]);
    if (err) out[f.key] = err;
  }
  return out;
}

/** A field counts as filled when the operator gave it a value (payload forms, D-032 a). */
export function isFilled(value: unknown): boolean {
  if (value === undefined || value === null) return false;
  if (typeof value === 'string') return value !== '';
  if (Array.isArray(value)) return value.length > 0;
  return true;
}

/** The payload of a custom action: only filled keys ("Empty fields are left unchanged"). */
export function filledPayload(fields: FieldModel[], values: Record<string, unknown>): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const f of fields) {
    if (f.kind === 'unsupported') continue;
    const v = values[f.key];
    if (isFilled(v)) out[f.key] = v;
  }
  return out;
}

/** A new row for an array field, from the item's defaults. */
export function newRow(item: FieldModel | undefined): unknown {
  if (!item) return '';
  if (item.kind === 'object') {
    const row: Record<string, unknown> = {};
    for (const f of item.fields ?? []) row[f.key] = f.default !== undefined ? copyJson(f.default) : emptyOf(f);
    return row;
  }
  return item.default !== undefined ? copyJson(item.default) : emptyOf(item);
}

function emptyOf(f: FieldModel): unknown {
  switch (f.kind) {
    case 'boolean':
      return false;
    case 'integer':
    case 'number':
      return undefined;
    case 'select':
      return f.options?.[0]?.value;
    default:
      return '';
  }
}

/** The field a 422 `errors[].path` JSON pointer names (`/points` → `points`, `/rows/2/name` → `rows`). */
export function fieldForPointer(path: string): string | null {
  const m = path.match(/^\/(?:data\/)?([^/]+)/);
  return m ? m[1]!.replace(/~1/g, '/').replace(/~0/g, '~') : null;
}
