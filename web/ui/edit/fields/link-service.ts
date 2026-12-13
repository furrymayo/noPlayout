// E dec20b5 / ADR 0157. The caller supplies its existing engine HTTP transport;
// this adapter never selects an origin, reads credentials or changes auth policy.
import type {Document,Field} from '../../../shared/designed';
import type {EditorProblem} from '../../../shared/editor-api';
import type {EditorResult} from '../../../shared/editor-ui';
import type {LinkFormat,VariableType} from '../../lib/types';
import {fillPath} from '../../lib/routes';
import {copyJson} from '../../lib/clone';
import {panels as W} from '../../wording/edit-panels';
import {Operation} from '../library/operation';
import {formatLinkImpact,type LinkedUse,type LinkImpact,type LinkImpactService,type MachineBrokenUse} from './links';
export const LINK_IMPACT_ROUTE={method:'POST',path:'/api/v1/editor/documents/{id}/link-impact'}as const;
export type LinkImpactTransport=(path:string,init:RequestInit)=>Promise<Response>;
const MAX_BYTES=4_194_304,MAX_USES=16_384;
const formats:readonly LinkFormat[]=['mss-tenths','mss','seconds','seconds-tenths','tenths','as-is','ordinal','upper-case','identity','match-choice'];
const variableTypes:readonly VariableType[]=['number','text','yesNo','clock'];
const fieldKinds:readonly Field['kind'][]=['text','number','boolean','colour','image','choice','list'];
interface WireUse{itemId:string;itemName:string;takeId:number;fieldId:string;fieldLabel:string;variableId:string;variableName:string|null;variableType:VariableType|null;format:LinkFormat;resolves:boolean}
function requireValue(value:unknown):asserts value{if(!value)throw new Error('Invalid link-impact response');}
function object(value:unknown):Record<string,unknown>{requireValue(value&&typeof value==='object'&&!Array.isArray(value));return value as Record<string,unknown>;}
function text(value:unknown,max=65_536):value is string{return typeof value==='string'&&value.length<=max;}
function uuid(value:unknown):value is string{return typeof value==='string'&&/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value);}
function use(value:unknown):WireUse{
  const u=object(value);
  requireValue(uuid(u.itemId)&&uuid(u.variableId)&&text(u.itemName,256)&&text(u.fieldId,128)&&u.fieldId.length>0&&text(u.fieldLabel,256));
  requireValue(Number.isInteger(u.takeId)&&(u.takeId as number)>=0&&(u.takeId as number)<=65_535&&typeof u.resolves==='boolean');
  requireValue(u.variableName===null||text(u.variableName,256));
  requireValue(u.variableType===null||variableTypes.includes(u.variableType as VariableType));
  requireValue(formats.includes(u.format as LinkFormat));
  requireValue(!u.resolves||(u.variableName!==null&&u.variableType!==null));
  return{itemId:u.itemId,itemName:u.itemName as string,takeId:u.takeId as number,fieldId:u.fieldId as string,fieldLabel:u.fieldLabel as string,variableId:u.variableId,variableName:u.variableName as string|null,variableType:u.variableType as VariableType|null,format:u.format as LinkFormat,resolves:u.resolves as boolean};
}
function display(u:WireUse):LinkedUse{return{...u,variableName:u.variableName??W.missingVariable};}
const key=(u:WireUse)=>JSON.stringify([u.itemId,u.fieldId,u.variableId]);
/** Validate wire facts, not link compatibility. E alone decides what newly breaks. */
export function decodeLinkImpact(value:unknown,draft:Document):LinkImpact{
  const body=object(value);requireValue(body.showId===null||uuid(body.showId));
  requireValue(Array.isArray(body.uses)&&body.uses.length<=MAX_USES&&Array.isArray(body.breaks)&&body.breaks.length<=MAX_USES);
  const uses=body.uses.map(use),byKey=new Map(uses.map(u=>[key(u),u]));requireValue(byKey.size===uses.length);
  if(body.showId===null)requireValue(!uses.length&&!body.breaks.length);
  const broken:MachineBrokenUse[]=[],seen=new Set<string>();
  for(const value of body.breaks){
    const b=object(value),linked=use(b),saved=byKey.get(key(linked));
    requireValue(saved&&JSON.stringify(saved)===JSON.stringify(linked)&&!seen.has(key(linked)));seen.add(key(linked));
    requireValue(['id','kind','choices','deleted'].includes(b.control as string)&&text(b.detail));
    requireValue(b.fieldKind===null||fieldKinds.includes(b.fieldKind as Field['kind']));
    // Preserve unresolved saved uses in the tag/popover, never count them as NEW breaks.
    if(!linked.resolves)continue;
    if(b.control==='kind'||b.control==='choices')requireValue(draft.fields.find(f=>f.id===linked.fieldId)?.kind===b.fieldKind);
    broken.push({...display(linked),control:b.control as MachineBrokenUse['control'],detail:b.detail as string});
  }
  return{...formatLinkImpact(uses.map(display),broken,draft),showId:body.showId as string|null};
}
async function readJson(response:Response,signal:AbortSignal):Promise<unknown>{
  requireValue(/^application\/(json|problem\+json)(;|$)/i.test(response.headers.get('content-type')??''));
  const reader=response.body?.getReader();requireValue(reader);
  const cancel=()=>{void reader.cancel().catch(()=>{});};signal.addEventListener('abort',cancel,{once:true});
  const decoder=new TextDecoder('utf-8',{fatal:true});let bytes=0,text='';
  try{
    for(;;){signal.throwIfAborted();const part=await reader.read();signal.throwIfAborted();if(part.done)break;bytes+=part.value.byteLength;requireValue(bytes<=MAX_BYTES);text+=decoder.decode(part.value,{stream:true});}
    return JSON.parse(text+decoder.decode());
  }finally{signal.removeEventListener('abort',cancel);cancel();reader.releaseLock();}
}
const failed=(status:number):EditorResult<never>=>({ok:false,error:{type:'about:blank',status,title:W.failed}});
/** Real Fetch Response adapter; inject U1's existing authenticated engine transport. */
export function createLinkImpactService(transport:LinkImpactTransport):LinkImpactService{
  return{async inspect(document,signal){
    if(signal.aborted)return failed(0);
    const operation=new Operation(),abort=()=>operation.cancel();signal.addEventListener('abort',abort,{once:true});let status=0;
    try{
      const draft=copyJson(document);requireValue(text(draft.id,128)&&draft.id.length>0);
      return await operation.run(async inner=>{
        const response=await transport(fillPath(LINK_IMPACT_ROUTE.path,{id:draft.id}),{method:LINK_IMPACT_ROUTE.method,headers:{accept:'application/json','content-type':'application/json'},body:JSON.stringify({draft}),signal:inner});
        status=response.status;const body=await readJson(response,inner);inner.throwIfAborted();
        if(!response.ok){const p=object(body);requireValue(text(p.type,1024)&&text(p.title,1024)&&p.status===status);console.warn('Edit link impact refused',status);return{ok:false,error:p as unknown as EditorProblem}as const;}
        requireValue(status===200);return{ok:true,value:decodeLinkImpact(body,draft)}as const;
      });
    }catch{
      if(!signal.aborted)console.warn('Edit link impact failed',status);
      return failed(status===200?502:0);
    }finally{signal.removeEventListener('abort',abort);operation.cancel();}
  }};
}
