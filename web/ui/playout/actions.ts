// Playout's calls into the engine (U1; ADR-B/ADR-C): transport and cue requests change
// nothing locally (tally and the strip move on the event); edits are applied from the
// response `Change`. Refusals show the engine's `title` verbatim (a toast), except the kinds
// a screen handles itself (`takeIdUnknown`, `busy` → restore prompt, engine down → top bar).

import { ApiError, type ApiResponse, behaviourFor, call } from '../lib/api.ts';
import { hooks } from '../lib/session.svelte.ts';
import { applyChange, store } from '../lib/store.svelte.ts';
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
import { view } from './view.svelte.ts';

/** Show a refusal the way ADR-C's `kind` table says; returns false when the caller must act. */
export function report(e: unknown): boolean {
  if (!(e instanceof ApiError)) {
    toast(E.ANSWER_NOT_UNDERSTOOD, { tone: 'error' });
    return true;
  }
  if (e.kind === 'stale') return true;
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

// One wire-order chain shared by keys, rundown clicks and strip/transport clicks.
// Enqueue the entire data flush + TAKE, never just the eventual POST. A retired
// process/show cannot send waiting actions into its replacement.
let transportTail: Promise<unknown> | null = null;
let transportGeneration = -1;
let transportShow: string | undefined;
export function sendTransport<T>(send: () => Promise<T>): Promise<T | undefined> {
  const generation = store.generation;
  const show = store.document?.id;
  if (generation !== transportGeneration || show !== transportShow) {
    transportGeneration = generation;
    transportShow = show;
    transportTail = null;
  }
  const run = async () => generation === store.generation && show === store.document?.id ? send() : undefined;
  const result = (transportTail ? transportTail.then(run) : run()).catch((error: unknown) => { report(error); return undefined; });
  transportTail = result;
  void result.then(() => { if (transportTail === result) transportTail = null; });
  return result;
}

export function cueItem(itemId: ItemId): Promise<CueResponse | null> {
  return run(() => call<CueResponse>('itemCue', { params: { itemId } }));
}

export type TakeIdOutcome = 'ok' | 'unknown' | 'failed';

async function takeIdOp(route: 'takeidCue' | 'takeidTake', n: number): Promise<TakeIdOutcome> {
  try {
    const r = await call<CueResponse | TakeResponse>(route, { params: { n } });
    if (route === 'takeidTake') rememberTake(r.body as TakeResponse);
    return 'ok';
  } catch (e) {
    return report(e) ? 'failed' : 'unknown';
  }
}

/** Enter in the Take ID zone, or a Take ID key with action `cue`. */
export function takeIdCue(n: number): Promise<TakeIdOutcome> {
  return takeIdOp('takeidCue', n);
}

/** A Take ID key with action `cueAndTake`. */
export function takeIdTake(n: number): Promise<TakeIdOutcome> {
  return takeIdOp('takeidTake', n);
}

function rememberTake(r: TakeResponse | null): void {
  if (r?.play) view.lastTaken = { channel: r.channel, instanceId: r.play.dispatched.instanceId };
}

export async function take(): Promise<TakeResponse | null> {
  const r = await run(() => call<TakeResponse>('rundownTake', { body: {} }));
  rememberTake(r);
  return r;
}

export async function takeAndAdvance(): Promise<TakeResponse | null> {
  const r = await run(() => call<TakeResponse>('rundownTakeAndAdvance', { body: {} }));
  rememberTake(r);
  if (r?.advanceRefused) toast(r.advanceRefused, { tone: 'warn' });
  return r;
}

export function nextStep(selector: Selector): Promise<unknown> {
  return run(() => call('rundownNextStep', { body: { selector } }));
}

export function out(selector: Selector): Promise<unknown> {
  return run(() => call('rundownOut', { body: { selector } }));
}

export function clearLayer(channel: ChannelId, layer: number): Promise<ActionsResponse | null> {
  return run(() => call<ActionsResponse>('rundownClearLayer', { body: { channel, layer } }));
}

export async function clearAll(): Promise<ClearAllResponse | null> {
  const r = await run(() => call<ClearAllResponse>('rundownClearAll', { body: {} }));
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
