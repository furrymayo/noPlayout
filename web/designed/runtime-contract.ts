import type { GraphicsAPI, ReturnPayload } from 'ograf';
import type { Timestamp } from '../host/protocol';
import type { Method } from '../host/protocol';
import type { ContentHash, Data, Document, PropertyValues } from '../shared/designed';

export interface HostTiming {
  ts: Timestamp; replay: boolean; serverNow: () => Timestamp;
  /** Original action params before the host's forced stale/replay skipAnimation override.
   * TODO(M5-R): populate this in HostRuntime, see STATUS.md; A0 changes its contract only. */
  skipAnimationRequested?: boolean;
}
export interface TimedInput { v_noplayout?: HostTiming }
/** OGraf input data is untrusted unknown. TODO(M5-R): validate it before it enters typed Data;
 * see STATUS.md. A foreign host may omit v_noplayout; R supplies receipt-time/performance timing. */
export type MethodInput<M extends Method> = Parameters<GraphicsAPI.Graphic[M]>[0] & TimedInput;
export type LoadInput = MethodInput<'load'>;
export type PlayInput = MethodInput<'playAction'>;
export type StopInput = MethodInput<'stopAction'>;
export type UpdateInput = MethodInput<'updateAction'>;
export type CustomActionInput = MethodInput<'customAction'>;
export type DisposeInput = MethodInput<'dispose'>;
export type PropertyState = Record<string, Partial<PropertyValues>>;
export interface ClockAnchor { running: boolean; valueAtTs: number; ts: Timestamp }
export interface TransitionAnchor {
  fieldId: string; segmentId: string; startTs: Timestamp; durationMs: number; baseProperties: PropertyState;
}
/** Plain JSON only: no DOM nodes, Animation, Date or monotonic-clock objects.
 * documentHash is SHA-256 of the exact immutable, UTF-8 runtime document bytes appended by E,
 * after the editor-only projection (not an invented JSON canonicalization algorithm). */
export interface DesignedState {
  version: 1; documentId: string; documentHash: ContentHash; data: Data;
  phase: 'loaded' | 'playing' | 'ended';
  currentSegment?: { segmentId: string; startTs: Timestamp; explicitCut: boolean };
  baseProperties: PropertyState; activeTransitions: TransitionAnchor[]; clocks: Record<string, ClockAnchor>;
}
/** HostRuntime.normalize unwraps `result`; do not add extra outer metadata. Capture synchronously
 * before the first await. This result is itself the state stored by the host checkpoint. */
export interface CheckpointResult { statusCode: 200; result: DesignedState }
export interface RestorePayload { state: DesignedState; cutTs: Timestamp; nowTs: Timestamp }
export type CheckpointInput = TimedInput & { id: 'v_noplayout_checkpoint'; payload: Record<string, never>; skipAnimation?: boolean };
export type RestoreInput = TimedInput & { id: 'v_noplayout_restore'; payload: RestorePayload; skipAnimation?: boolean };
export interface DesignedRuntime extends Pick<GraphicsAPI.Graphic, Method> {
  load(input: LoadInput): ReturnType<GraphicsAPI.Graphic['load']>;
  playAction(input: PlayInput): ReturnType<GraphicsAPI.Graphic['playAction']>;
  stopAction(input: StopInput): ReturnType<GraphicsAPI.Graphic['stopAction']>;
  updateAction(input: UpdateInput): ReturnType<GraphicsAPI.Graphic['updateAction']>;
  dispose(input: DisposeInput): ReturnType<GraphicsAPI.Graphic['dispose']>;
  customAction(input: CheckpointInput): Promise<CheckpointResult>;
  customAction(input: RestoreInput): Promise<ReturnPayload>;
  customAction(input: CustomActionInput): ReturnType<GraphicsAPI.Graphic['customAction']>;
}
/** Editor-only direct controller; not manifest customActions and never a window global.
 * seek is observational: evaluate a segment against captured base state, never journal it. */
export interface EditorPresentation { hiddenElementIds: readonly string[] }
export interface EditorController {
  seek(segmentId: string, timeMs: number): void;
  play(segmentId: string): void;
  pause(): void;
  /** Private capture rollback: play from the current canonical seek without restarting it.
   * Does not change segment, time, loop, data, presentation or OGraf/checkpoint state. */
  resume(): void;
  loop(enabled: boolean): void;
  setData(data: Data): void;
  /** Private eye filtering only; clean capture ignores it. Locks affect UI editing, not runtime.
   * Reference/handles remain WebKit overlays. Never exposed through OGraf customActions. */
  setPresentation(presentation: EditorPresentation): void;
  /** Passive test-build metadata sink; ordinary runtimes do not implement it. */
  hostActionIdentity?(action: number | null): void;
}
export interface RuntimeInjection {
  /** E supplies SHA-256 of the EXACT sanitized UTF-8 playback bytes appended to graphic.mjs,
   * including effective font fallback mapping. R never re-hashes JSON.stringify(parsedDocument).
   * Not draftHash: that fingerprints the full authoring draft, including editor metadata. */
  documentHash: ContentHash;
  mount?: HTMLElement;
  editor?: { attachController(controller: EditorController): void };
}
export type RuntimeFactory = (document: Document, injection: RuntimeInjection) => DesignedRuntime;
export const RUNTIME_ARTIFACT = 'web/dist/designed/runtime.mjs';
export const RUNTIME_SOURCE_MANIFEST = 'web/dist/designed/runtime.sources.json';
/** E appends the SOLE default-exported HTMLElement subclass after the unchanged runtime bytes.
 * It delegates these exact OGraf methods to named createDesignedRuntime, with
 * {mount:this,documentHash}. Missing/stale artifact => UNAVAILABLE sentinel, never a fallback;
 * E export refuses it. K release packaging requires a fresh digest and rejects TODO stubs.
 * TODO(M5-E): core embedding/build.rs integration; see STATUS.md. */
