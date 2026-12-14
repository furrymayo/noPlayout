import type {Data,Document,Transform} from '../../../shared/designed';
import {evaluateTransforms} from '../../../designed/evaluator';
import {validateValue} from '../model/draft';
/** Canonical R helper; no local structural copy or evaluator. */
export type EvaluateTransforms = typeof evaluateTransforms;
export interface CanvasPoint {segmentId:string;timeMs:number}
export interface EditorScrubPoint extends CanvasPoint {documentId:string;documentRevision:number;editSequence:number}
const keys=['x','y','width','height','rotation','anchorX','anchorY','opacity','blend'] as const;
/** Projection only: no track interpolation, data resolution or second evaluator. */
export function evaluatedDocument(document:Document,data:Data,point:CanvasPoint,evaluate?:EvaluateTransforms):Document|undefined{
  if(!evaluate)return undefined;
  const segment=document.segments.find(s=>s.id===point.segmentId);
  if(!segment||!Number.isFinite(point.timeMs)||point.timeMs<0||point.timeMs>segment.durationMs)return undefined;
  try{
    const values=evaluate(document,data,point.segmentId,point.timeMs);
    if(!values||Object.keys(values).length!==document.elements.length)return undefined;
    return {...document,elements:document.elements.map(e=>{
      if(!Object.hasOwn(values,e.id))throw new Error('Incomplete evaluated geometry');
      const value=values[e.id],local=value?.local;if(!local||typeof local!=='object')throw new Error('Invalid evaluated geometry');
      for(const key of keys)if(key==='blend')validateValue(e,key,local[key]);else if(!Number.isFinite(local[key]))throw new Error('Non-finite evaluated geometry');
      // Exactly the DOM projection's clamping, not authoring-value validation.
      const transform:Transform={...local,width:Math.max(0,local.width),height:Math.max(0,local.height),opacity:Math.max(0,Math.min(1,local.opacity))};
      if(e.kind!=='group')return {...e,transform};
      const dynamic=!!e.bindings.mask||[...document.segments,...document.updateTransitions].some(s=>s.tracks.some(t=>t.elementId===e.id&&t.property==='mask'));
      const mask=value.mask??(dynamic?undefined:e.properties.mask);if(mask===undefined)throw new Error('Missing evaluated mask');validateValue(e,'mask',mask);
      return {...e,transform,properties:{...e.properties,mask}};
    })};
  }catch{return undefined;}
}
