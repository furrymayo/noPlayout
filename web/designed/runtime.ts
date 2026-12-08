import type { ReturnPayload } from 'ograf';
import type { Data, Document } from '../shared/designed';
import type { Timestamp } from '../host/protocol';
import type { CustomActionInput, DesignedRuntime, DesignedState, EditorController, HostTiming, PlayInput, RestorePayload, RuntimeInjection, TimedInput } from './runtime-contract';
import { advance, elapsedMs, enterSegment, evaluate, initialState, updateData, validateState, validTimestamp } from './evaluator';
import { DesignedSurface } from './surface';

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
  let editorState: DesignedState | undefined;
  let editorTime = 0, editorReceipt = 0, editorPlaying = false, editorLoop = false;
  const required = () => { if (!state || disposed) throw new Error('Designed graphic is not loaded'); return state; };
  const timing = (input: TimedInput): HostTiming => {
    if (input.v_noplayout) {
      if (!validTimestamp(input.v_noplayout.ts) || typeof input.v_noplayout.serverNow !== 'function') throw new Error('Invalid Designed action timestamp');
      now = input.v_noplayout.serverNow; return input.v_noplayout;
    }
    return { ts: now(), replay: false, serverNow: now };
  };
  const explicit = (input: TimedInput & { skipAnimation?: boolean }) => input.v_noplayout?.skipAnimationRequested ?? input.skipAnimation ?? false;
  const render = () => {
    if (!state || disposed) return;
    if (editorState) {
      const segment = document.segments.find(s => s.id === editorState!.currentSegment!.segmentId)!;
      const elapsed = editorTime + (editorPlaying ? Math.max(0, performance.now() - editorReceipt) : 0);
      const time = editorLoop && segment.durationMs > 0 ? elapsed % segment.durationMs : Math.min(segment.durationMs, elapsed);
      surface?.paint(evaluate(document, editorState, advance(editorState.currentSegment!.startTs, time)));
      if (elapsed >= segment.durationMs && !editorLoop) { editorTime = segment.durationMs; editorPlaying = false; }
    } else surface?.paint(evaluate(document, state, now()));
  };
  const moving = () => {
    if (!state || disposed || !surface) return false;
    if (editorState) return editorPlaying;
    const time = now();
    return document.elements.some(e => e.kind === 'clock' && e.properties.source === 'internal' && state!.clocks[e.id].running)
      || !!state.currentSegment && !state.currentSegment.explicitCut && elapsedMs(time, state.currentSegment.startTs) < document.segments.find(s => s.id === state!.currentSegment!.segmentId)!.durationMs
      || state.activeTransitions.some(t => elapsedMs(time, t.startTs) < t.durationMs);
  };
  const draw = () => {
    render();
    if (raf === undefined && moving() && typeof requestAnimationFrame === 'function') raf = requestAnimationFrame(() => { raf = undefined; draw(); });
  };
  const finish = <T extends ReturnPayload>(durationMs: number, skip: boolean, result: T): Promise<T> => {
    draw();
    if (skip || durationMs === 0) return Promise.resolve(result);
    return new Promise<T>(resolve => {
      const complete = () => { completions.delete(timer); resolve(result); };
      const timer = setTimeout(complete, durationMs); completions.set(timer, complete);
    });
  };
  const error = () => ({ statusCode: 422, statusMessage: 'Invalid Designed operation' });
  const canonical = (segmentId: string, data: Data): DesignedState => {
    let next = initialState(document, injection.documentHash, data, { utcUs: 0, mono: { run: 'designed-editor', us: 0 } });
    let cursor = next.clocks[Object.keys(next.clocks)[0]]?.ts ?? { utcUs: 0, mono: { run: 'designed-editor', us: 0 } };
    for (const segment of document.segments) {
      next = enterSegment(document, next, segment.id, cursor, false);
      if (segment.id === segmentId) return next;
      cursor = advance(cursor, segment.durationMs);
    }
    throw new Error('Unknown Designed editor segment');
  };
  const seek = (segmentId: string, timeMs: number) => {
    if (!Number.isFinite(timeMs) || timeMs < 0) throw new Error('Invalid Designed seek time');
    editorState = canonical(segmentId, editorState?.data ?? required().data);
    editorTime = timeMs; editorReceipt = performance.now(); editorPlaying = false; draw();
  };
  const controller: EditorController = {
    seek,
    play(segmentId) { seek(segmentId, 0); editorPlaying = true; editorReceipt = performance.now(); draw(); },
    pause() { if (editorPlaying) editorTime += Math.max(0, performance.now() - editorReceipt); editorPlaying = false; draw(); },
    loop(enabled) { editorLoop = enabled; },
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
        if (disposed) return error();
        const t = timing(input); const next = initialState(document, injection.documentHash, input.data ?? {}, t.ts);
        state = next; editorState = undefined; draw(); await surface?.ready(); draw(); return { statusCode: 200 };
      } catch { return error(); }
    },
    playAction(input) {
      try {
        const prior = required(), t = timing(input);
        const steps = document.segments.filter(segment => segment.kind !== 'out');
        const index = steps.findIndex(segment => segment.id === prior.currentSegment?.segmentId);
        const target = input.goto ?? index + (input.delta ?? 1);
        if (!Number.isSafeInteger(target) || target < 0) return Promise.resolve(error());
        if (target >= steps.length) { state = { ...prior, phase: 'ended' }; return Promise.resolve({ statusCode: 200 }); }
        const segment = steps[target]; state = enterSegment(document, prior, segment.id, t.ts, explicit(input));
        return finish(segment.durationMs, !!input.skipAnimation, { statusCode: 200, currentStep: target });
      } catch { return Promise.resolve(error()); }
    },
    stopAction(input) {
      try { const t = timing(input); const segment = document.segments.find(s => s.kind === 'out')!;
        state = enterSegment(document, required(), segment.id, t.ts, explicit(input)); return finish(segment.durationMs, !!input.skipAnimation, { statusCode: 200 });
      } catch { return Promise.resolve(error()); }
    },
    updateAction(input) {
      try { const t = timing(input); state = updateData(document, required(), input.data, t.ts, explicit(input)); draw(); return Promise.resolve({ statusCode: 200 }); }
      catch { return Promise.resolve(error()); }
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
          if (!payload || !validTimestamp(payload.cutTs) || !validTimestamp(payload.nowTs)) return Promise.resolve(error());
          const next = validateState(document, injection.documentHash, payload.state);
          if (input.v_noplayout) timing(input);
          state = next; editorState = undefined; draw(); return Promise.resolve({ statusCode: 200 });
        }
        const action = document.actions.find(action => action.id === input.id);
        if (!action) return Promise.resolve(error());
        const t = timing(input);
        if (action.kind === 'setField') { state = updateData(document, required(), { [action.fieldId]: action.value }, t.ts, explicit(input)); draw(); return Promise.resolve({ statusCode: 200 }); }
        const segment = document.segments.find(s => s.id === action.segmentId)!;
        state = enterSegment(document, required(), segment.id, t.ts, explicit(input));
        return finish(segment.durationMs, !!input.skipAnimation, { statusCode: 200 });
      } catch { return Promise.resolve(error()); }
    },
  } satisfies Omit<DesignedRuntime, 'customAction' | 'playAction'> & {
    // ograf 1.2.1 incorrectly requires currentStep even for ended/error results (ADR0144).
    playAction(input: PlayInput): Promise<ReturnPayload & { currentStep?: number }>;
    customAction(input: CustomActionInput): Promise<ReturnPayload>;
  };
  // Local adapter only; do not fork the frozen contract or invent a currentStep for ended.
  return runtime as unknown as DesignedRuntime;
}
