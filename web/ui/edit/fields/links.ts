// U2-local read-only service adapter: E owns all compatibility decisions. The
// adapter maps E's response into display facts; it must not recompute S1 rules.
import type { Document } from '../../../shared/designed';
import { panels as W } from '../../wording/edit-panels';
import type { EditorResult } from '../../../shared/editor-ui';
import type { LinkFormat, VariableType } from '../../lib/types';
export interface MachineBrokenUse extends LinkedUse {
  control: BrokenUse['control'];
  /** Short machine fact: the unmatched current value or stored format name. */
  detail?: string;
  incompatibleSubject?: 'number' | 'text' | 'boolean' | 'clock';
}
/** Wording projection only. E has ALREADY decided every break. This function
 * never evaluates links, choices, formats or whether a variable is compatible.
 * U1/E's network adapter supplies normalized facts, not engine display sentences. */
export function formatLinkImpact(uses: LinkedUse[], breaks: MachineBrokenUse[], draft: Document): LinkImpact {
  return { uses, breaks: breaks.map(use => {
    let reason: string;
    switch (use.control) {
      case 'id': reason = 'the id changes'; break;
      case 'deleted': reason = 'the field is deleted'; break;
      case 'choices':
        if (typeof use.detail !== 'string' || use.detail.length > 65_536) throw new Error(W.failed);
        reason = `no choice matches "${use.detail}"`; break;
      case 'kind': {
        const field = draft.fields.find(f => f.id === use.fieldId);
        if (!field) throw new Error(W.failed);
        if (field.kind === 'list') reason = "a List field can't be linked";
        else if (use.incompatibleSubject) {
          const subjects = { number: 'a number', text: 'text', boolean: 'a Yes/No value', clock: 'a clock' };
          if (!Object.hasOwn(subjects, use.incompatibleSubject)) throw new Error(W.failed);
          reason = `${subjects[use.incompatibleSubject]} can't feed a ${W.kinds[field.kind === 'image' || field.kind === 'colour' ? 'text' : field.kind]} field`;
        } else reason = `its format doesn't fit a ${W.kinds[field.kind === 'image' || field.kind === 'colour' ? 'text' : field.kind]} field`;
        break;
      }
      default: throw new Error(W.failed);
    }
    const { detail: _detail, incompatibleSubject: _subject, ...identity } = use;
    return { ...identity, reason };
  }) };
}
export interface LinkedUse { fieldId:string; fieldLabel:string; itemId:string; itemName:string; takeId?:number; variableId:string; variableName:string; variableType?:VariableType|null; format?:LinkFormat; resolves?:boolean }
export interface BrokenUse extends LinkedUse { reason:string; control:'id'|'kind'|'choices'|'deleted' }
export interface LinkImpact { uses:LinkedUse[]; breaks:BrokenUse[]; showId?:string|null }
export interface LinkImpactService { inspect(document:Document,signal:AbortSignal):Promise<EditorResult<LinkImpact>> }
export type { RegisterSaveGuard } from '../composition';
export type FormatLinkImpact = typeof formatLinkImpact;
export function itemName(use:LinkedUse):string{return `${use.takeId===undefined?'':`${use.takeId} `}${use.itemName}`;}
export function linkLine(use:LinkedUse):string{return `${itemName(use)} · ${use.fieldLabel} ⇄ ${use.variableName}`;}
export function inlineBreak(uses:BrokenUse[]):string {
  const variables=new Set(uses.map(u=>u.variableId)),first=uses[0];
  if(!first)return '';
  if(uses.length===1)return `⚠ ${itemName(first)} stops following ${first.variableName} after Save: ${first.reason}.`;
  return `⚠ ${uses.length} linked items stop following ${variables.size===1?first.variableName:'their variables'} after Save: ${first.reason}.`;
}
