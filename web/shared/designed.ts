// A0 interchange contract shared by the editor AND generated-runtime implementation.
// Rust parse_document is the trust-boundary validator. TypeScript does not execute JSON Schema.
export type ContentHash = string; // SHA-256, exactly 64 lower-case hex; schema + Rust enforce.
export type Colour = string; // Exactly ^#[0-9a-f]{6}$ (GDD color-rrggbb).
export type Blend = 'normal' | 'multiply' | 'screen' | 'overlay' | 'darken' | 'lighten';
export type Align = 'left' | 'center' | 'right';
export type Overflow = 'clip' | 'ellipsis' | 'wrap';
export type Fit = 'contain' | 'cover' | 'stretch';
export type Mask = 'none' | 'rectangle' | 'ellipse';
export interface Raster { width: number; height: number; frameRate: { numerator: number; denominator: number } }
export interface Transform {
  x: number; y: number; width: number; height: number; opacity: number; rotation: number;
  /** Normalized anchor in [0,1] relative to local element bounds. */
  anchorX: number; anchorY: number; blend: Blend;
}
export interface FontRef { hash: ContentHash; family: string }
export interface TextStyle {
  font: FontRef; fontSize: number; fontWeight: number; tracking: number;
  align: Align; shrinkToFit: boolean; overflow: Overflow; colour: Colour;
}
export type Fill = { kind: 'solid'; colour: Colour }
  | { kind: 'linear'; angle: number; stops: { offset: number; colour: Colour }[] };
export interface RectangleProperties { fill: Fill; border: { colour: Colour; width: number }; radius: number }
export interface TextProperties { text: string; style: TextStyle }
export interface ImageProperties { assetHash: ContentHash; fit: Fit }
export interface ClockProperties {
  style: TextStyle; direction: 'up' | 'down'; display: 'm:ss' | 'ss.t'; source: 'internal' | 'data';
  initialMs: number; running: boolean;
  /** Number field (in `valueUnit`, default milliseconds) / Boolean field. No duplicate binding for the same property. */
  valueField?: string; runningField?: string;
  /**
   * Unit of the bound `valueField` (D1, 2026-12-13): `"ms"` when absent. `"s"` means the Number
   * field holds whole seconds (a linked Show clock variable formatted clock → number); the runtime
   * multiplies by 1000 before the ADR 0144 §8 arithmetic. Only valid with `valueField`.
   */
  valueUnit?: ClockValueUnit;
}
export type ClockValueUnit = 'ms' | 's';
export interface GroupProperties { /** Clipped in the group's local bounds. */ mask: Mask }
export interface Binding {
  fieldId: string;
  /** Required only for a scalar list; index must exist in its default. Missing live item
   * uses that same validated default-index value. No itemProperty: v1 has scalar lists only.
   * No implicit JSON/string conversion. */
  index?: number;
}
export type NumericProperty = 'x' | 'y' | 'width' | 'height' | 'opacity' | 'rotation' | 'anchorX' | 'anchorY'
  | 'borderWidth' | 'radius' | 'fontSize' | 'fontWeight' | 'tracking' | 'valueMs';
export interface PropertyValues extends Record<NumericProperty, number> {
  blend: Blend; fillColour: Colour; borderColour: Colour; text: string; colour: Colour;
  align: Align; shrinkToFit: boolean; overflow: Overflow; assetHash: ContentHash; fit: Fit;
  mask: Mask; running: boolean; direction: 'up' | 'down'; display: 'm:ss' | 'ss.t';
}
export type Property = keyof PropertyValues;
export type CommonProperty = 'x' | 'y' | 'width' | 'height' | 'opacity' | 'rotation' | 'anchorX' | 'anchorY' | 'blend';
export type StyleProperty = 'colour' | 'fontSize' | 'fontWeight' | 'tracking' | 'align' | 'shrinkToFit' | 'overflow';
interface ElementBase<P extends Property, T> {
  id: string; name: string; parentId?: string; transform: Transform;
  bindings: Partial<Record<CommonProperty | P, Binding>>; properties: T;
}
export type Element =
  | ({ kind: 'rectangle' } & ElementBase<'fillColour' | 'borderColour' | 'borderWidth' | 'radius', RectangleProperties>)
  | ({ kind: 'text' } & ElementBase<StyleProperty | 'text', TextProperties>)
  | ({ kind: 'image' } & ElementBase<'assetHash' | 'fit', ImageProperties>)
  | ({ kind: 'clock' } & ElementBase<StyleProperty | 'valueMs' | 'running' | 'direction' | 'display', ClockProperties>)
  | ({ kind: 'group' } & ElementBase<'mask', GroupProperties>);
export interface Choice { value: string; label: string }
export type ScalarSpec = { kind: 'text'; multiline: boolean } | { kind: 'number'; min?: number; max?: number }
  | { kind: 'boolean' } | { kind: 'colour' } | { kind: 'image' } | { kind: 'choice'; choices: Choice[] };
interface FieldBase { id: string; label: string; required: boolean }
type ScalarValueFor<S extends ScalarSpec> = S extends { kind: 'number' } ? number : S extends { kind: 'boolean' } ? boolean : string;
type ScalarField<S extends ScalarSpec = ScalarSpec> = S extends ScalarSpec ? FieldBase & S & { default: ScalarValueFor<S> } : never;
type ListField<S extends ScalarSpec = ScalarSpec> = S extends ScalarSpec ? FieldBase & { kind: 'list'; items: S; default: ScalarValueFor<S>[] } : never;
export type Field = ScalarField | ListField;
export type ScalarValue = string | number | boolean;
export type DataValue = ScalarValue | ScalarValue[];
export type Data = Record<string, DataValue>;
export type Easing = { kind: 'linear' | 'ease-out' | 'ease-in-out' | 'snap' }
  | { kind: 'cubic-bezier'; controlPoints: [number, number, number, number] };
export interface Keyframe<V extends ScalarValue = ScalarValue> { timeMs: number; value: V; easing: Easing }
/** Numbers and colours interpolate; other properties are discrete and require snap.
 * Easing on a key applies FROM it TO the next key; the final key's easing is ignored.
 * Snap holds the previous value until the next key's time. */
export type Track = { [P in Property]: { elementId: string; property: P; keyframes: Keyframe<PropertyValues[P]>[] } }[Property];
export interface Segment { kind: 'in' | 'step' | 'out'; id: string; durationMs: number; tracks: Track[] }
/** Field changes in this segment trigger these tracks; not a playAction step. */
export interface UpdateTransition { /** Applicability filter: trigger only when field changes while this segment is current. */ fieldId: string; segmentId: string; durationMs: number; tracks: Track[] }
export type CustomAction = { kind: 'jumpToSegment'; id: string; name: string; segmentId: string }
  | { kind: 'setField'; id: string; name: string; fieldId: string; value: DataValue };
export interface Asset { mediaType: string; extension: string }
export type FontEmbedding =
  | { verdict: 'allowed'; fsType: number; source: 'sfnt' | 'reviewed'; licence: 'verified' | 'attested'; reason: string }
  | { verdict: 'forbidden' | 'unknown'; fsType?: number; source: 'sfnt' | 'reviewed' | 'unknown'; licence: 'verified' | 'attested' | 'unknown'; reason: string };
/** Authoring metadata only: E recomputes/overwrites claims from bytes and reviewed hash records. */
export interface FontRecord {
  hash: ContentHash; family: string; style: 'normal' | 'italic' | 'oblique'; weight: number;
  mediaType: 'font/ttf' | 'font/otf' | 'font/woff2'; extension: 'ttf' | 'otf' | 'woff2';
  licenceHash?: ContentHash; embedding: FontEmbedding;
}
export interface EditorState {
  elements: Record<string, { hidden: boolean; locked: boolean }>;
  /** Separate editor resource, intentionally NOT in runtime assets. Never exported. */
  referenceImage?: Asset & { hash: ContentHash; opacity: 0.5 };
}
export interface Document {
  formatVersion: 1; id: string; name: string; raster: Raster;
  /** Flat, back-to-front amongst siblings; parentId must name a Group. */
  elements: Element[]; fields: Field[]; segments: Segment[]; updateTransitions: UpdateTransition[];
  actions: CustomAction[]; assets: Record<ContentHash, Asset>; fonts: FontRecord[]; editor?: EditorState;
}
export function stepCount(document: Document): number { return 1 + document.segments.filter(s => s.kind === 'step').length; }
/** Pure projection only, not an exporter. Eye/lock never alter runtime elements. */
export function forRuntime(document: Document): Document {
  const result = structuredClone(document); delete result.editor; return result;
}
export type PropertyKind = 'number' | 'boolean' | 'text' | 'colour' | 'image' | 'blend' | 'align' | 'overflow' | 'fit' | 'mask' | 'direction' | 'display';
const commonKinds = { x: 'number', y: 'number', width: 'number', height: 'number', opacity: 'number', rotation: 'number', anchorX: 'number', anchorY: 'number', blend: 'blend' } as const;
const styleKinds = { colour: 'colour', fontSize: 'number', fontWeight: 'number', tracking: 'number', align: 'align', shrinkToFit: 'boolean', overflow: 'overflow' } as const;
/** Compatibility table. Enum properties require a Choice whose EVERY option is in the domain;
 * text accepts Text/Choice, colour accepts Colour, image accepts Image, never arbitrary strings.
 * A list uses the same rule on its selected scalar item. Rust validates the complete document. */
export function propertyKinds(element: Element): Partial<Record<Property, PropertyKind>> {
  switch (element.kind) {
    case 'rectangle': return { ...commonKinds, ...(element.properties.fill.kind === 'solid' ? { fillColour: 'colour' as const } : {}), borderColour: 'colour', borderWidth: 'number', radius: 'number' };
    case 'text': return { ...commonKinds, ...styleKinds, text: 'text' };
    case 'image': return { ...commonKinds, assetHash: 'image', fit: 'fit' };
    case 'clock': return { ...commonKinds, ...styleKinds, valueMs: 'number', running: 'boolean', direction: 'direction', display: 'display' };
    case 'group': return { ...commonKinds, mask: 'mask' };
  }
}
/** Pure GDD contract mapping, not package generation. Input must first pass Rust validation.
 * Image values are content hashes in Designed JSON, portable package paths in OGraf data. */
export interface GddNode {
  type: 'string' | 'number' | 'boolean' | 'array' | 'object'; title?: string; default?: DataValue;
  gddType?: 'single-line' | 'multi-line' | 'color-rrggbb' | 'file-path/image-path' | 'select';
  pattern?: string; minimum?: number; maximum?: number; enum?: string[];
  gddOptions?: { labels: Record<string, string> }; items?: GddNode;
}
function scalarGdd(spec: ScalarSpec): GddNode {
  switch (spec.kind) {
    case 'text': return { type: 'string', gddType: spec.multiline ? 'multi-line' : 'single-line' };
    case 'number': return { type: 'number', ...(spec.min !== undefined ? { minimum: spec.min } : {}), ...(spec.max !== undefined ? { maximum: spec.max } : {}) };
    case 'boolean': return { type: 'boolean' };
    case 'colour': return { type: 'string', gddType: 'color-rrggbb', pattern: '^#[0-9a-f]{6}$' };
    case 'image': return { type: 'string', gddType: 'file-path/image-path' };
    case 'choice': return { type: 'string', gddType: 'select', enum: spec.choices.map(c => c.value), gddOptions: { labels: Object.fromEntries(spec.choices.map(c => [c.value, c.label])) } };
  }
}
export function gddSchema(document: Document): { type: 'object'; properties: Record<string, GddNode>; required: string[]; additionalProperties: false } {
  const imagePath = (value: ScalarValue): ScalarValue => typeof value === 'string' && document.assets[value] ? `assets/${value}.${document.assets[value].extension}` : value;
  const properties = Object.fromEntries(document.fields.map(field => {
    const node: GddNode = field.kind === 'list'
      ? { type: 'array', items: scalarGdd(field.items), default: field.items.kind === 'image' ? field.default.map(imagePath) : field.default }
      : { ...scalarGdd(field), default: field.kind === 'image' ? imagePath(field.default) : field.default };
    return [field.id, { ...node, title: field.label }];
  }));
  return { type: 'object', properties, required: document.fields.filter(f => f.required).map(f => f.id), additionalProperties: false };
}
