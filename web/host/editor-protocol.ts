import type { ContentHash, Data } from '../shared/designed';
import type { PreviewDraftIdentity } from '../shared/editor-api';
import type { EditorObservation } from '../designed/editor-hook';
import type { HostDown, HostUp } from './protocol';
import { parseHostMessage } from './validation';

/**
 * Private editor session envelope (ADR 0145 §11): the ordinary host protocol plus editor control
 * messages. It travels on E's private editor session socket, never on a program channel bus, and
 * a role string on it is not authority. TODO(M5-E): the engine side (session route/actor) consumes
 * EditorUp and produces EditorDown; see STATUS.md.
 */
export interface EditorTarget { instanceId: string; generation: number; requestId: string }
/** The `previewPresentation` route's draft identity (D4.2 contract), minus requestId which EditorTarget carries. */
export type PresentationIdentity = Omit<PreviewDraftIdentity, 'requestId'>;
export type EditorCommand = EditorTarget & (
  | { kind: 'seek'; segmentId: string; timeMs: number }
  | { kind: 'play'; segmentId: string }
  | { kind: 'pause' }
  | { kind: 'loop'; enabled: boolean }
  | { kind: 'setData'; data: Data }
  /** Private eye filtering only (D4.2): draft-identified, last-wins per lease on the page, never in
   * a clean capture, checkpoint or program restore; a clean capture asks for an empty list first. */
  | (PresentationIdentity & { kind: 'setPresentation'; hiddenElementIds: string[] })
  | { kind: 'resume' });
export type EditorDown = HostDown | { type: 'EditorCommand'; command: EditorCommand }
  | { type: 'EditorIdentity'; instanceId: string; generation: number; action: number | null };
export type EditorUp = HostUp
  /** Sent after the command applied and the next animation frame ran, so a capture after it sees the new paint. */
  | { type: 'EditorCommandResult'; requestId: string; instanceId: string; generation: number; statusCode: number; statusMessage?: string; painted: boolean; observation?: EditorObservation }
  | ({ type: 'EditorObservation'; instanceId: string; generation: number } & EditorObservation);

const object = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && v.length <= 256;
const time = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v) && v >= 0;
const counter = (v: unknown): v is number => Number.isSafeInteger(v) && (v as number) >= 0;
const contentHash = (v: unknown): v is ContentHash => typeof v === 'string' && /^[0-9a-f]{64}$/.test(v);
const HIDDEN_MAX = 4096;
const hiddenIds = (v: unknown): v is string[] => Array.isArray(v) && v.length <= HIDDEN_MAX && v.every(text) && new Set(v).size === v.length;
function command(v: unknown): v is EditorCommand {
  if (!object(v) || !text(v.instanceId) || !counter(v.generation) || !text(v.requestId)) return false;
  switch (v.kind) {
    case 'seek': return text(v.segmentId) && time(v.timeMs);
    case 'play': return text(v.segmentId);
    case 'pause': return true;
    case 'resume': return true;
    case 'loop': return typeof v.enabled === 'boolean';
    case 'setData': return object(v.data);
    case 'setPresentation': return text(v.leaseId) && counter(v.documentRevision) && counter(v.editSequence) && contentHash(v.draftHash) && hiddenIds(v.hiddenElementIds);
    default: return false;
  }
}
/** Fail closed: editor commands are validated here, host messages by the shared host validator. */
export function parseEditorMessage(json: string): EditorDown {
  const v: unknown = JSON.parse(json);
  if (object(v) && v.type === 'EditorIdentity') {
    if (!text(v.instanceId) || !counter(v.generation) || !(v.action === null || (counter(v.action) && v.action <= 0xffffffff))) throw new Error('Invalid editor identity');
    return { type: 'EditorIdentity', instanceId: v.instanceId, generation: v.generation, action: v.action };
  }
  if (object(v) && v.type === 'EditorCommand') {
    if (!command(v.command)) throw new Error('Invalid editor command');
    return { type: 'EditorCommand', command: v.command };
  }
  return parseHostMessage(json);
}
