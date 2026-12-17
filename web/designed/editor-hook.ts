import type { EditorController } from './runtime-contract';

/** What the runtime reports after each editor-driven paint; private page observation only. */
export interface EditorObservation { segmentId?: string; timeMs: number; paused: boolean; loop: boolean }
/**
 * Private editor seam between the generated graphic element and the editor page (ADR 0144 §2/§10).
 * E's generated default class calls createDesignedRuntime with exactly {mount:this, documentHash};
 * the private editor page sets this property on the element instance it constructed, BEFORE the
 * host calls load. The runtime reads it once at load. It is not a URL/query/global flag: an
 * exported graphic in an ordinary OGraf host has no page that sets it, so the host receives only
 * the OGraf methods. Clean capture and exported bytes never depend on it.
 */
export interface EditorMountHook {
  attachController(controller: EditorController): void;
  observe?(observation: EditorObservation): void;
  /** Synchronous read-only sample sink. Only Rust's cfg-only module injection supplies it. */
  programSample?(sample: { segmentId?: string; timeMs: number }): void;
  /** Same editor Evaluation, sampled synchronously without an extra clock or paint. */
  editorSample?(sample: { segmentId?: string; timeMs: number }): void;
}
export const EDITOR_HOOK = 'v_noplayoutEditor';
export type EditorMount = HTMLElement & { [EDITOR_HOOK]?: EditorMountHook };
