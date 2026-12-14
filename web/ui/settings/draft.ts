// The Settings draft (ADR 0129 / ADR-B: a local draft with a dirty diff against
// `settings.document@rev`, applied as one PUT with `If-Match`) and the apply outcomes of UI.md
// §4.1 chosen by status and field, never by message text (ADR-C; GAP-E9 `outcome`). Pure, so
// the whole table is unit-tested.

import type { ApiError } from '../lib/api.ts';
import type { ApplyResult, Channel, Degraded, FieldError, RunningNow, Settings, SettingsWarning } from '../lib/types.ts';
import { settings as W } from '../wording/settings.ts';

const isObject = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);

/** D64-39/41: stage removal in the document; the ordinary launch-token PUT applies it. */
export function removeImageHost(doc: Settings, host: string): Settings {
  return { ...doc, media: { ...doc.media, lanImageHosts: (doc.media?.lanImageHosts ?? []).filter(h => h !== host) } };
}
export function removedImageHosts(base: Settings | null, draft: Settings): string[] {
  return (base?.media?.lanImageHosts ?? []).filter(h => !draft.media?.lanImageHosts.includes(h));
}

/**
 * JSON pointers of the leaves that differ between `base` and `draft`. Arrays of primitives
 * (hotkey chords) compare whole; the channels array compares by index so a pointer matches
 * the engine's 422 `errors[].path`.
 */
export function changedPaths(base: unknown, draft: unknown, prefix = ''): string[] {
  if (isObject(base) && isObject(draft)) {
    const keys = new Set([...Object.keys(base), ...Object.keys(draft)]);
    return [...keys].flatMap((k) => changedPaths(base[k], draft[k], `${prefix}/${k}`));
  }
  if (Array.isArray(base) && Array.isArray(draft) && base.every(isObject) && draft.every(isObject)) {
    const n = Math.max(base.length, draft.length);
    const out: string[] = [];
    for (let i = 0; i < n; i++) {
      if (i >= base.length || i >= draft.length) out.push(`${prefix}/${i}`);
      else out.push(...changedPaths(base[i], draft[i], `${prefix}/${i}`));
    }
    return out;
  }
  return JSON.stringify(base) === JSON.stringify(draft) ? [] : [prefix || '/'];
}

/** The apply bar's count: one per changed leaf; an added or removed channel is one change. */
export function countChanges(base: Settings | null, draft: Settings | null): number {
  if (!base || !draft) return 0;
  return changedPaths(base, draft).length;
}

/**
 * UI.md §4.1 row 6 "Reload and keep my 2 changes": the user's unapplied edits re-applied on
 * top of the freshly read document. Top-level sections copy the draft's changed leaves;
 * channels merge by id (an added channel is added if its id is free, a removed one removed,
 * a changed one patched when it still exists).
 */
export function rebaseDraft(fresh: Settings, base: Settings, draft: Settings): Settings {
  const out: Settings = structuredClone(fresh);
  for (const key of Object.keys(draft) as (keyof Settings)[]) {
    if (key === 'channels') continue;
    for (const path of changedPaths(base[key], draft[key], `/${key}`)) {
      if (path === '/media/lanImageHosts') continue;
      setAt(out as unknown as Record<string, unknown>, path, getAt(draft as unknown as Record<string, unknown>, path));
    }
  }
  // Approvals are a set of devices, not an ordered replacement list. Keep approvals
  // made elsewhere while applying just this draft's additions/removals after a 409.
  const beforeHosts = base.media?.lanImageHosts ?? [];
  const draftHosts = draft.media?.lanImageHosts ?? [];
  if (JSON.stringify(beforeHosts) !== JSON.stringify(draftHosts)) {
    const removed = new Set(beforeHosts.filter(h => !draftHosts.includes(h)));
    const added = draftHosts.filter(h => !beforeHosts.includes(h));
    const kept = (fresh.media?.lanImageHosts ?? []).filter(h => !removed.has(h));
    out.media = { ...out.media, lanImageHosts: [...new Set([...kept, ...added])] };
  }
  const baseById = new Map(base.channels.map((c) => [c.id, c]));
  const draftById = new Map(draft.channels.map((c) => [c.id, c]));
  out.channels = out.channels.filter((c) => !(baseById.has(c.id) && !draftById.has(c.id)));
  for (const dc of draft.channels) {
    const bc = baseById.get(dc.id);
    const target = out.channels.find((c) => c.id === dc.id);
    if (!bc) {
      if (!target) out.channels.push(structuredClone(dc));
      continue;
    }
    if (!target) continue;
    for (const path of changedPaths(bc, dc)) {
      setAt(target as unknown as Record<string, unknown>, path, getAt(dc as unknown as Record<string, unknown>, path));
    }
  }
  out.channels.sort((a, b) => Number(a.id) - Number(b.id));
  return out;
}

function getAt(obj: Record<string, unknown>, pointer: string): unknown {
  let cur: unknown = obj;
  for (const part of pointer.split('/').slice(1)) {
    if (cur === null || typeof cur !== 'object') return undefined;
    cur = (cur as Record<string, unknown>)[part];
  }
  return cur;
}

function setAt(obj: Record<string, unknown>, pointer: string, value: unknown): void {
  const parts = pointer.split('/').slice(1);
  let cur: Record<string, unknown> = obj;
  for (const part of parts.slice(0, -1)) {
    const next = cur[part];
    if (next === null || typeof next !== 'object') cur[part] = {};
    cur = cur[part] as Record<string, unknown>;
  }
  const last = parts[parts.length - 1];
  if (last !== undefined) {
    if (value === undefined) delete cur[last];
    else cur[last] = structuredClone(value);
  }
}

// ---- outcomes (UI.md §4.1) ----------------------------------------------------------------

export interface RestartAffected {
  channel: string;
  name: string;
  onAir: number;
}

/** A failed apply's §4.1 row: 1 step failed, 2 pending write, 3 saved-not-committed, 8 degraded. */
export type FailedRow = 1 | 2 | 3 | 8;

export type Outcome =
  | { kind: 'applied'; rev: number; warnings: SettingsWarning[] }
  | { kind: 'fields'; errors: FieldError[]; message: string }
  | { kind: 'stale'; message: string; newerVersionHeld: boolean }
  | { kind: 'confirm'; affected: RestartAffected[]; message: string }
  | { kind: 'failed'; row: FailedRow; message: string; step: string | null; degraded: Degraded[] }
  | { kind: 'engine'; message: string };

export function appliedOutcome(result: ApplyResult): Outcome {
  return { kind: 'applied', rev: result.rev, warnings: result.warnings ?? [] };
}

function rowFor(problem: Record<string, unknown>): FailedRow {
  switch (problem.outcome) {
    case 'stepFailed':
      return 1;
    case 'pendingWriteFailed':
      return 2;
    case 'saveFailedUndone':
      return 3;
    case 'degraded':
      return 8;
  }
  // Until GAP-E9 lands: the store's `degraded[]` and its two fixed step labels.
  if (Array.isArray(problem.degraded) && problem.degraded.length > 0) return 8;
  if (problem.step === 'saving pending settings') return 2;
  if (problem.step === 'saving settings') return 3;
  return 1;
}

/** The engine's sentence: settings problems carry it in `detail` (ADR 0115), else the title. */
export function problemMessage(e: ApiError): string {
  return e.detail || e.title;
}

export function outcomeFor(e: ApiError): Outcome {
  const message = problemMessage(e);
  switch (e.kind) {
    case 'unreachable':
    case 'stale':
    case 'stopped':
    case 'starting':
      return { kind: 'engine', message };
    case 'invalid':
      return { kind: 'fields', errors: e.errors, message };
    case 'conflict':
      return { kind: 'stale', message, newerVersionHeld: e.problem.newerVersionHeld === true };
    case 'preconditionRequired': {
      const raw = e.problem.restartNeeded;
      if (Array.isArray(raw)) {
        const affected = raw
          .filter(isObject)
          .map((a) => ({ channel: String(a.channel ?? ''), name: String(a.name ?? ''), onAir: Number(a.onAir ?? 0) }));
        return { kind: 'confirm', affected, message };
      }
      return { kind: 'failed', row: 1, message, step: null, degraded: [] };
    }
    default:
      return {
        kind: 'failed',
        row: rowFor(e.problem),
        message,
        step: typeof e.problem.step === 'string' ? e.problem.step : null,
        degraded: Array.isArray(e.problem.degraded) ? (e.problem.degraded as Degraded[]) : [],
      };
  }
}

export interface ConfirmSpec {
  title: string;
  body: string[];
  button: string;
}

/**
 * The restart confirm (UI.md §4 rules) for a 428: a format/mode change on an on-air channel.
 * D-054 reversed G9: a removal no longer asks (the engine no longer answers 428 for it); if an
 * older engine still did, the channel is simply named as restarting, never as removed.
 */
export function confirmSpec(affected: RestartAffected[], allChannels: Channel[], name: (id: string) => string): ConfirmSpec {
  const labels = affected.map((a) => a.name || name(a.channel));
  const label = labels.length <= 1 ? labels[0] ?? '' : `${labels.slice(0, -1).join(', ')} and ${labels[labels.length - 1]}`;
  const others = allChannels.filter((c) => !affected.some((a) => a.channel === c.id)).map((c) => c.name);
  const body = affected.map((a, i) => W.RESTART_BODY(labels[i]!, a.onAir));
  if (others.length === 1) body.push(W.NOT_AFFECTED(others[0]!));
  else if (others.length > 1) body.push(W.NOT_AFFECTED_PLURAL(`${others.slice(0, -1).join(', ')} and ${others[others.length - 1]}`));
  return { title: W.RESTART_TITLE(label), body, button: W.RESTART_BUTTON(label) };
}

/** Row 8's per-resource list: "Main as saved · Video Board with no NDI output · Remote control as saved". */
export function runningNowLine(running: RunningNow[] | undefined): string | null {
  if (!running?.length) return null;
  return W.RUNNING_NOW(running.map((r) => (r.asSaved ? W.RUNNING_AS_SAVED(r.resource) : r.note || r.resource)).join(' · '));
}

/** The warnings' own sentences are the toasts (rows 4, 5); none → "Settings applied". */
export function appliedToasts(warnings: SettingsWarning[]): { text: string; tone: 'ok' | 'warn' }[] {
  if (warnings.length === 0) return [{ text: W.APPLIED_TOAST, tone: 'ok' }];
  return warnings.map((w) => ({ text: w.message, tone: 'warn' }));
}
