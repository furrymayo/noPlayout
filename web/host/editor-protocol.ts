import type { Data } from '../shared/designed';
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
export type EditorCommand = EditorTarget & (
  | { kind: 'seek'; segmentId: string; timeMs: number }
  | { kind: 'play'; segmentId: string }
  | { kind: 'pause' }
  | { kind: 'loop'; enabled: boolean }
  | { kind: 'setData'; data: Data }
  /** Private eye filtering only; a clean capture asks for an empty list first. */
  | { kind: 'setPresentation'; hiddenElementIds: string[] });
export type EditorDown = HostDown | { type: 'EditorCommand'; command: EditorCommand };
export type EditorUp = HostUp
  /** Sent after the command applied and the next animation frame ran, so a capture after it sees the new paint. */
  | { type: 'EditorCommandResult'; requestId: string; instanceId: string; generation: number; statusCode: number; statusMessage?: string; painted: boolean; observation?: EditorObservation }
  | ({ type: 'EditorObservation'; instanceId: string; generation: number } & EditorObservation);

const object = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && v.length <= 256;
const time = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v) && v >= 0;
function command(v: unknown): v is EditorCommand {
  if (!object(v) || !text(v.instanceId) || !Number.isSafeInteger(v.generation) || (v.generation as number) < 0 || !text(v.requestId)) return false;
  switch (v.kind) {
    case 'seek': return text(v.segmentId) && time(v.timeMs);
    case 'play': return text(v.segmentId);
    case 'pause': return true;
    case 'loop': return typeof v.enabled === 'boolean';
    case 'setData': return object(v.data);
    case 'setPresentation': return Array.isArray(v.hiddenElementIds) && v.hiddenElementIds.every(text);
    default: return false;
  }
}
/** Fail closed: editor commands are validated here, host messages by the shared host validator. */
export function parseEditorMessage(json: string): EditorDown {
  const v: unknown = JSON.parse(json);
  if (object(v) && v.type === 'EditorCommand') {
    if (!command(v.command)) throw new Error('Invalid editor command');
    return { type: 'EditorCommand', command: v.command };
  }
  return parseHostMessage(json);
}
