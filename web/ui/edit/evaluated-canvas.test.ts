// @vitest-environment happy-dom
import {afterEach,expect,it,vi} from 'vitest';
import {flushSync,mount,unmount} from 'svelte';
import type {Data,Document} from '../../shared/designed';
import type {MonitorFrame} from '../../shared/editor-api';
import example from '../../../fixtures/designed/contract-example/document.json';
import Canvas from './Canvas.svelte';
import {selectionCorners} from './canvas/geometry';
import {evaluatedDocument,type EvaluateTransforms} from './canvas/evaluation';
import {evaluateTransforms as sharedTransforms,baseProperties,mergeData,frameTransforms} from '../../designed/evaluator';
const doc=()=>{const d=structuredClone(example) as Document;d.editor={elements:{}};return d;};
const stub:EvaluateTransforms=(d,data,segmentId,time)=>{const properties=baseProperties(d,mergeData(d,{},data));Object.assign(properties.title,{x:Number((data as Data).elapsed??101),y:time,width:100,height:50,rotation:0,anchorX:0,anchorY:0});return frameTransforms(d,{properties,clocks:{},segmentId,timeMs:time});};
let instance:ReturnType<typeof mount>|undefined;
afterEach(async()=>{if(instance)await unmount(instance);instance=undefined;document.body.innerHTML='';});
it('D9 consumes the real shared local/world shape and matches its world corners with preview off',()=>{
  const d=doc(),point={segmentId:'in',timeMs:125},view=evaluatedDocument(d,{},point,sharedTransforms);
  expect(view).toBeDefined();const real=sharedTransforms(d,{},'in',125);
  expect(selectionCorners(view!,'title').map(p=>[p.x,p.y])).toEqual(real.title.world.corners);
  setup({evaluateTransforms:sharedTransforms,scrubPoint:point});expect(document.querySelector('[data-testid="canvas-selection"]')).not.toBeNull();
});
it('D9 maps runtime-clamped size/opacity instead of rejecting a valid projection',()=>{
  const d=doc(),title=d.elements.find(e=>e.id==='title')!;title.transform.width=-10;title.transform.opacity=3;
  const point={segmentId:'in',timeMs:0},view=evaluatedDocument(d,{},point,sharedTransforms)!;
  expect(view.elements.find(e=>e.id==='title')?.transform).toMatchObject({width:0,opacity:1});
  expect(selectionCorners(view,'title').map(p=>[p.x,p.y])).toEqual(sharedTransforms(d,{},'in',0).title.world.corners);
});
function setup(extra:Partial<{evaluateTransforms:EvaluateTransforms;data:Data;scrubPoint:{segmentId:string;timeMs:number};frame:MonitorFrame}>={}){
  const d=doc(),select=vi.fn(),change=vi.fn();
  instance=mount(Canvas,{target:document.body,props:{document:d,selectedIds:['title'],zoom:1,safe:false,grid:false,onSelect:select,onDocumentChange:change,onError:vi.fn(),...extra}});flushSync();return{d,select,change};
}
it('D4 evaluates offline handles at the scrub point with draft data, without substitute graphic pixels',()=>{
  const evaluate=vi.fn(stub),data:Data={elapsed:101},sample={segmentId:'in',timeMs:202};const {d}=setup({evaluateTransforms:evaluate,data,scrubPoint:sample});
  expect(evaluate).toHaveBeenCalledWith(d,data,'in',202);
  const view=evaluatedDocument(d,data,sample,stub)!;
  expect(document.querySelector('[data-testid="canvas-selection"]')?.getAttribute('points')).toBe(selectionCorners(view,'title').map(p=>`${p.x},${p.y}`).join(' '));
  expect(document.querySelectorAll('[data-testid^="canvas-handle-"]')).toHaveLength(8);
  expect(document.querySelector('.picture')).toBeNull();expect(document.querySelector('svg text')).toBeNull();
});
it('D4 uses the displayed frame time rather than a newer scrub intent',()=>{
  const d=doc(),evaluate=vi.fn(stub),data={elapsed:31};
  const frame:MonitorFrame={sourceKind:'designed',leaseId:'lease',documentRevision:2,requestId:'paint',editSequence:4,draftHash:'a'.repeat(64),frameSeq:1,segmentId:'step-1',timeMs:125,raster:d.raster,mediaType:'image/jpeg',frameUrl:'data:image/jpeg;base64,AA=='};
  setup({evaluateTransforms:evaluate,data,frame,scrubPoint:{segmentId:'in',timeMs:300}});expect(evaluate).toHaveBeenCalledWith(expect.anything(),data,'step-1',125);
});
it('D4 hit testing and dragging use evaluated geometry, not authored hit bounds',()=>{
  const {d,select,change}=setup({evaluateTransforms:stub,data:{elapsed:101},scrubPoint:{segmentId:'in',timeMs:202}});
  const surface=document.querySelector('[data-testid="edit-canvas"]')!;
  surface.dispatchEvent(new PointerEvent('pointerdown',{bubbles:true,button:0,pointerId:1,clientX:110,clientY:210}));flushSync();expect(select).toHaveBeenLastCalledWith(['title']);
  surface.dispatchEvent(new PointerEvent('pointermove',{bubbles:true,pointerId:1,clientX:130,clientY:220}));flushSync();expect(change).toHaveBeenCalledOnce();
  const next=change.mock.calls[0][0] as Document;expect(next.elements.find(e=>e.id==='title')?.transform.x).toBe(d.elements.find(e=>e.id==='title')!.transform.x+20);expect(next.elements.find(e=>e.id==='title')?.transform.y).toBe(d.elements.find(e=>e.id==='title')!.transform.y+10);
  expect(next.fields).toEqual(d.fields);expect(next.segments).toEqual(d.segments);
});
it('rejects partial, invalid and missing dynamic-mask evaluator output rather than drawing inaccurate handles',()=>{
  const d=doc(),point={segmentId:'in',timeMs:0};
  expect(evaluatedDocument(d,{},point,()=>({}))).toBeUndefined();
  expect(evaluatedDocument(d,{},point,(...args)=>{const values=stub(...args);values.title.local.x=NaN;return values;})).toBeUndefined();
  const root=d.elements.find(e=>e.id==='root')!;if(root.kind!=='group')throw new Error();root.bindings.mask={fieldId:'alignment'};
  expect(evaluatedDocument(d,{},point,(...args)=>{const values=stub(...args);delete values.root.mask;return values;})).toBeUndefined();
  expect(evaluatedDocument(d,{}, {segmentId:'missing',timeMs:0},stub)).toBeUndefined();expect(evaluatedDocument(d,{},point)).toBeUndefined();
});
