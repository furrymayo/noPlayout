// Structural U1 adapter for U2's published local seam; replace type imports with
// fields/links.ts when U2 is integrated. No frozen editor-ui.ts fork or S1 rules.
import type {Document} from '../../../shared/designed';
import type {EditorResult} from '../../../shared/editor-ui';
import {ApiError,call} from '../../lib/api';
import {editorProblem} from '../api';
import {wordingNeeded as N} from '../../wording/edit-canvas';
export interface LinkedUse {fieldId:string;fieldLabel:string;itemId:string;itemName:string;takeId?:number;variableId:string;variableName:string}
export interface BrokenUse extends LinkedUse {reason:string;control:'id'|'kind'|'choices'|'deleted'}
export interface LinkImpact {uses:LinkedUse[];breaks:BrokenUse[]}
export interface LinkImpactService {inspect(document:Document,signal:AbortSignal):Promise<EditorResult<LinkImpact>>}
export interface MachineBrokenUse extends LinkedUse {control:BrokenUse['control'];detail?:string;incompatibleSubject?:'number'|'text'|'boolean'|'clock'}
export type FormatLinkImpact=(uses:LinkedUse[],breaks:MachineBrokenUse[],document:Document)=>LinkImpact;
export type InspectMachine=(document:Document,signal:AbortSignal)=>Promise<unknown>;
const object=(value:unknown):value is Record<string,unknown>=>!!value&&typeof value==='object'&&!Array.isArray(value);
const text=(value:unknown):value is string=>typeof value==='string'&&value.length<=65536;
function use(value:unknown):LinkedUse{
  if(!object(value)||!['fieldId','fieldLabel','itemId','itemName','variableId'].every(key=>text(value[key]))||!(value.variableName===null||text(value.variableName))||!Number.isInteger(value.takeId)||Number(value.takeId)<0||Number(value.takeId)>65535||typeof value.resolves!=='boolean'||!text(value.format))throw new Error('Invalid link-use envelope');
  return{fieldId:value.fieldId as string,fieldLabel:value.fieldLabel as string,itemId:value.itemId as string,itemName:value.itemName as string,takeId:value.takeId as number,variableId:value.variableId as string,variableName:value.variableName===null?N.variableUnavailable:value.variableName as string};
}
const identity=(value:LinkedUse)=>JSON.stringify([value.itemId,value.fieldId,value.variableId]);
/** Only normalize machine facts. Compatibility stays in E; all sentences stay in U2. */
export function normalizeLinkImpact(value:unknown):{uses:LinkedUse[];breaks:MachineBrokenUse[]}{
  if(!object(value)||!(value.showId===null||text(value.showId))||!Array.isArray(value.uses)||!Array.isArray(value.breaks))throw new Error('Invalid link-impact envelope');
  const uses=value.uses.map(use),identities=new Set(uses.map(identity));
  if(identities.size!==uses.length||(value.showId===null&&uses.length))throw new Error('Inconsistent link-impact envelope');
  const breaks=value.breaks.map((raw:unknown)=>{
    const linked=use(raw);if(!object(raw)||!['id','kind','choices','deleted'].includes(raw.control as string)||!text(raw.detail)||raw.detail.length>1024||!identities.has(identity(linked)))throw new Error('Invalid link-break envelope');
    return{...linked,control:raw.control as BrokenUse['control'],detail:raw.detail};
  });
  return{uses,breaks};
}
const inspectMachine:InspectMachine=async(draft,signal)=>(await call<unknown>('editor-local:linkImpact',{params:{id:draft.id},body:{draft},signal,retryHeld:false})).body;
export function createLinkImpactService(format:FormatLinkImpact,request:InspectMachine=inspectMachine):LinkImpactService{
  return{async inspect(document,signal){
    try{
      if(signal.aborted)throw new Error('Inspection cancelled');
      const draft=structuredClone(document),machine=await request(draft,signal);if(signal.aborted)throw new Error('Inspection cancelled');
      const facts=normalizeLinkImpact(machine);return{ok:true,value:format(facts.uses,facts.breaks,draft)};
    }catch(error){
      if(!signal.aborted)console.warn('Edit link inspection failed',error instanceof ApiError?error.status:0);
      return{ok:false,error:editorProblem(error)};
    }
  }};
}
