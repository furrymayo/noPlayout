import type { EditorEvent } from '../../../shared/editor-api';
import type { EventFrame } from '../../lib/types';
const object=(v:unknown):v is Record<string,unknown>=>!!v&&typeof v==='object'&&!Array.isArray(v);
const text=(v:unknown)=>typeof v==='string'&&v.length>0&&v.length<=4096;
const uint=(v:unknown)=>typeof v==='number'&&Number.isSafeInteger(v)&&v>=0;
const number=(v:unknown)=>typeof v==='number'&&Number.isFinite(v)&&v>=0;
const hash=(v:unknown)=>typeof v==='string'&&/^[0-9a-f]{64}$/.test(v);
const issues=(v:unknown)=>Array.isArray(v)&&v.every(i=>object(i)&&text(i.reasonCode)&&text(i.reason)&&text(i.where));
/** Presentation envelope checks, not a replacement for Rust document/schema validation. */
export function isEditorEvent(frame:EventFrame):frame is EventFrame & EditorEvent {
  const p=frame.payload;if(!object(p))return false;
  if(frame.kind==='editorLibrary')return Array.isArray(p.rows)&&p.rows.every(r=>object(r)&&text(r.id)&&text(r.name)&&uint(r.revision)&&uint(r.usedInRundownItems)&&issues(r.warnings)&&(r.thumbnailUrl===undefined||text(r.thumbnailUrl))&&(r.kind==='coded'||r.kind==='designed'&&text(r.documentId)));
  if(frame.kind==='editorDocument')return text(p.id)&&uint(p.revision)&&object(p.document)&&p.document.id===p.id&&p.document.formatVersion===1&&['elements','fields','fonts','segments','updateTransitions','actions'].every(k=>Array.isArray((p.document as Record<string,unknown>)[k]));
  if(frame.kind!=='editorPreview'||!text(p.leaseId)||!text(p.requestId)||!uint(p.documentRevision)||!uint(p.editSequence)||!['designed','coded'].includes(String(p.sourceKind)))return false;
  if(p.health!==undefined){const h=p.health;if(!object(h)||!number(h.rssBytes)||!number(h.capFps)||!text(h.cefVersion)||!text(h.priority)||(h.gpu!==undefined&&!text(h.gpu))||(h.lagMs!==undefined&&!number(h.lagMs)))return false;}
  if(p.state==='running')return hash(p.draftHash)&&number(p.timeMs)&&typeof p.paused==='boolean'&&typeof p.loop==='boolean'&&(p.segmentId===undefined||text(p.segmentId));
  return (p.draftHash===undefined||hash(p.draftHash))&&(p.state==='starting'||p.state==='stopped'||p.state==='failed'&&issues(p.issues));
}
