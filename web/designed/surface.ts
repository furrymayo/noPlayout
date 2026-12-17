import type { Document, TextStyle } from '../shared/designed';
import type { EditorPresentation } from './runtime-contract';
import { assetPath, type Evaluation } from './evaluator';

// The module is appended to a package by E; Vite must not resolve package-relative media at build time.
const resourceUrl = (path: string) => new URL(/* @vite-ignore */ path, import.meta.url).href;

/** DOM-only projection of the pure evaluator. No HTML interpolation and no system font lookup. */
export class DesignedSurface {
  private readonly root: HTMLDivElement;
  private readonly nodes = new Map<string, HTMLElement>();
  private readonly fonts: FontFace[] = [];
  private hidden = new Set<string>();
  private readonly owner: globalThis.Document;
  constructor(private readonly document: Document, mount: HTMLElement) {
    this.owner = mount.ownerDocument;
    this.root = this.owner.createElement('div');
    Object.assign(this.root.style, { position: 'relative', width: `${document.raster.width}px`, height: `${document.raster.height}px`, overflow: 'hidden', isolation: 'isolate' });
    mount.append(this.root);
    for (const element of document.elements) {
      const node = this.owner.createElement(element.kind === 'image' ? 'img' : 'div');
      node.dataset.designedId = element.id;
      Object.assign(node.style, { position: 'absolute', boxSizing: 'border-box', margin: '0', padding: '0' });
      this.nodes.set(element.id, node);
    }
    for (const element of document.elements) (element.parentId ? this.nodes.get(element.parentId)! : this.root).append(this.nodes.get(element.id)!);
  }
  async ready(): Promise<void> {
    for (const font of this.document.fonts) {
      if (typeof FontFace === 'undefined') throw new Error('Designed font loading is unavailable');
      const face = new FontFace(`designed-${font.hash}`, `url("${resourceUrl(`fonts/${font.hash}.${font.extension}`)}")`, { weight: String(font.weight), style: font.style });
      this.fonts.push(face); this.owner.fonts.add(face); await face.load();
    }
    await Promise.all([...this.nodes.values()].filter((node): node is HTMLImageElement => node.tagName === 'IMG').map(node => node.decode()));
    if (this.document.fonts.length) await this.owner.fonts.ready;
  }
  presentation(presentation: EditorPresentation): void { this.hidden = new Set(presentation.hiddenElementIds); }
  paint(frame: Evaluation): void {
    for (const element of this.document.elements) {
      const node = this.nodes.get(element.id)!; const p = frame.properties[element.id]; const s = node.style;
      Object.assign(s, { left: `${p.x}px`, top: `${p.y}px`, width: `${Math.max(0, p.width!)}px`, height: `${Math.max(0, p.height!)}px`,
        opacity: String(Math.max(0, Math.min(1, p.opacity!))), transform: `rotate(${p.rotation}deg)`, transformOrigin: `${p.anchorX! * 100}% ${p.anchorY! * 100}%`,
        mixBlendMode: p.blend, visibility: this.hidden.has(element.id) ? 'hidden' : 'visible' });
      switch (element.kind) {
        case 'rectangle': {
          const fill = element.properties.fill;
          s.background = fill.kind === 'solid' ? p.fillColour! : `linear-gradient(${fill.angle}deg, ${fill.stops.map(stop => `${stop.colour} ${stop.offset * 100}%`).join(', ')})`;
          s.border = `${Math.max(0, p.borderWidth!)}px solid ${p.borderColour}`; s.borderRadius = `${Math.max(0, p.radius!)}px`; break;
        }
        case 'group': s.overflow = p.mask === 'none' ? 'visible' : 'hidden'; s.clipPath = p.mask === 'ellipse' ? 'ellipse(50% 50% at 50% 50%)' : p.mask === 'rectangle' ? 'inset(0)' : 'none'; break;
        case 'image': {
          const image = node as HTMLImageElement;
          const source = resourceUrl(assetPath(this.document, p.assetHash!));
          if (image.src !== source) image.src = source;
          s.objectFit = p.fit === 'stretch' ? 'fill' : p.fit!; s.objectPosition = '50% 50%'; break;
        }
        case 'text': case 'clock': {
          node.textContent = element.kind === 'clock' ? frame.clocks[element.id].text : p.text!;
          this.text(node, element.properties.style, p as unknown as TextStyle);
          break;
        }
      }
    }
  }
  private text(node: HTMLElement, base: TextStyle, p: TextStyle): void {
    Object.assign(node.style, { fontFamily: `"designed-${base.font.hash}"`, fontSize: `${p.fontSize}px`, fontWeight: String(p.fontWeight),
      letterSpacing: `${p.tracking}px`, color: p.colour, textAlign: p.align, whiteSpace: p.overflow === 'wrap' ? 'pre-wrap' : 'pre',
      overflow: 'hidden', overflowWrap: 'break-word', textOverflow: p.overflow === 'ellipsis' ? 'ellipsis' : 'clip', lineHeight: 'normal', fontVariantNumeric: 'tabular-nums' });
    if (p.shrinkToFit && node.clientWidth > 0 && node.clientHeight > 0) {
      let low = 0, high = p.fontSize;
      for (let n = 0; n < 16; n++) {
        const mid = (low + high) / 2; node.style.fontSize = `${mid}px`;
        if (node.scrollWidth > node.clientWidth || node.scrollHeight > node.clientHeight) high = mid; else low = mid;
      }
      node.style.fontSize = `${low}px`;
    }
  }
  dispose(): void { for (const font of this.fonts) this.owner.fonts.delete(font); this.root.remove(); }
}
