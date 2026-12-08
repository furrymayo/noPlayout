// Playout's calls into the engine (U1; ADR-B/ADR-C): transport and cue requests change
// nothing locally (tally and the strip move on the event); edits are applied from the
// response `Change`. Refusals show the engine's `title` verbatim (a toast), except the kinds
// a screen handles itself (`takeIdUnknown`, `busy` → restore prompt, engine down → top bar).

import { ApiError, type ApiResponse, behaviourFor, call, TRANSPORT_ROUTES } from '../lib/api.ts';
import { hooks } from '../lib/session.svelte.ts';
import { applyChange, store } from '../lib/store.svelte.ts';
import { clearHeldStatus } from '../lib/transport-status.svelte.ts';
import type {
  ActionsResponse,
  Change,
  ChannelId,
  ClearAllResponse,
  CueResponse,
  Edit,
  ItemId,
  Selector,
  TakeResponse,
} from '../lib/types.ts';
import { toast } from '../lib/ui.svelte.ts';
import { errors as E } from '../wording/errors.ts';

/** Show a refusal the way ADR-C's `kind` table says; returns false when the caller must act. */
export function report(e: unknown): boolean {
  if (!(e instanceof ApiError)) {
    toast(E.ANSWER_NOT_UNDERSTOOD, { tone: 'error' });
    return true;
  }
  if (e.kind === 'stale' || (e.kind === 'held' && TRANSPORT_ROUTES.has(e.route))) return true;
  switch (behaviourFor(e)) {
    case 'restorePrompt':
    case 'engine':
      return true;
    case 'takeIdUnknown':
      return false;
    default:
      toast(e.title, { tone: 'error', lines: e.detail ? [e.detail] : undefined });
      return true;
  }
}

async function run<T>(req: () => Promise<ApiResponse<T>>): Promise<T | null> {
  try {
    return (await req()).body;
  } catch (e) {
    report(e);
    return null;
  }
}

// One bounded press-order chain shared by keys, rundown and transport clicks.
// Hold through preparation, then release on the answer, 25 ms after fetch dispatch,
// or 500 ms after starting, whichever comes first. This is not strict wire ordering.
// The returned promise still represents completion for callers that need the answer.
let transportTail: Promise<void> | null = null;
let transportGeneration = -1;
let transportShow: string | undefined;
let transportReset = 0;
const transportEntries = new Set<{ gate: Promise<void>; sent: boolean; release: () => void }>();
const transportResetListeners = new Set<() => void>();
/** Retire screen-owned cue/TAKE slots synchronously with every chain reset. */
export function onTransportReset(listener: () => void): () => void {
  transportResetListeners.add(listener);
  return () => { transportResetListeners.delete(listener); };
}
export function resetTransport(mode: 'all' | 'preempt' = 'all'): void {
  transportReset++;
  for (const listener of transportResetListeners) listener();
  transportTail = null;
  for (const entry of transportEntries) {
    // Emergency preemption drops unsent work, but preserves an active dispatch gap.
    if (mode === 'preempt' && entry.sent) transportTail = entry.gate;
    else entry.release();
  }
  if (mode === 'all') {
    transportGeneration = -1;
    transportShow = undefined;
  }
}

export function sendTransport<T>(send: (dispatched: () => void, current: () => boolean) => Promise<T>, onExpired?: () => void): Promise<T | undefined> {
  clearHeldStatus();
  const generation = store.generation;
  const show = store.document?.id;
  const reset = transportReset;
  if (generation !== transportGeneration || show !== transportShow) {
    transportGeneration = generation;
    transportShow = show;
    transportTail = null;
  }
  const previous = transportTail;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let dispatchTimer: ReturnType<typeof setTimeout> | undefined;
  let open!: () => void;
  const gate = new Promise<void>((resolve) => { open = resolve; });
  let released = false;
  const release = () => {
    released = true;
    clearTimeout(timer);
    clearTimeout(dispatchTimer);
    transportEntries.delete(entry);
    open();
  };
  const entry = { gate, sent: false, release };
  transportEntries.add(entry);
  transportTail = gate;
  let expired = false;
  const current = () => !expired && reset === transportReset && generation === store.generation && show === store.document?.id;
  const dispatched = () => {
    if (entry.sent || released) return;
    entry.sent = true;
    dispatchTimer = setTimeout(release, 25);
  };
  const run = async () => {
    if (!current()) return;
    timer = setTimeout(() => {
      const wasCurrent = current();
      expired = true;
      release();
      if (!entry.sent && wasCurrent) onExpired?.();
    }, 500);
    return send(dispatched, current);
  };
  const result = (previous ? previous.then(run) : run()).catch((error: unknown) => { report(error); return undefined; });
  void result.then(release);
  void gate.then(() => { if (transportTail === gate) transportTail = null; });
  return result;
}

export function cueItem(itemId: ItemId, onDispatched?: () => void): Promise<CueResponse | null> {
  return run(() => call<CueResponse>('itemCue', { params: { itemId }, onDispatched }));
}

export type TakeIdOutcome = 'ok' | 'unknown' | 'failed';

async function takeIdOp(route: 'takeidCue' | 'takeidTake', n: number, onDispatched?: () => void): Promise<TakeIdOutcome> {
  try {
    await call<CueResponse | TakeResponse>(route, { params: { n }, onDispatched });
    return 'ok';
  } catch (e) {
    return report(e) ? 'failed' : 'unknown';
  }
}

/** Enter in the Take ID zone, or a Take ID key with action `cue`. */
export function takeIdCue(n: number, onDispatched?: () => void): Promise<TakeIdOutcome> {
  return takeIdOp('takeidCue', n, onDispatched);
}

/** A Take ID key with action `cueAndTake`. */
export function takeIdTake(n: number, onDispatched?: () => void): Promise<TakeIdOutcome> {
  return takeIdOp('takeidTake', n, onDispatched);
}

export function take(onDispatched?: () => void): Promise<TakeResponse | null> {
  return run(() => call<TakeResponse>('rundownTake', { body: {}, onDispatched }));
}

export async function takeAndAdvance(onDispatched?: () => void): Promise<TakeResponse | null> {
  const r = await run(() => call<TakeResponse>('rundownTakeAndAdvance', { body: {}, onDispatched }));
  if (r?.advanceRefused) toast(r.advanceRefused, { tone: 'warn' });
  return r;
}

export function nextStep(selector: Selector, onDispatched?: () => void): Promise<unknown> {
  return run(() => call('rundownNextStep', { body: { selector }, onDispatched }));
}

export function out(selector: Selector, onDispatched?: () => void): Promise<unknown> {
  return run(() => call('rundownOut', { body: { selector }, onDispatched }));
}

export function clearLayer(channel: ChannelId, layer: number, onDispatched?: () => void): Promise<ActionsResponse | null> {
  return run(() => call<ActionsResponse>('rundownClearLayer', { body: { channel, layer }, onDispatched }));
}

export async function clearAll(onDispatched?: () => void): Promise<ClearAllResponse | null> {
  const r = await run(() => call<ClearAllResponse>('rundownClearAll', { body: {}, onDispatched }));
  for (const f of r?.failed ?? []) toast(f.note, { tone: 'error' });
  return r;
}

/**
 * One show edit, applied from the answer (ADR-B). Throws the `ApiError` when `quiet` so the
 * caller can handle a specific refusal (the Take ID conflict); otherwise it is reported.
 */
export async function edit(op: Edit, opts: { quiet?: boolean } = {}): Promise<Change | null> {
  try {
    const r = await call<Change>('rundownEdit', { body: op });
    applyChange(r.body, hooks);
    if (r.body.message) toast(r.body.message);
    return r.body;
  } catch (e) {
    if (opts.quiet) throw e;
    report(e);
    return null;
  }
}

export async function undo(): Promise<Change | null> {
  const r = await run(() => call<Change>('rundownUndo'));
  if (r) applyChange(r, hooks);
  return r;
}

export async function redo(): Promise<Change | null> {
  const r = await run(() => call<Change>('rundownRedo'));
  if (r) applyChange(r, hooks);
  return r;
}
