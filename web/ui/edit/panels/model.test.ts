import { describe, expect, it } from 'vitest';
import example from '../../../../fixtures/designed/contract-example/document.json';
import { gddSchema, stepCount, type Document, type Field, type Property, type Track } from '../../../shared/designed';
import { addField, bindField, changeField, compatibleFields, removeField, setAction, validateValue } from '../fields/model';
import { addStep, putKeyframe, removeSegment, setDuration, setUpdate, trackValue } from '../timeline/model';
import { exportAllowed, fontFallbackAllowed, importReport, portableFiles } from '../transfer/model';
import { Operation } from '../library/operation';
const doc = () => structuredClone(example) as Document;

describe('U2 typed fields and actions', () => {
  it.each(['text', 'number', 'boolean', 'colour', 'image', 'choice', 'list'] as const)('authors a %s with a real GDD default', kind => {
    const next = addField(doc(), 'Player name', kind);
    const field = next.fields.at(-1)!;
    expect(field.id).toBe('playerName');
    expect(validateValue(field, field.default, next)).toBe(true);
    expect(gddSchema(next).properties.playerName.default).toBeDefined();
    expect(doc().fields.some(f => f.id === field.id)).toBe(false);
  });
  it('derives unique stable ids, then atomically rewrites every reference on id change', () => {
    let d = addField(doc(), 'Player name', 'number');
    d = addField(d, 'Player name', 'text');
    expect(d.fields.at(-1)!.id).toBe('playerName2');
    d = bindField(d, d.elements[0].id, 'x', 'playerName');
    d = setAction(d, { kind: 'setField', id: 'setScore', name: 'Set score', fieldId: 'playerName', value: 4 });
    d.updateTransitions.push({ fieldId: 'playerName', segmentId: d.segments[0].id, durationMs: 100, tracks: [] });
    const field = { ...d.fields.find(f => f.id === 'playerName')!, id: 'score' } as Field;
    const next = changeField(d, 'playerName', field);
    expect(next.elements[0].bindings.x?.fieldId).toBe('score');
    expect(next.actions.at(-1)).toMatchObject({ fieldId: 'score' });
    expect(next.updateTransitions.at(-1)!.fieldId).toBe('score');
    expect(() => removeField(next, 'score')).toThrow();
    expect(() => changeField(next, 'score', { ...field, id: 'playerName2' })).toThrow();
  });
  it('rejects bad bounds, duplicate choices, missing image assets and invalid action values', () => {
    const d = doc();
    expect(() => changeField(d, d.fields[0].id, { id: d.fields[0].id, label: 'Score', required: true, kind: 'number', min: 10, max: 2, default: 3 })).toThrow();
    expect(validateValue({ id: 'c', label: 'C', required: false, kind: 'choice', choices: [{ value: 'x', label: 'X' }], default: 'x' }, 'no', d)).toBe(false);
    expect(validateValue({ id: 'i', label: 'I', required: false, kind: 'image', default: 'a'.repeat(64) }, 'a'.repeat(64), d)).toBe(false);
    expect(() => setAction(d, { kind: 'jumpToSegment', id: 'jump', name: 'Jump', segmentId: 'missing' })).toThrow();
    expect(() => setAction(d, { kind: 'setField', id: 'set', name: 'Set', fieldId: d.fields[0].id, value: {} as never })).toThrow();
  });
  it('uses compatible scalar/list selectors without stringifying data; enum choices must all fit', () => {
    let d = addField(doc(), 'Names', 'list');
    const f = d.fields.at(-1)!;
    const text = d.elements.find(e => e.kind === 'text')!;
    expect(compatibleFields(d, text.id, 'text')).toContain(f.id);
    expect(() => bindField(d, text.id, 'text', f.id, 10)).toThrow();
    d = bindField(d, text.id, 'text', f.id, 0);
    expect(text.bindings.text).not.toEqual({ fieldId: f.id, index: 0 });
    expect(d.elements.find(e => e.kind === 'text' && e.id === text.id)).toMatchObject({ bindings: { text: { fieldId: f.id, index: 0 } } });
    expect(() => bindField(d, text.id, 'text', d.fields.find(f => f.kind === 'number')!.id)).toThrow();
    const e = { ...d.fields.find(f => f.kind === 'choice')!, choices: [{ value: 'left', label: 'Left' }, { value: 'wrong', label: 'Wrong' }], default: 'left' } as Field;
    d.fields = d.fields.filter(f => f.id !== e.id).concat(e);
    expect(compatibleFields(d, text.id, 'align')).not.toContain(e.id);
  });
});

describe('U2 timeline commands', () => {
  it('inserts Steps before Out, derives stepCount, and refuses deletion of referenced segments', () => {
    const before = doc();
    const next = addStep(before);
    expect(next.segments.at(-2)!.kind).toBe('step');
    expect(next.segments.at(-1)!.kind).toBe('out');
    expect(stepCount(next)).toBe(stepCount(before) + 1);
    expect(() => removeSegment(next, next.segments[0].id)).toThrow();
    expect(() => removeSegment(next, next.segments.at(-1)!.id)).toThrow();
    expect(removeSegment(next, next.segments.at(-2)!.id).segments).toEqual(before.segments);
  });
  it('adds, sorts and replaces exact keys without mutating prior data; refuses invalid times and curves', () => {
    const d = doc(), e = d.elements[0];
    const track: Track = { elementId: e.id, property: 'x', keyframes: [] };
    let t = putKeyframe(d, track, 1000, { timeMs: 500, value: 12, easing: { kind: 'ease-out' } });
    t = putKeyframe(d, t, 1000, { timeMs: 0, value: 0, easing: { kind: 'linear' } });
    t = putKeyframe(d, t, 1000, { timeMs: 500, value: 24, easing: { kind: 'ease-in-out' } });
    expect(t.keyframes.map(k => k.timeMs)).toEqual([0, 500]);
    expect(t.keyframes[1].value).toBe(24);
    expect(track.keyframes).toEqual([]);
    for (const timeMs of [-1, NaN, Infinity, 1001]) expect(() => putKeyframe(d, t, 1000, { timeMs, value: 1, easing: { kind: 'linear' } })).toThrow();
    expect(() => putKeyframe(d, t, 1000, { timeMs: 10, value: 1, easing: { kind: 'cubic-bezier', controlPoints: [2, 0, 1, 1] } })).toThrow();
  });
  it('reads typed base properties and enforces snap for discrete properties and property ranges', () => {
    const d = doc();
    for (const e of d.elements) for (const p of Object.keys(e.bindings) as Property[]) expect(trackValue(e, p)).not.toBeUndefined();
    const text = d.elements.find(e => e.kind === 'text')!;
    expect(() => putKeyframe(d, { elementId: text.id, property: 'text', keyframes: [] }, 100, { timeMs: 0, value: 'hello', easing: { kind: 'linear' } })).toThrow();
    expect(() => putKeyframe(d, { elementId: text.id, property: 'opacity', keyframes: [] }, 100, { timeMs: 0, value: 2, easing: { kind: 'linear' } })).toThrow();
    expect(() => setDuration(d, d.segments[0].id, -1)).toThrow();
    expect(() => setDuration(d, d.segments[0].id, 0)).toThrow();
  });
  it('updates are filtered by field and segment, independently timed, and do not add steps', () => {
    const d = doc();
    const transition = { fieldId: d.fields[0].id, segmentId: d.segments[0].id, durationMs: 100, tracks: [] };
    const next = setUpdate(d, transition);
    expect(stepCount(next)).toBe(stepCount(d));
    expect(next.updateTransitions).toContainEqual(transition);
    expect(() => setUpdate(d, { ...transition, fieldId: 'missing' })).toThrow();
  });
});

describe('U2 transfer and request boundaries', () => {
  const pass = { manifestValid: 'pass', noExternalDependencies: 'pass', thumbnailRendered: 'pass', fontEmbedding: 'pass' } as const;
  it('rejects missing checklist rows, not just explicit failures', () => { expect(exportAllowed({} as never)).toBe(false); });
  it('font fallback never bypasses any failed or pending blocking check', () => {
    expect(exportAllowed(pass)).toBe(true);
    expect(exportAllowed({ ...pass, fontEmbedding: 'warning' })).toBe(false);
    expect(fontFallbackAllowed({ ...pass, fontEmbedding: 'warning' })).toBe(true);
    for (const key of ['manifestValid', 'noExternalDependencies', 'thumbnailRendered'] as const) for (const state of ['pending', 'warning', 'fail'] as const) {
      expect(exportAllowed({ ...pass, [key]: state })).toBe(false);
      expect(fontFallbackAllowed({ ...pass, [key]: state, fontEmbedding: 'warning' })).toBe(false);
    }
  });
  it('import reports keep every structured issue including Details without rendering raw JSON', () => {
    const report = importReport([{ reasonCode: 'schema', reason: 'Must be a number', where: 'Manifest', technical: 'Found text', schemaPath: '/stepCount' }]);
    expect(report).toContain('Manifest: Must be a number');
    expect(report).toContain('/stepCount');
    expect(report).not.toContain('reasonCode');
  });
  it('portable folders strip only their common picker root and reject traversal/collisions before reading', async () => {
    const file = (path: string) => ({ name: path.split('/').at(-1)!, webkitRelativePath: path, size: 1, arrayBuffer: async () => new Uint8Array([65]).buffer });
    expect(await portableFiles([file('pkg/a.txt'), file('pkg/sub/b.txt')] as File[])).toEqual([{ path: 'a.txt', bytesBase64: 'QQ==' }, { path: 'sub/b.txt', bytesBase64: 'QQ==' }]);
    for (const paths of [['pkg/../a'], ['pkg/A', 'pkg/a'], ['pkg/a', 'other/b']]) await expect(portableFiles(paths.map(file) as File[])).rejects.toThrow();
  });
  it('requests expire, cancel on teardown and never let obsolete completions apply', async () => {
    const op = new Operation();
    let resolve!: (v: number) => void;
    const pending = op.run(() => new Promise<number>(r => { resolve = r; }), 100);
    op.cancel(); resolve(1);
    await expect(pending).rejects.toThrow();
    await expect(op.run(() => new Promise(() => {}), 1)).rejects.toThrow();
    expect(await op.run(async () => 2)).toBe(2);
  });
});
