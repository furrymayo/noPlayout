import { describe, expect, it } from 'vitest';
import example from '../../../../fixtures/designed/contract-example/document.json';
import type { Document, Element } from '../../../shared/designed';
import { DraftHistory, addElement, bindProperty, changeProperty, reparent, setEditorFlag } from './draft';
import { apply, inverse, worldMatrix, selectionCorners, hitTest, fitViewport, snapPoint } from '../canvas/geometry';
const doc = () => { const d = structuredClone(example) as Document; d.editor = { elements: {} }; return d; };
const element = (d: Document, kind: Element['kind']) => d.elements.find(e => e.kind === kind)!;

describe('U1 draft transactions', () => {
  it('coalesces a gesture; undo/redo never rewinds editSequence or mutates saved input', () => {
    const d = doc(); const h = new DraftHistory(d, 4);
    const id = d.elements[0].id;
    h.change(changeProperty(h.document, id, 'x', 22), { transactionId: 'drag', coalesce: true });
    h.change(changeProperty(h.document, id, 'x', 33), { transactionId: 'drag', coalesce: true });
    expect(d.elements[0].transform.x).not.toBe(33);
    expect(h.undo()).toBe(true); expect(h.document).toEqual(d); expect(h.editSequence).toBe(3);
    expect(h.redo()).toBe(true); expect(h.document.elements[0].transform.x).toBe(33);
    h.markSaved(h.document, 5); expect(h.dirty).toBe(false);
    h.undo(); expect(h.dirty).toBe(true); expect(h.revision).toBe(5);
  });
  it('keeps edits made during a save, invalidates redo after a new edit and bounds history', () => {
    const h = new DraftHistory(doc(), 1, 2); const id = h.document.elements[0].id;
    const saved = structuredClone(h.document);
    for (let x = 1; x <= 3; x++) h.change(changeProperty(h.document, id, 'x', x), { transactionId: String(x) });
    h.markSaved(saved, 2); expect(h.document.elements[0].transform.x).toBe(3); expect(h.dirty).toBe(true);
    expect(h.undo()).toBe(true); expect(h.undo()).toBe(true); expect(h.undo()).toBe(false);
    h.change(changeProperty(h.document, id, 'x', 99), { transactionId: 'new' }); expect(h.redo()).toBe(false);
  });
  it('adds all five kinds using declared resources, never fabricated image or font hashes', () => {
    let d = doc();
    for (const kind of ['rectangle', 'text', 'image', 'clock', 'group'] as const) {
      const before = d.elements.length; d = addElement(d, kind, `new-${kind}`);
      expect(d.elements).toHaveLength(before + 1); expect(d.elements.at(-1)?.kind).toBe(kind);
    }
    const empty = { ...doc(), fonts: [], assets: {} };
    expect(() => addElement(empty, 'text', 'text')).toThrow();
    expect(() => addElement(empty, 'image', 'image')).toThrow();
  });
  it('validates numeric/enum/colour properties at the control edge', () => {
    const d = doc(), e = element(d, 'rectangle');
    for (const [p, v] of [['opacity', 2], ['width', -1], ['x', NaN], ['fillColour', 'red'], ['blend', 'invalid']] as const)
      expect(() => changeProperty(d, e.id, p, v)).toThrow();
    expect(changeProperty(d, e.id, 'radius', 8).elements.find(n => n.id === e.id)?.properties).toMatchObject({ radius: 8 });
    expect(() => changeProperty(d, e.id, 'text', 'wrong kind')).toThrow();
  });
  it('binds compatible scalar/list selections only and checks every choice option', () => {
    const d = doc(), text = element(d, 'text');
    d.fields.push({ kind: 'list', id: 'names', label: 'Names', required: false, items: { kind: 'text', multiline: false }, default: ['Home', 'Away'] });
    expect(() => bindProperty(d, text.id, 'text', { fieldId: 'names' })).toThrow();
    expect(() => bindProperty(d, text.id, 'text', { fieldId: 'names', index: 2 })).toThrow();
    const bound = bindProperty(d, text.id, 'text', { fieldId: 'names', index: 1 }).elements.find(e => e.id === text.id);
    expect(bound?.kind === 'text' && bound.bindings.text).toEqual({ fieldId: 'names', index: 1 });
    d.fields.push({ kind: 'choice', id: 'aligns', label: 'Align', required: false, default: 'left', choices: [{ value: 'left', label: 'Left' }, { value: 'bad', label: 'Bad' }] });
    expect(() => bindProperty(d, text.id, 'align', { fieldId: 'aligns' })).toThrow();
  });
  it('lock is inherited, blocks property/reparent edits; eye never changes playback elements', () => {
    let d = doc(); const g = element(d, 'group'), child = d.elements.find(e => e.parentId === g.id)!;
    const original = structuredClone(d.elements);
    d = setEditorFlag(d, g.id, 'hidden', true); expect(d.elements).toEqual(original);
    d = setEditorFlag(d, g.id, 'locked', true);
    expect(() => changeProperty(d, child.id, 'x', 1)).toThrow();
    expect(() => reparent(d, child.id, undefined)).toThrow();
  });
});

describe('U1 canvas coordinates', () => {
  it('fits/zooms without distorting the full raster; pointer roundtrip', () => {
    expect(fitViewport(1000, 600, 1920, 1080, 'fit').scale).toBeCloseTo(1000 / 1920);
    expect(fitViewport(1000, 600, 1920, 1080, 0.5).scale).toBe(0.5);
    const d = doc(), e = d.elements.at(-1)!; const m = worldMatrix(d, e.id);
    const p = { x: 37, y: 81 }; const roundtrip = apply(inverse(m), apply(m, p));
    expect(roundtrip.x).toBeCloseTo(p.x); expect(roundtrip.y).toBeCloseTo(p.y);
  });
  it('reparents rotated elements preserving all world corners, without scaling descendants', () => {
    let d = doc(); const e = element(d, 'rectangle');
    d = addElement(d, 'group', 'rotated');
    d = changeProperty(d, 'rotated', 'rotation', 31);
    d = changeProperty(d, 'rotated', 'x', 40);
    const before = selectionCorners(d, e.id);
    const next = reparent(d, e.id, 'rotated');
    const after = selectionCorners(next, e.id);
    after.forEach((p, i) => { expect(p.x).toBeCloseTo(before[i].x); expect(p.y).toBeCloseTo(before[i].y); });
    expect(() => reparent(next, 'rotated', e.id)).toThrow();
  });
  it('hit tests front to back and rejects hidden/locked/masked descendants', () => {
    let d = doc(); d.elements = []; d = addElement(d, 'rectangle', 'back'); d = addElement(d, 'rectangle', 'front');
    expect(hitTest(d, { x: 110, y: 110 })?.id).toBe('front');
    d = setEditorFlag(d, 'front', 'hidden', true); expect(hitTest(d, { x: 110, y: 110 })?.id).toBe('back');
    d = setEditorFlag(d, 'back', 'locked', true); expect(hitTest(d, { x: 110, y: 110 })).toBeUndefined();
  });
  it('snaps in raster units at all zooms, safe guides win ties and disabled snapping is exact', () => {
    const raster = doc().raster;
    expect(snapPoint({ x: 95, y: 53 }, raster, { grid: true, safe: true, scale: 0.5 })).toEqual({ x: 96, y: 54 });
    expect(snapPoint({ x: 31, y: 29 }, raster, { grid: true, safe: false, scale: 1 })).toEqual({ x: 30, y: 30 });
    expect(snapPoint({ x: 31, y: 29 }, raster, { grid: false, safe: false, scale: 1 })).toEqual({ x: 31, y: 29 });
  });
});
