import type { ReturnPayload } from 'ograf';
import type { Data, Document } from '../shared/designed';
import type { Timestamp } from '../host/protocol';
import type { CustomActionInput, DesignedRuntime, DesignedState, EditorController, HostTiming, PlayInput, RestorePayload, RuntimeInjection, TimedInput } from './runtime-contract';
import { advance, canonicalState, elapsedMs, enterSegment, evaluate, initialState, updateData, validateState, validTimestamp } from './evaluator';
import { EDITOR_HOOK, type EditorMount, type EditorMountHook } from './editor-hook';
import { DesignedSurface } from './surface';

// Promise readiness only; segment evaluation/animation remains timestamp-driven (ADR0144 r12).
const DESIGNED_COMPLETION_MAX_MS = 4000;

/** Operation-specific refusal: a fixed safe reason for the host's Result/log, never data, paths or a stack. */
function refuse(operation: string, cause: unknown): { statusCode: 422; statusMessage: string } {
  const reason = cause instanceof Error ? cause.message : 'unexpected failure';
  console.warn(`Designed runtime refused ${operation}: ${reason}`);
  return { statusCode: 422, statusMessage: `Designed ${operation} refused: ${reason}` };
}

/** One runtime for generated export and private editor sessions. E supplies the exact byte hash. */
export function createDesignedRuntime(document: Document, injection: RuntimeInjection): DesignedRuntime {
  if (document.formatVersion !== 1 || !Array.isArray(document.elements) || !Array.isArray(document.segments) || !/^[0-9a-f]{64}$/.test(injection.documentHash)) throw new Error('Invalid Designed runtime input');
  // Engine validation is normative. Clone the validated playback document so an editor cannot mutate it under a running instance.
  document = structuredClone(document);
  const surface = injection.mount ? new DesignedSurface(document, injection.mount) : undefined;
  let state: DesignedState | undefined;
  let disposed = false;
  let now: () => Timestamp = () => { const us = Math.round(performance.now() * 1000); return { utcUs: us, mono: { run: 'designed-local', us } }; };
  let raf: number | undefined;
  const completions = new Map<ReturnType<typeof setTimeout>, () => void>();
  let hook: EditorMountHook | undefined;
  let editorState: DesignedState | undefined;
  let editorTime = 0, editorReceipt = 0, editorPlaying = false, editorLoop = false;
  const required = () => { if (!state || disposed) throw new Error('graphic is not loaded'); return state; };
  const timing = (input: TimedInput): HostTiming => {
    if (input.v_noplayout) {
      if (!validTimestamp(input.v_noplayout.ts) || typeof input.v_noplayout.serverNow !== 'function') throw new Error('invalid action timestamp');
      now = input.v_noplayout.serverNow; return input.v_noplayout;
    }
    // Another host: anchor on receipt with the same local monotonic source used for display (ADR 0144 §4).
    return { ts: now(), replay: false, serverNow: now };
  };
  /** Durable cut intent is the ORIGINAL request; a transport replay's forced skipAnimation only controls waiting (ADR 0144 §7). */
  const explicit = (input: TimedInput & { skipAnimation?: boolean }) => input.v_noplayout?.skipAnimationRequested ?? input.skipAnimation ?? false;
  const render = () => {
    if (!state || disposed) return;
    if (editorState) {
      const segment = document.segments.find(s => s.id === editorState!.currentSegment!.segmentId)!;
      const elapsed = editorTime + (editorPlaying ? Math.max(0, performance.now() - editorReceipt) : 0);
      const time = editorLoop && segment.durationMs > 0 ? elapsed % segment.durationMs : Math.min(segment.durationMs, elapsed);
      const frame = evaluate(document, editorState, advance(editorState.currentSegment!.startTs, time));
      surface?.paint(frame);
      hook?.editorSample?.({ segmentId: frame.segmentId, timeMs: time });
      if (elapsed >= segment.durationMs && !editorLoop) { editorTime = segment.durationMs; editorPlaying = false; }
      hook?.observe?.({ segmentId: segment.id, timeMs: time, paused: !editorPlaying, loop: editorLoop });
    } else {
      const frame = evaluate(document, state, now());
      surface?.paint(frame);
      hook?.programSample?.({ segmentId: frame.segmentId, timeMs: frame.timeMs });
    }
  };
  const moving = () => {
    if (!state || disposed || !surface) return false;
    if (editorState) return editorPlaying;
    const time = now(); const frame = evaluate(document, state, time);
    return Object.values(frame.clocks).some(c => c.running)
      || !!state.currentSegment && !state.currentSegment.explicitCut && frame.timeMs < document.segments.find(s => s.id === state!.currentSegment!.segmentId)!.durationMs
      || state.activeTransitions.some(t => t.durationMs > 0 && elapsedMs(time, t.startTs) < t.durationMs);
  };
  const draw = () => {
    render();
    if (raf === undefined && moving() && typeof requestAnimationFrame === 'function') raf = requestAnimationFrame(() => { raf = undefined; draw(); });
  };
  /** Play/jump signal readiness; stop waits its timestamp-bound capped OUT before host disposal (ADR0144 r12/r13). */
  const finish = <T extends ReturnPayload>(durationMs: number, t: HostTiming, cut: boolean, result: T, cap = false): Promise<T> => {
    draw();
    const remaining = cut || (!cap && durationMs > DESIGNED_COMPLETION_MAX_MS) ? 0
      : (cap ? Math.min(durationMs, DESIGNED_COMPLETION_MAX_MS) : durationMs) - elapsedMs(t.serverNow(), t.ts);
    if (remaining <= 0) return Promise.resolve(result);
    return new Promise<T>(resolve => {
      const complete = () => { completions.delete(timer); resolve(result); };
      const timer = setTimeout(complete, remaining); completions.set(timer, complete);
    });
  };
  const canonical = (segmentId: string, data: Data): DesignedState => canonicalState(document, injection.documentHash, data, segmentId);
  const seek = (segmentId: string, timeMs: number) => {
    if (!Number.isFinite(timeMs) || timeMs < 0) throw new Error('invalid seek time');
    editorState = canonical(segmentId, editorState?.data ?? required().data);
    editorTime = timeMs; editorReceipt = performance.now(); editorPlaying = false; draw();
  };
  const controller: EditorController = {
    seek,
    play(segmentId) { seek(segmentId, 0); editorPlaying = true; editorReceipt = performance.now(); draw(); },
    pause() { if (editorPlaying) editorTime += Math.max(0, performance.now() - editorReceipt); editorPlaying = false; draw(); },
    resume() {
      required();
      if (!editorState?.currentSegment) throw new Error('editor seek is not set');
      if (!editorPlaying) { editorReceipt = performance.now(); editorPlaying = true; }
      draw();
    },
    loop(enabled) { editorLoop = enabled; draw(); },
    setData(data) {
      const prior = editorState?.currentSegment?.segmentId ?? document.segments[0].id;
      const updated = updateData(document, editorState ?? required(), data, now(), true);
      editorState = canonical(prior, updated.data); editorReceipt = performance.now(); draw();
    },
    setPresentation(presentation) { surface?.presentation(presentation); draw(); },
  };
  injection.editor?.attachController(controller);
  const runtime = {
    async load(input) {
      try {
        if (disposed) return refuse('load', new Error('graphic is disposed'));
        const t = timing(input); const next = initialState(document, injection.documentHash, input.data ?? {}, t.ts);
        state = next; editorState = undefined;
        // The private editor page set this on the element it constructed, before load (editor-hook.ts).
        if (!injection.editor && !hook) { hook = (injection.mount as EditorMount | undefined)?.[EDITOR_HOOK]; hook?.attachController(controller); }
        draw(); await surface?.ready(); draw(); return { statusCode: 200 };
      } catch (cause) { return refuse('load', cause); }
    },
    playAction(input) {
      try {
        const prior = required(), t = timing(input);
        const steps = document.segments.filter(segment => segment.kind !== 'out');
        const index = steps.findIndex(segment => segment.id === prior.currentSegment?.segmentId);
        const target = input.goto ?? index + (input.delta ?? 1);
        if (!Number.isSafeInteger(target) || target < 0) return Promise.resolve(refuse('playAction', new Error('step is out of range')));
        if (target >= steps.length) { state = { ...prior, phase: 'ended' }; return Promise.resolve({ statusCode: 200 }); }
        const segment = steps[target]; const cut = explicit(input); state = enterSegment(document, prior, segment.id, t.ts, cut);
        return finish(segment.durationMs, t, cut || !!input.skipAnimation, { statusCode: 200, currentStep: target });
      } catch (cause) { return Promise.resolve(refuse('playAction', cause)); }
    },
    stopAction(input) {
      try {
        const t = timing(input); const segment = document.segments.find(s => s.kind === 'out')!; const cut = explicit(input);
        state = enterSegment(document, required(), segment.id, t.ts, cut); return finish(segment.durationMs, t, cut || !!input.skipAnimation, { statusCode: 200 }, true);
      } catch (cause) { return Promise.resolve(refuse('stopAction', cause)); }
    },
    updateAction(input) {
      try { const t = timing(input); state = updateData(document, required(), input.data, t.ts, explicit(input)); draw(); return Promise.resolve({ statusCode: 200 }); }
      catch (cause) { return Promise.resolve(refuse('updateAction', cause)); }
    },
    async dispose() {
      disposed = true; if (raf !== undefined) cancelAnimationFrame(raf); raf = undefined;
      for (const [timer, complete] of completions) { clearTimeout(timer); complete(); }
      surface?.dispose(); return { statusCode: 200 };
    },
    customAction(input: CustomActionInput) {
      try {
        if (input.id === 'v_noplayout_checkpoint') return Promise.resolve({ statusCode: 200 as const, result: structuredClone(required()) });
        if (input.id === 'v_noplayout_restore') {
          const payload = input.payload as RestorePayload;
          if (!payload || !validTimestamp(payload.cutTs) || !validTimestamp(payload.nowTs)) return Promise.resolve(refuse('restore', new Error('malformed restore envelope')));
          const next = validateState(document, injection.documentHash, payload.state);
          if (input.v_noplayout) timing(input);
          state = next; editorState = undefined; draw(); return Promise.resolve({ statusCode: 200 });
        }
        const action = document.actions.find(action => action.id === input.id);
        if (!action) return Promise.resolve(refuse('customAction', new Error('unknown custom action')));
        const t = timing(input);
        if (action.kind === 'setField') { state = updateData(document, required(), { [action.fieldId]: action.value }, t.ts, explicit(input)); draw(); return Promise.resolve({ statusCode: 200 }); }
        const segment = document.segments.find(s => s.id === action.segmentId)!; const cut = explicit(input);
        state = enterSegment(document, required(), segment.id, t.ts, cut);
        return finish(segment.durationMs, t, cut || !!input.skipAnimation, { statusCode: 200 });
      } catch (cause) { return Promise.resolve(refuse(input.id === 'v_noplayout_restore' ? 'restore' : 'customAction', cause)); }
    },
  } satisfies Omit<DesignedRuntime, 'customAction' | 'playAction'> & {
    // ograf 1.2.1 incorrectly requires currentStep even for ended/error results (ADR0144).
    playAction(input: PlayInput): Promise<ReturnPayload & { currentStep?: number }>;
    customAction(input: CustomActionInput): Promise<ReturnPayload>;
  };
  // Local adapter only; do not fork the frozen contract or invent a currentStep for ended.
  return runtime as unknown as DesignedRuntime;
}
