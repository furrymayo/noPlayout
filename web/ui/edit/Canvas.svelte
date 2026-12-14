<script lang="ts">
  import { onMount } from 'svelte';
  import type { Data, Document, Transform } from '../../shared/designed';
  import type { MonitorFrame, PreviewStatus } from '../../shared/editor-api';
  import type { DocumentChange } from '../../shared/editor-ui';
  import { apply, editorFlag, fitViewport, hitTest, inverse, selectionCorners, snapPoint, worldMatrix, type Point, type Zoom } from './canvas/geometry';
  import { evaluatedDocument, type CanvasPoint, type EvaluateTransforms } from './canvas/evaluation';
  import { changeProperty, translate } from './model/draft';
  import { editWords as W, wordingNeeded as N } from '../wording/edit-canvas';
  interface Props { document: Document; selectedIds: string[]; data?: Data; scrubPoint?: CanvasPoint; evaluateTransforms?: EvaluateTransforms; frame?: MonitorFrame; preview?: PreviewStatus; previewFailed?: boolean; zoom: Zoom; safe: boolean; grid: boolean; referenceUrl?: string; onSelect(ids: string[]): void; onDocumentChange(next: Document, change: DocumentChange): void; onError(error: string): void; onRetry?(): void }
  let { document: doc, selectedIds, data = {}, scrubPoint, evaluateTransforms: evaluateOverride, frame, preview, previewFailed = false, zoom, safe, grid, referenceUrl, onSelect, onDocumentChange, onError, onRetry }: Props = $props();
  let host: HTMLDivElement, width = $state(1), height = $state(1), surface: HTMLDivElement;
  const viewport = $derived(fitViewport(Math.max(1,width-32),Math.max(1,height-32),doc.raster.width,doc.raster.height,zoom));
  const selected = $derived(doc.elements.find(e => e.id === selectedIds[0]));
  // TODO(M5-R): consume the shared pure evaluateTransforms export when integrated (STATUS.md).
  // No second evaluator or substitute graphic renderer. Missing export means no guessed handles.
  const modules = import.meta.glob<{evaluateTransforms:EvaluateTransforms}>('../../designed/evaluator.ts');
  let runtimeEvaluator = $state.raw<EvaluateTransforms>();
  const sample = $derived(frame ? {segmentId:frame.segmentId,timeMs:frame.timeMs} : scrubPoint ?? {segmentId:doc.segments[0]?.id??'',timeMs:0});
  const geometry = $derived(evaluatedDocument(doc,data,sample,evaluateOverride??runtimeEvaluator));
  const corners = $derived(geometry && selected && !editorFlag(doc,selected.id,'hidden') ? selectionCorners(geometry,selected.id) : []);
  let gesture: { id: string; doc: Document; geometry: Document; expected:Transform; data: Data; sample: CanvasPoint; start: Point; transactionId: string; handle?: number } | undefined;
  const points = $derived(corners.length ? Array.from({length:8},(_,i) => i%2 === 0 ? corners[i/2] : { x: (corners[Math.floor(i/2)].x+corners[(Math.floor(i/2)+1)%4].x)/2, y: (corners[Math.floor(i/2)].y+corners[(Math.floor(i/2)+1)%4].y)/2 }) : []);
  onMount(() => {
    let closed=false;const load=modules['../../designed/evaluator.ts'];if(!evaluateOverride&&load)void load().then(module=>{if(!closed&&typeof module.evaluateTransforms==='function')runtimeEvaluator=module.evaluateTransforms;}).catch(()=>{if(!closed)onError(N.requestFailed);});
    const resize = () => { width = host.clientWidth; height = host.clientHeight; }; resize();
    const observer = new ResizeObserver(resize); observer.observe(host); return () => { closed=true; observer.disconnect(); gesture = undefined; };
  });
  function point(ev: PointerEvent): Point { const r = surface.getBoundingClientRect(); return { x: (ev.clientX-r.left)/viewport.scale, y: (ev.clientY-r.top)/viewport.scale }; }
  function start(ev: PointerEvent, handle?: number) {
    if (ev.button !== 0 || !geometry) return;
    const p = point(ev), e = handle === undefined ? hitTest(geometry,p) : selected;
    onSelect(e ? [e.id] : []);
    if (!e || editorFlag(doc,e.id,'locked')) return;
    gesture = { id: e.id, doc: structuredClone(doc), geometry: structuredClone(geometry), expected:{...doc.elements.find(n=>n.id===e.id)!.transform}, data, sample, start: p, transactionId: crypto.randomUUID(), handle };
    ev.preventDefault(); surface.setPointerCapture?.(ev.pointerId);
  }
  function move(ev: PointerEvent) {
    if (!gesture) return;
    const current=doc.elements.find(e=>e.id===gesture!.id),original=gesture.doc.elements.find(e=>e.id===gesture!.id);
    if (gesture.doc.id !== doc.id || gesture.id !== selected?.id || !current || current.parentId!==original?.parentId || Object.keys(gesture.expected).some(k=>current.transform[k as keyof Transform]!==gesture!.expected[k as keyof Transform]) || !worldMatrix(doc,current.parentId).every((v,i)=>v===worldMatrix(gesture!.doc,current.parentId)[i]) || gesture.data !== data || gesture.sample.segmentId !== sample.segmentId || gesture.sample.timeMs !== sample.timeMs || editorFlag(doc,gesture.id,'locked') || editorFlag(doc,gesture.id,'hidden')) {gesture=undefined;return;}
    const g = gesture, e = g.geometry.elements.find(e => e.id === g.id)!;
    try {
      let next: Document; const p = point(ev);
      if (g.handle === undefined) {
        const origin = apply(worldMatrix(g.geometry,e.id), {x:0,y:0});
        const target = snapPoint({x: origin.x+p.x-g.start.x, y:origin.y+p.y-g.start.y},doc.raster,{grid,safe,scale:viewport.scale});
        next = translate(g.geometry,g.id,target.x-origin.x,target.y-origin.y);
      } else {
        const local = apply(inverse(worldMatrix(g.geometry,g.id)),p), start = apply(inverse(worldMatrix(g.geometry,g.id)),g.start), dx = local.x-start.x, dy = local.y-start.y;
        const west = [0,6,7].includes(g.handle), east = [2,3,4].includes(g.handle), north = [0,1,2].includes(g.handle), south = [4,5,6].includes(g.handle);
        const w = Math.max(0,e.transform.width+(east ? dx : west ? -dx : 0)), h = Math.max(0,e.transform.height+(south ? dy : north ? -dy : 0));
        next = changeProperty(changeProperty(g.geometry,g.id,'width',w),g.id,'height',h);
        const before = apply(worldMatrix(g.geometry,g.id), {x: west ? e.transform.width-w : 0,y:north ? e.transform.height-h : 0});
        const after = apply(worldMatrix(next,g.id),{x:0,y:0}); next = translate(next,g.id,before.x-after.x,before.y-after.y);
      }
      // Apply only the local gesture delta to authoring values. Evaluated bindings,
      // tracks and masks are a projection, never serialized back into the draft.
      const projected=next.elements.find(e=>e.id===g.id)!.transform,base=g.doc.elements.find(e=>e.id===g.id)!.transform;
      let authored=doc;for(const key of ['x','y','width','height'] as const)authored=changeProperty(authored,g.id,key,base[key]+projected[key]-e.transform[key]);
      g.expected={...authored.elements.find(e=>e.id===g.id)!.transform};
      onDocumentChange(authored,{transactionId:g.transactionId,coalesce:true});
    } catch { onError(N.invalidValue); gesture = undefined; }
  }
  function end() { gesture = undefined; }
</script>
<div class="canvas-host" bind:this={host} data-testid="canvas-viewport">
  <div class="scroll">
    <div class="surface" class:running={!!frame} bind:this={surface} data-testid="edit-canvas" data-raster-width={doc.raster.width} data-raster-height={doc.raster.height} data-scale={viewport.scale} style:width="{viewport.width}px" style:height="{viewport.height}px" role="application" aria-label="Canvas" onpointerdown={ev => start(ev)} onpointermove={move} onpointerup={end} onpointercancel={end} onlostpointercapture={end}>
      {#if frame}<img class="picture" src={frame.frameUrl} alt="Preview renderer" draggable="false" />
      {:else}<div class="state" data-testid="preview-state">{#if previewFailed || preview?.state === 'failed'}<span>{W.FAILED}</span><button data-testid="preview-retry" onclick={onRetry}>{W.RETRY}</button><a href="#/health">{W.DETAILS_HEALTH}</a>{:else}{W.STARTING}{/if}</div>{/if}
      {#if referenceUrl}<img class="reference" src={referenceUrl} alt="" draggable="false" data-testid="canvas-reference" />{/if}
      <svg class="overlays" viewBox="0 0 {doc.raster.width} {doc.raster.height}" aria-hidden="true">
        {#if grid}<defs><pattern id="editor-grid" width="10" height="10" patternUnits="userSpaceOnUse"><path d="M 10 0 L 0 0 0 10" class="grid-line" /></pattern></defs><rect width="100%" height="100%" fill="url(#editor-grid)" />{/if}
        {#if safe}{#each [0.05,0.1] as inset}<rect class="safe-line" x={inset*doc.raster.width} y={inset*doc.raster.height} width={(1-2*inset)*doc.raster.width} height={(1-2*inset)*doc.raster.height} />{/each}{/if}
        {#if corners.length}<polygon data-testid="canvas-selection" points={corners.map(p => `${p.x},${p.y}`).join(' ')} class="selection" />{/if}
      </svg>
      {#if selected && !editorFlag(doc,selected.id,'locked')}{#each points as p, i}<button class="handle" data-testid="canvas-handle-{i}" aria-label="{N.resize} {i+1}" style:left="{p.x*viewport.scale}px" style:top="{p.y*viewport.scale}px" onpointerdown={ev => { ev.stopPropagation(); start(ev,i); }}></button>{/each}{/if}
    </div>
  </div>
</div>
<p class="caption" data-testid="canvas-caption">Preview renderer · {doc.raster.width} × {doc.raster.height} · {Math.round(viewport.scale*100)}%</p>
<style>
  .canvas-host { min-height: 0; flex: 1; overflow: auto; } .scroll { display: grid; place-items: center; min-width: 100%; min-height: 100%; padding: 16px; width: max-content; }
  .surface { position: relative; background: #000; flex: none; touch-action: none; outline: 1px solid var(--border); } .surface.running { background: repeating-conic-gradient(var(--checker-a) 0 25%,var(--checker-b) 0 50%) 0 0 / 24px 24px; }
  .picture, .reference, .overlays { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; } .reference { opacity: 0.5; object-fit: contain; } .state { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; padding: 24px; text-align: center; gap: 8px; color: var(--text-2); font-size: var(--size-small); }
  .selection { fill: none; stroke: var(--focus); stroke-width: 2; vector-effect: non-scaling-stroke; } .safe-line { fill: none; stroke: var(--text-3); stroke-width: 1; stroke-dasharray: 6 6; vector-effect: non-scaling-stroke; } .grid-line { stroke: var(--border-strong); fill: none; stroke-width: 0.5; }
  .handle { position: absolute; width: 10px; height: 10px; min-height: 0; padding: 0; transform: translate(-50%,-50%); border: 2px solid var(--focus); border-radius: 0; background: var(--text); cursor: nwse-resize; } .caption { padding: 8px 16px; margin: 0; color: var(--text-2); font-size: var(--size-small); }
</style>
