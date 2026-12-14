// @vitest-environment happy-dom
// D4.1 (franky, 2026-12-13): `evaluateTransforms` is the editor canvas's handle geometry with the
// preview off. It must be the SAME evaluation the runtime paints, not a second code path, so these
// tests compare it against the DOM the real runtime projects after an editor seek to the same
// segment/time, for every element kind, with a rotated group and a nested child.
import { afterEach, describe, expect, it } from 'vitest';
import { createDesignedRuntime } from '../../designed/runtime';
import { canonicalState, evaluate, evaluateTransforms, frameTransforms, advance, type ElementTransforms } from '../../designed/evaluator';
import type { EditorController } from '../../designed/runtime-contract';
import type { Document, Element } from '../../shared/designed';
import { document as fixture, load, style, transform } from './support';

const hash = 'e'.repeat(64);
const mount = () => { const node = document.createElement('div'); document.body.append(node); return node; };
afterEach(() => { document.body.replaceChildren(); });

/** Every element kind; a group rotated about an off-centre anchor with a text child and a nested group holding an image. */
function allKinds(): Document {
  const d = fixture(); const image = 'b'.repeat(64); d.assets[image] = { extension: 'png', mediaType: 'image/png' };
  d.elements.push(
    { kind: 'group', id: 'g', name: 'Group', transform: { ...transform, x: 100, y: 50, width: 400, height: 300, rotation: 90, anchorX: 0, anchorY: 0, opacity: 0.5 }, bindings: {}, properties: { mask: 'none' } },
    { kind: 'text', id: 't', name: 'Text', parentId: 'g', transform: { ...transform, x: 40, y: 20, width: 100, height: 30, rotation: 10, opacity: 0.5 }, bindings: {}, properties: { text: 'hi', style } },
    { kind: 'group', id: 'g2', name: 'Inner', parentId: 'g', transform: { ...transform, x: 10, y: 10, width: 50, height: 50, rotation: -90, anchorX: 1, anchorY: 1 }, bindings: {}, properties: { mask: 'rectangle' } },
    { kind: 'image', id: 'i', name: 'Image', parentId: 'g2', transform: { ...transform, x: 5, y: 5, width: 20, height: 10, rotation: 0 }, bindings: {}, properties: { assetHash: image, fit: 'cover' } },
  );
  // A track on the group's x and the child's rotation during `in`, so the evaluated (not authored) values are what is compared.
  d.segments[0].tracks.push(
    { elementId: 'g', property: 'x', keyframes: [{ timeMs: 0, value: 100, easing: { kind: 'linear' } }, { timeMs: 1000, value: 300, easing: { kind: 'linear' } }] },
    { elementId: 't', property: 'rotation', keyframes: [{ timeMs: 0, value: 10, easing: { kind: 'ease-out' } }, { timeMs: 1000, value: 90, easing: { kind: 'linear' } }] },
  );
  return d;
}
const near = (a: number, b: number) => expect(a).toBeCloseTo(b, 6);
const px = (v: string) => Number.parseFloat(v);

describe('evaluateTransforms (D4.1)', () => {
  it('local transforms equal what the runtime paints into the DOM for every element kind at the same segment/time', async () => {
    const d = allKinds(); const node = mount(); let controller!: EditorController;
    const runtime = createDesignedRuntime(d, { documentHash: hash, mount: node, editor: { attachController: c => { controller = c; } } });
    await runtime.load(load());
    for (const [segmentId, timeMs] of [['in', 0], ['in', 250], ['in', 1000], ['step', 400], ['out', 999]] as const) {
      controller.seek(segmentId, timeMs);
      const transforms = evaluateTransforms(d, {}, segmentId, timeMs);
      expect(Object.keys(transforms)).toEqual(d.elements.map(e => e.id));
      for (const element of d.elements) {
        const el = node.querySelector<HTMLElement>(`[data-designed-id="${element.id}"]`)!; const { local, world } = transforms[element.id];
        near(px(el.style.left), local.x); near(px(el.style.top), local.y);
        near(px(el.style.width), world.width); near(px(el.style.height), world.height);
        expect(el.style.transform).toBe(`rotate(${local.rotation}deg)`);
        expect(el.style.transformOrigin).toBe(`${local.anchorX * 100}% ${local.anchorY * 100}%`);
        near(Number(el.style.opacity), Math.max(0, Math.min(1, local.opacity)));
        expect(el.style.mixBlendMode).toBe(local.blend);
        // The DOM parent chain is the one the world matrix composes.
        expect(el.parentElement?.dataset.designedId).toBe(element.parentId);
      }
    }
    // Evaluated, not authored: the group's x has moved along its track and the child's rotation eased.
    const quarter = evaluateTransforms(d, {}, 'in', 250);
    near(quarter.g.local.x, 150); expect(quarter.t.local.rotation).toBeGreaterThan(10); expect(quarter.t.local.rotation).toBeLessThan(90);
    await runtime.dispose({});
  });

  it('is the runtime evaluation itself: canonical state → evaluate → frameTransforms, with the draft data applied', () => {
    const d = allKinds();
    d.elements[2].bindings = { y: { fieldId: 'value' } }; // group y bound to the Number field (x carries an `in` track, which wins over the base)
    const data = { value: 700 };
    const direct = frameTransforms(d, evaluate(d, canonicalState(d, '0'.repeat(64), data, 'step'), advance(canonicalState(d, '0'.repeat(64), data, 'step').currentSegment!.startTs, 400)));
    expect(evaluateTransforms(d, data, 'step', 400)).toEqual(direct);
    expect(evaluateTransforms(d, data, 'step', 400).g.local.y).toBe(700);
    expect(evaluateTransforms(d, {}, 'step', 400).g.local.y).toBe(70000); // the field default when the draft leaves it unset
    // Entry sampling carries: `step` starts from `in`'s terminal state (x track ended at 300) when x is unbound.
    const unbound = allKinds();
    expect(evaluateTransforms(unbound, {}, 'step', 0).g.local.x).toBe(300);
    expect(evaluateTransforms(unbound, {}, 'in', 1500).g.local.x).toBe(300); // clamped to the segment's duration
    expect(() => evaluateTransforms(unbound, {}, 'missing', 0)).toThrow('unknown editor segment');
    expect(() => evaluateTransforms(unbound, {}, 'in', -1)).toThrow('invalid seek time');
    expect(() => evaluateTransforms(unbound, { value: 'x' }, 'in', 0)).toThrow();
  });

  it('world geometry composes parent groups as CSS does: translate, rotate about the anchor, opacity product, no scaling', () => {
    const d = allKinds();
    const t = evaluateTransforms(d, {}, 'in', 0);
    // Root group at (100, 50), 400×300, rotated 90° about its top-left corner: TL stays, TR goes down.
    expect(t.g.world.corners.map(p => p.map(v => Math.round(v * 1e6) / 1e6))).toEqual([[100, 50], [100, 450], [-200, 450], [-200, 50]]);
    near(t.g.world.anchor[0], 100); near(t.g.world.anchor[1], 50);
    expect(t.g.world.rotation).toBe(90); near(t.g.world.opacity, 0.5);
    // Text child at (40, 20) in the group's box, rotated 10° about its own centre, then carried through the group's 90°: check against an explicit composition.
    const child = t.t.world; const [tl] = child.corners;
    const g = t.g.world.matrix; const localTl = t.t.local; const childBoxTl = pointThrough(g, rotateAbout([localTl.x, localTl.y], localTl, 10));
    near(tl[0], childBoxTl[0]); near(tl[1], childBoxTl[1]);
    // Without the child's own rotation its TL would sit at raster (100 - 20, 50 + 40): the group's rotation alone.
    near(pointThrough(g, [localTl.x, localTl.y])[0], 80); near(pointThrough(g, [localTl.x, localTl.y])[1], 90);
    expect(child.rotation).toBe(100); near(child.opacity, 0.25); expect(child.width).toBe(100); expect(child.height).toBe(30);
    // Image inside the inner group (rotated -90° about its bottom-right): width/height unchanged, rotation sums to 0, opacity 0.5 × 1 × 1.
    expect(t.i.world.rotation).toBe(0); near(t.i.world.opacity, 0.5); expect(t.i.world.width).toBe(20); expect(t.i.world.height).toBe(10);
    const [itl, itr] = t.i.world.corners; near(Math.hypot(itr[0] - itl[0], itr[1] - itl[1]), 20); // no scaling down the chain
    // Root elements without a parent: world == local placement.
    expect(t.r.world.corners[0]).toEqual([0, 0]); expect(t.r.world.matrix.slice(4)).toEqual([0, 0]); near(t.r.world.anchor[0], 100); near(t.r.world.anchor[1], 50);
    // Negative/oversized evaluated values are clamped exactly as the projection clamps them.
    const clamped = allKinds(); (clamped.elements[0] as Element).transform = { ...transform, width: -5, opacity: 3 };
    const c = evaluateTransforms(clamped, {}, 'in', 0).r; expect(c.local.width).toBe(-5); expect(c.world.width).toBe(0); expect(c.world.opacity).toBe(1);
  });
});

/** Independent oracle for one rotation about an element's anchor, in its parent's box. */
function rotateAbout([x, y]: readonly [number, number], t: ElementTransforms['local'], degrees: number): readonly [number, number] {
  const cx = t.x + t.anchorX * t.width, cy = t.y + t.anchorY * t.height, r = (degrees * Math.PI) / 180;
  return [cx + (x - cx) * Math.cos(r) - (y - cy) * Math.sin(r), cy + (x - cx) * Math.sin(r) + (y - cy) * Math.cos(r)];
}
function pointThrough(m: ElementTransforms['world']['matrix'], [x, y]: readonly [number, number]): readonly [number, number] {
  return [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
}
