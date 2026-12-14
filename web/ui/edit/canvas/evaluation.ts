import type {Data,Document,Mask,Transform} from '../../../shared/designed';
import {validateValue} from '../model/draft';
/** R's shared pure evaluator supplies parent-local transforms for every element.
 * Group entries also carry the evaluated mask; no world matrices or wire payload. */
export type EvaluatedTransform = Transform & {mask?:Mask};
export type EvaluateTransforms = (document:Document,data:Data,segmentId:string,timeMs:number)=>Record<string,EvaluatedTransform>;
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
      const value=values[e.id];if(!value||typeof value!=='object')throw new Error('Invalid evaluated geometry');
      for(const key of keys)validateValue(e,key,value[key]);
      const transform=Object.fromEntries(keys.map(key=>[key,value[key]])) as unknown as Transform;
      if(e.kind!=='group')return {...e,transform};
      const dynamic=!!e.bindings.mask||[...document.segments,...document.updateTransitions].some(s=>s.tracks.some(t=>t.elementId===e.id&&t.property==='mask'));
      const mask=value.mask??(dynamic?undefined:e.properties.mask);if(mask===undefined)throw new Error('Missing evaluated mask');validateValue(e,'mask',mask);
      return {...e,transform,properties:{...e.properties,mask}};
    })};
  }catch{return undefined;}
}
