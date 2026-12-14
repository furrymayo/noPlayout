import type { Document, Element, Raster, Transform } from '../../../shared/designed';
export interface Point { x: number; y: number }
export type Matrix = readonly [number, number, number, number, number, number];
const identity: Matrix = [1, 0, 0, 1, 0, 0];
export function multiply(a: Matrix, b: Matrix): Matrix {
  return [a[0]*b[0]+a[2]*b[1], a[1]*b[0]+a[3]*b[1], a[0]*b[2]+a[2]*b[3], a[1]*b[2]+a[3]*b[3], a[0]*b[4]+a[2]*b[5]+a[4], a[1]*b[4]+a[3]*b[5]+a[5]];
}
export function apply(m: Matrix, p: Point): Point { return { x: m[0]*p.x+m[2]*p.y+m[4], y: m[1]*p.x+m[3]*p.y+m[5] }; }
export function inverse(m: Matrix): Matrix {
  const det = m[0]*m[3]-m[1]*m[2];
  if (Math.abs(det) < 1e-12) throw new Error('Singular editor transform');
  return [m[3]/det, -m[1]/det, -m[2]/det, m[0]/det, (m[2]*m[5]-m[3]*m[4])/det, (m[1]*m[4]-m[0]*m[5])/det];
}
export function localMatrix(t: Transform): Matrix {
  const a = t.rotation * Math.PI/180, c = Math.cos(a), s = Math.sin(a), x = t.anchorX*t.width, y = t.anchorY*t.height;
  return [c, s, -s, c, t.x+x-c*x+s*y, t.y+y-s*x-c*y];
}
export function ancestors(d: Document, id: string): Element[] {
  const chain: Element[] = [], seen = new Set<string>(); let e = d.elements.find(e => e.id === id);
  while (e) {
    if (seen.has(e.id) || chain.length >= 32) throw new Error('Invalid editor hierarchy');
    chain.unshift(e); seen.add(e.id); e = e.parentId ? d.elements.find(n => n.id === e!.parentId) : undefined;
  }
  return chain;
}
export function worldMatrix(d: Document, id?: string): Matrix {
  return id ? ancestors(d, id).reduce((m, e) => multiply(m, localMatrix(e.transform)), identity) : identity;
}
export function editorFlag(d: Document, id: string, flag: 'hidden' | 'locked'): boolean {
  return ancestors(d, id).some(e => d.editor?.elements[e.id]?.[flag]);
}
export function selectionCorners(d: Document, id: string): Point[] {
  const e = d.elements.find(n => n.id === id); if (!e) return [];
  const m = worldMatrix(d, id), t = e.transform;
  return [{ x: 0, y: 0 }, { x: t.width, y: 0 }, { x: t.width, y: t.height }, { x: 0, y: t.height }].map(p => apply(m, p));
}
function inside(d: Document, e: Element, p: Point, ellipse = false): boolean {
  const local = apply(inverse(worldMatrix(d, e.id)), p), t = e.transform;
  if (local.x < 0 || local.y < 0 || local.x > t.width || local.y > t.height) return false;
  return !ellipse || (t.width > 0 && t.height > 0 && ((local.x/t.width-0.5)*2)**2+((local.y/t.height-0.5)*2)**2 <= 1);
}
/** Group children draw after their group, sibling order is back-to-front even for a flat array. */
export function paintOrder(d: Document, parentId?: string): Element[] {
  return d.elements.filter(e => e.parentId === parentId).flatMap(e => [e, ...(e.kind === 'group' ? paintOrder(d, e.id) : [])]);
}
export function hasStaticGeometry(d: Document, id: string): boolean {
  const chain = ancestors(d, id), ids = new Set(chain.map(e => e.id));
  const geometric = new Set(['x','y','width','height','rotation','anchorX','anchorY','mask']);
  return !chain.some(e => Object.keys(e.bindings).some(p => geometric.has(p))) &&
    ![...d.segments,...d.updateTransitions].some(s => s.tracks.some(t => ids.has(t.elementId) && geometric.has(t.property)));
}
export function hitTest(d: Document, p: Point, eligible: (e: Element) => boolean = () => true): Element | undefined {
  return paintOrder(d).reverse().find(e => eligible(e) && !editorFlag(d, e.id, 'hidden') && !editorFlag(d, e.id, 'locked') && inside(d, e, p) &&
    ancestors(d, e.id).every(a => a.kind !== 'group' || a.properties.mask === 'none' || inside(d, a, p, a.properties.mask === 'ellipse')));
}
export type Zoom = 'fit' | 0.5 | 1;
export function fitViewport(w: number, h: number, rw: number, rh: number, zoom: Zoom) {
  const scale = zoom === 'fit' ? Math.max(0.001, Math.min(w/rw, h/rh)) : zoom;
  return { scale, width: rw*scale, height: rh*scale, x: Math.max(0, (w-rw*scale)/2), y: Math.max(0, (h-rh*scale)/2) };
}
/** 5/10% action/title safe, 10 raster-pixel grid; 6 display-pixel acquisition distance. */
export function snapPoint(p: Point, raster: Raster, opts: { grid: boolean; safe: boolean; scale: number }): Point {
  const snap = (v: number, dimension: number) => {
    const guides = opts.safe ? [0.05, 0.1, 0.9, 0.95].map(f => f*dimension) : [];
    if (opts.grid) guides.push(Math.round(v/10)*10);
    const closest = guides.reduce<number | undefined>((best, g) => best === undefined || Math.abs(g-v) < Math.abs(best-v) ? g : best, undefined);
    return closest !== undefined && Math.abs(closest-v)*opts.scale <= 6 ? closest : v;
  };
  return { x: snap(p.x, raster.width), y: snap(p.y, raster.height) };
}
