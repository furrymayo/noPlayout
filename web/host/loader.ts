import type { GraphicsManifest } from 'ograf';
import type { LoadParams } from './protocol';
import type { CreatedGraphic, Graphic, InstanceIdentity } from './runtime';

/**
 * What the page draws (PLAN §2.5: a role changes presentation only, never authority).
 * `program`: the layer stack, cues hidden. `preview`: the cue slot alone over black (D-007,
 * ADR 0124); on-air layers are loaded and run (so results, seqs and beats match the program
 * page) but never drawn.
 */
export type Presentation = 'program' | 'preview';
/** The cue slot's z-index in preview presentation: above every layer (1–999). */
const PREVIEW_CUE_Z = 1000;
/**
 * Preview only: an on-air instance is loaded and run but never drawn (ADR 0124 §2, amended).
 * `visibility: hidden` keeps the slot's layout box; `display: none` removes it, and a graphic
 * that measures its text in the DOM then gets NaN geometry (lottie's SVG text in the weather
 * example: `transform="matrix(1,0,0,1,NaN,0)"`, a console error and a misrender the program
 * page never produces). `opacity: 0` keeps a graphic's own `visibility: visible` from showing.
 */
const offPreview = (slot: HTMLElement) => Object.assign(slot.style, { visibility: 'hidden', opacity: '0' });
interface LoaderAdapters {
  document: Pick<Document, 'createElement'>;
  registry: Pick<CustomElementRegistry, 'define' | 'get'>;
  stage: HTMLElement;
  baseUrl: string;
  presentation?: Presentation;
  /** Private editor page only: set the editor mount hook on the constructed element before load. */
  prepare?(graphic: HTMLElement, identity: InstanceIdentity | undefined): void;
  fetchManifest(url: string): Promise<unknown>;
  importModule(url: string): Promise<{ default: CustomElementConstructor }>;
}
const registrations = new WeakMap<object, WeakMap<CustomElementConstructor, string>>();
let nextTag = 0;
const absolute = (element: HTMLElement) => Object.assign(element.style, { position: 'absolute', inset: '0', width: '100%', height: '100%' });

/** Loads packaged ES modules natively: neither main nor its relative imports are bundled. */
export class GraphicLoader {
  private readonly layers = new Map<number, HTMLElement>();
  constructor(private readonly adapters: LoaderAdapters) {}
  async create(params: LoadParams, identity?: InstanceIdentity): Promise<CreatedGraphic> {
    const a = this.adapters;
    const url = new URL(params.graphicUrl, a.baseUrl);
    const raw = await a.fetchManifest(url.href);
    if (!raw || typeof raw !== 'object') throw new Error('Invalid OGraf manifest');
    const manifest = raw as GraphicsManifest;
    if (typeof manifest.main !== 'string' || !manifest.main || manifest.supportsRealTime !== true)
      throw new Error('OGraf manifest must declare a main module and realtime support');
    const module = await a.importModule(new URL(manifest.main, url).href);
    if (typeof module.default !== 'function') throw new Error('OGraf main must default-export a custom element class');
    let constructors = registrations.get(a.registry);
    if (!constructors) { constructors = new WeakMap(); registrations.set(a.registry, constructors); }
    let tag = constructors.get(module.default);
    if (!tag) {
      do { tag = `noplayout-graphic-${++nextTag}`; } while (a.registry.get(tag));
      a.registry.define(tag, module.default); constructors.set(module.default, tag);
    }
    const graphic = a.document.createElement(tag);
    for (const method of ['load', 'dispose', 'playAction', 'stopAction', 'updateAction', 'customAction'])
      if (typeof (graphic as unknown as Record<string, unknown>)[method] !== 'function') throw new Error('Missing OGraf method');
    a.prepare?.(graphic, identity);
    absolute(graphic); graphic.style.display = 'block';
    const slot = a.document.createElement('div'); absolute(slot);
    slot.style.isolation = 'isolate'; slot.dataset.layer = String(params.layer);
    const resolution = params.renderCharacteristics.resolution;
    if (resolution) { slot.style.width = `${resolution.width}px`; slot.style.height = `${resolution.height}px`; }
    slot.appendChild(graphic);
    const preview = a.presentation === 'preview';
    if (params.cued) {
      // visibility:hidden retains layout/ResizeObserver/font sizing; display:none does not.
      // The preview shows the cue slot itself, alone, above every layer (D-007).
      slot.style.visibility = preview ? 'visible' : 'hidden';
      if (preview) slot.style.zIndex = String(PREVIEW_CUE_Z);
      a.stage.appendChild(slot);
    } else {
      let layer = this.layers.get(params.layer);
      if (!layer) {
        layer = a.document.createElement('div'); absolute(layer);
        layer.style.zIndex = String(params.layer); layer.dataset.layer = String(params.layer);
        a.stage.appendChild(layer); this.layers.set(params.layer, layer);
      }
      // On air is not the preview's to draw: loaded and running (with its layout), never painted.
      if (preview) offPreview(slot);
      layer.appendChild(slot);
    }
    return {
      graphic: graphic as unknown as Graphic,
      manifest: manifest as CreatedGraphic['manifest'],
      surface: {
        show(layer) {
          slot.style.zIndex = String(layer); slot.dataset.layer = String(layer);
          // Taken: the instance is on air now, so it leaves the preview picture.
          if (preview) offPreview(slot); else slot.style.visibility = 'visible';
        },
        remove() { slot.remove(); },
      },
    };
  }
}

export function browserLoader(stage: HTMLElement, presentation: Presentation = 'program', prepare?: LoaderAdapters['prepare']): GraphicLoader {
  return new GraphicLoader({ document, registry: customElements, stage, baseUrl: document.baseURI, presentation, prepare,
    async fetchManifest(url) {
      const response = await fetch(url);
      if (!response.ok) throw new Error('Graphic manifest request failed');
      return response.json();
    },
    importModule: (url) => import(/* @vite-ignore */ url),
  });
}
